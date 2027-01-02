mod accounts;
mod activity;
mod app_update;
mod community;
mod deployment;
mod discord;
mod display_resolution;
mod game_fonts;
#[cfg(windows)]
mod installer;
mod launch_window;
mod linker;
mod overlay;
mod protocol;
mod relay;
mod resources;
mod single_instance;
mod tray;
use chrono::Utc;
use deployment::{normalize_channel, check_update_with_network, storage, Target};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

const PLAYER_ALLOWED_FLAGS: &[&str] = &[
    "DFIntCSGLevelOfDetailSwitchingDistance",
    "DFIntCSGLevelOfDetailSwitchingDistanceL12",
    "DFIntCSGLevelOfDetailSwitchingDistanceL23",
    "DFIntCSGLevelOfDetailSwitchingDistanceL34",
    "FFlagHandleAltEnterFullscreenManually",
    "DFFlagTextureQualityOverrideEnabled",
    "DFIntTextureQualityOverride",
    "FIntDebugForceMSAASamples",
    "DFFlagDisableDPIScale",
    "FFlagDebugGraphicsPreferD3D11",
    "FFlagDebugSkyGray",
    "DFFlagDebugPauseVoxelizer",
    "DFIntDebugFRMQualityLevelOverride",
    "FIntFRMMaxGrassDistance",
    "FIntFRMMinGrassDistance",
    "FFlagDebugGraphicsPreferVulkan",
    "FFlagDebugGraphicsPreferOpenGL",
    "FIntGrassMovementReducedMotionFactor",
];

#[derive(Default)]
pub struct RuntimeState {
    launch: Mutex<Phase>,
    update: Mutex<app_update::Updates>,
    update_download: Mutex<()>,
    config: Mutex<()>,
    watcher: AtomicBool,
    tracking: Mutex<activity::Preferences>,
    files: Mutex<()>,
    keep_in_background: AtomicBool,
    exiting: AtomicBool,
    network: Mutex<relay::NetworkConfig>,
    pub(crate) vulkan_active: AtomicBool,
    pub(crate) main_recreating: AtomicBool,
    pub(crate) player_running: AtomicBool,
    pub(crate) main_visible: AtomicBool,
    pub(crate) installations_dirty: AtomicBool,
    pub(crate) pending_protocol: Mutex<Option<Result<String, String>>>,
}

#[derive(Default, PartialEq, Debug, Clone, Copy)]
enum Phase { #[default] Idle, Preparing, Cancelled, Submitted, Updating, UpdateCancelled, Publishing, Moving, MoveCancelled, FinishingMove, Restarting }

impl Phase {
    fn moving(&self) -> bool {
        matches!(self, Self::Moving | Self::MoveCancelled | Self::FinishingMove)
    }
    fn begin(&mut self) -> Result<(),String> {
        if *self!=Self::Idle {return Err("正在启动或更新，请稍后重试".into());}
        *self=Self::Preparing; Ok(())
    }
    fn begin_update(&mut self) -> Result<(), String> {
        if *self != Self::Idle { return Err("正在启动或更新，请稍后重试".into()); }
        *self = Self::Updating;
        Ok(())
    }
    fn publish_update(&mut self) -> Result<(), String> {
        if *self != Self::Updating { return Err("更新已取消".into()); }
        *self = Self::Publishing;
        Ok(())
    }
    fn cancel(&mut self)->Result<(),String> {
        if *self == Self::Updating { *self = Self::UpdateCancelled; return Ok(()); }
        if *self!=Self::Preparing {return Err("已提交或没有等待中的启动任务，不能取消".into());}
        *self=Self::Cancelled; Ok(())
    }
    fn retry(&mut self) -> Result<(), String> {
        if *self != Self::Submitted { return Err("启动流程已取消".into()); }
        *self = Self::Preparing;
        Ok(())
    }
    fn submit(&mut self)->Result<(),String> {
        if *self!=Self::Preparing {return Err("启动流程已取消".into());}
        *self=Self::Submitted; Ok(())
    }
}

fn lock<T>(m:&Mutex<T>)->std::sync::MutexGuard<'_,T>{m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)}
fn io_error(e:std::io::Error)->String{e.to_string()}
fn data_dir(app:&AppHandle)->Result<PathBuf,String>{app.path().app_local_data_dir().map_err(|e|e.to_string())}
fn system_program(name:&str)->Result<PathBuf,String>{
    let dir=PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法定位 Windows 目录")?);
    Ok(dir.join("System32").join(name))
}

fn is_link(meta:&fs::Metadata)->bool{
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))] {meta.file_type().is_symlink()}
}

fn guard_path(path:&Path)->Result<(),String>{
    for part in path.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(part) {
            Ok(meta) if is_link(&meta)=>return Err(format!("拒绝链接或重解析点：{}",part.display())),
            Err(e) if e.kind()!=std::io::ErrorKind::NotFound=>return Err(format!("无法检查 {}：{e}",part.display())),
            _=>{}
        }
    }
    Ok(())
}

fn normal_path(path:&Path)->bool {
    !path.as_os_str().is_empty() && path.components().all(|p| match p {
        std::path::Component::Normal(s)=>s.to_str().is_some_and(|s| {
            let stem=s.split('.').next().unwrap_or("").trim().to_ascii_uppercase();
            !s.contains([':', '\0']) && !s.ends_with([' ','.']) && !matches!(stem.as_str(),"NUL"|"AUX"|"PRN"|"CON")
                && !(stem.len()==4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit())
        }),
        _=>false,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size_mb: f64,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModItem {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub files: u64,
    pub size: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub community: Option<community::Receipt>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentGame {
    pub id: String,
    pub title: String,
    pub region: String,
    pub time: String,
    #[serde(default)]
    pub letter: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ActivityEvent {
    active: bool,
    title: String,
    region: String,
    changed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendState {
    pub config: Value,
    pub recent_games: Vec<RecentGame>,
    pub mods: Vec<ModItem>,
    pub cache_items: Vec<CacheItem>,
    pub fast_flags: Value,
    pub capabilities: Value,
    pub player_allowed_flags: Vec<String>,
    pub player_allowlist_updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRequest {
    pub mode: String,
    pub config: Value,
    pub game_id: Option<String>,
    pub rejoin_job: Option<String>,
    #[serde(default)]
    pub rematch: bool,
    #[serde(default)]
    pub from_protocol: bool,
    #[serde(default)]
    pub account_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchProgress {
    visible: bool,
    cancellable: bool,
    pct: u8,
    title: String,
    sub: String,
    log_line: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ToastEvent {
    text: String,
    icon: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchResult {
    started: bool,
    mode: String,
    settings_path: Option<String>,
    warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateResult {
    channel: String,
    latest_version: Option<String>,
    local_version: Option<String>,
    update_available: bool,
    checked_at: String,
    message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlagValidation {
    pub accepted: Value,
    pub rejected: Vec<String>,
    pub warnings: Vec<String>,
    pub allowed: Vec<String>,
}

#[tauri::command]
async fn load_backend_state(app: AppHandle, legacy_config: Option<Value>) -> Result<BackendState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state=app.state::<RuntimeState>();
        let config={
            let _guard=lock(&state.config);
            let mut config=read_config(&app)?;
            if !config_path(&app)?.exists() {
                if let Some(mut legacy)=legacy_config.filter(Value::is_object) {
                    // A web preview must not silently opt the user into running local programs.
                    legacy["modCatalog"]=default_config()["modCatalog"].clone();
                    legacy["customApps"]=json!([]);
                    legacy["appUpdateChannel"]=config["appUpdateChannel"].clone();
                    legacy["overlay"]=json!(overlay::Preferences::default());
                    legacy["integrations"]=default_config()["integrations"].clone();
                    config=normalize_config(legacy)?;
                    write_config(&app,&config)?;
                }
            }
            state.keep_in_background.store(config["keepInBackground"].as_bool().unwrap_or(false), Ordering::Release);
            sync_runtime_hints(&app, &config);
            lock(&state.update).select(app_update::Channel::from_config(&config)?);
            config
        };
        let mods=scan_mods_internal(&app,&config)?;
        let cache_items=scan_cache_internal(&app)?;
        let recent_games=recent_games_from_config(&config);
        let fast_flags=config["fastFlags"].clone();
        let (player_allowed_flags, player_allowlist_updated_at)=load_cached_allowlist(&app);
        activity::configure(&app,&config);
        refresh_player_allowlist_background(app.clone());
        let protocol_launch: Result<bool, String> = {
            let mut pending = lock(&state.pending_protocol);
            match pending.as_ref() {
                Some(Ok(_)) => Ok(true),
                Some(Err(_)) => match pending.take() {
                    Some(Err(msg)) => Err(msg),
                    _ => Ok(false),
                },
                None => Ok(false),
            }
        };
        let capabilities=json!({"protocolLaunch":protocol_launch,"platform":std::env::consts::OS,"playerFastFlags":"pass-through", "installations":deployment::installations(&app)?,
            "activityTracking":cfg!(windows),"serverLocation":cfg!(windows),"discord":cfg!(windows),"discordJoin":cfg!(windows),"multiInstance":cfg!(windows)});
        Ok(BackendState{config,recent_games,mods,cache_items,fast_flags,capabilities,player_allowed_flags,player_allowlist_updated_at})
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
fn save_config(app: AppHandle, config: Value) -> Result<(),String> {
    let state=app.state::<RuntimeState>();
    let _guard=lock(&state.config);
    let mut config=normalize_config(config)?;
    config["recentGames"]=read_config(&app)?["recentGames"].clone();
    config["schemaVersion"]=json!(3);
    config["updatedAt"]=json!(Utc::now().to_rfc3339());
    write_config(&app,&config)?;
    lock(&state.update).select(app_update::Channel::from_config(&config)?);
    state.keep_in_background.store(config["keepInBackground"].as_bool().unwrap_or(false), Ordering::Release);
    sync_runtime_hints(&app, &config);
    activity::configure(&app,&config);
    Ok(())
}

fn valid_discord_id(id: &str) -> bool {
    (16..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
        && !id.starts_with('0') && id.parse::<u64>().is_ok()
}

#[tauri::command]
fn configure_activity(app:AppHandle, integrations:Value)->Result<(),String>{
    let Some(values)=integrations.as_object() else{return Err("集成设置格式无效".into());};
    let mut config=default_config();
    for key in ["activityTracking","serverLocation","discordRpc","discordJoin","multiInstance"] {
        config["integrations"][key]=json!(values.get(key).and_then(Value::as_bool).unwrap_or(false));
    }
    let app_id=values.get("discordAppId").and_then(Value::as_str).unwrap_or_default();
    config["integrations"]["discordAppId"]=json!(app_id);
    if !enabled(&config,"activityTracking") {
        config["integrations"]["serverLocation"]=json!(false);
        config["integrations"]["discordRpc"]=json!(false);
    }
    if !enabled(&config,"discordRpc") {config["integrations"]["discordJoin"]=json!(false);}
    activity::configure(&app,&config);
    Ok(())
}

#[tauri::command]
fn clear_history(app:AppHandle)->Result<(),String> {
    let state=app.state::<RuntimeState>();
    let _guard=lock(&state.config);
    let mut config=read_config(&app)?;
    config["recentGames"]=json!([]);
    write_config(&app,&config)
}

#[tauri::command]
fn launch(app:AppHandle,mut request:LaunchRequest)->Result<(),String>{
    launch_argument(&request.mode,request.game_id.as_deref())?;
    if request.from_protocol {
        let has_pending = matches!(
            lock(&app.state::<RuntimeState>().pending_protocol).as_ref(),
            Some(Ok(_))
        );
        if request.mode != "player"
            || request.game_id.is_some()
            || request.rejoin_job.is_some()
            || !has_pending
        {
            return Err("无效的协议启动请求".into());
        }
    }
    if request.rematch && request.rejoin_job.is_none() { return Err("重新匹配需要当前公开房间".into()); }
    if request.rejoin_job.is_some() && (request.mode!="player" || request.game_id.is_some()) { return Err("重连仅适用于当前 Player".into()); }
    request.config=normalize_config(request.config)?;
    let mode=request.mode.clone();
    let phase=*lock(&app.state::<RuntimeState>().launch);
    if phase!=Phase::Preparing {
        return Err(if phase==Phase::Cancelled {"启动流程已取消"} else {"没有等待中的启动任务"}.into());
    }
    thread::spawn(move || {
        let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||launch_worker(&app,request)))
            .unwrap_or_else(|_|Err("启动任务意外中断，请重试".into()));
        *lock(&app.state::<RuntimeState>().launch)=Phase::Idle;
        match result {
            Ok(result)=>{
                app.state::<RuntimeState>().installations_dirty.store(true, Ordering::Release);
                if result.started {
                    tray::destroy_main_if_in_tray(&app);
                }
                let _=app.emit("flowstrap:launch-result",result);
            }
            Err(error)=>{let _=app.emit("flowstrap:launch-result",json!({"started":false,"mode":mode,"error":error}));}
        }
    });
    Ok(())
}

#[tauri::command]
fn begin_launch(state:State<'_,RuntimeState>)->Result<(),String>{lock(&state.launch).begin()}

#[tauri::command]
fn abort_launch(state:State<'_,RuntimeState>)->Result<(),String>{
    let mut phase=lock(&state.launch);
    if !matches!(*phase, Phase::Preparing | Phase::Cancelled) {return Err("没有可撤销的启动任务".into());}
    *phase=Phase::Idle;
    Ok(())
}

#[tauri::command]
fn stop_launch(state:State<'_,RuntimeState>)->Result<(),String>{lock(&state.launch).cancel()}

#[tauri::command]
fn check_update(
    app: AppHandle,
    channel: String,
    roblox_network_mode: Option<String>,
    relay_process_name: Option<String>,
) -> Result<(), String> {
    let channel = normalize_channel(&channel)?;
    let net_override = match (roblox_network_mode, relay_process_name) {
        (None, None) => None,
        (mode_opt, proc_opt) => {
            let mut base = launcher_network_config(&app);
            if let Some(m) = mode_opt {
                base.mode = relay::normalize_network_mode(&m)?;
            }
            if let Some(p) = proc_opt.filter(|s| !s.trim().is_empty()) {
                base.relay_process_name = relay::normalize_process_name(&p)?;
            }
            Some(base)
        }
    };
    let handle = app.clone();
    lock(&handle.state::<RuntimeState>().launch).begin_update()?;
    thread::Builder::new().spawn(move || {
        let state = app.state::<RuntimeState>();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _files = state.files.try_lock().map_err(|_| "正在操作客户端文件，请稍后重试")?;
            let _lease = storage::lease(&app)?;
            tauri::async_runtime::block_on(check_update_with_network(&app, &channel, net_override))
        })).unwrap_or_else(|_| Err("客户端更新意外中断，请重试".into()));
        *lock(&state.launch) = Phase::Idle;
        match result {
            Ok(update) => {
                state.installations_dirty.store(true, Ordering::Release);
                let _ = app.emit("flowstrap:update-result", update);
            }
            Err(error) => {
                let _ = app.emit("flowstrap:update-error", json!({ "channel": channel, "message": error }));
            }
        }
    }).map_err(|e| {
        *lock(&handle.state::<RuntimeState>().launch) = Phase::Idle;
        io_error(e)
    })?;
    Ok(())
}

#[tauri::command]
async fn probe_roblox_relay(app: AppHandle, process_name: Option<String>) -> Result<Value, String> {
    let proc_name = match process_name.filter(|s| !s.trim().is_empty()) {
        Some(raw) => relay::normalize_process_name(&raw)?,
        None => launcher_network_config(&app).relay_process_name,
    };
    let handle = app.clone();
    let status = tokio::task::spawn_blocking(move || {
        let Some(shared) = handle.try_state::<relay::SharedRelay>() else {
            return Err("转发层服务未初始化".to_string());
        };
        let dir = launcher_relay_dir(&handle)?;
        shared.probe(&dir, &proc_name)
    })
    .await
    .map_err(|_| "转发层检测任务意外中断".to_string())??;
    Ok(json!({
        "processName": status.process_name,
        "intercepted": status.intercepted,
    }))
}

#[tauri::command]
async fn list_roblox_versions(
    app: AppHandle,
    target: String,
    channel: String,
) -> Result<Vec<deployment::HistoryEntry>, String> {
    let target = match target.trim().to_ascii_lowercase().as_str() {
        "studio" => Target::Studio,
        "player" | "" => Target::Player,
        _ => return Err("未知的客户端目标".into()),
    };
    let channel = normalize_channel(&channel)?;
    tauri::async_runtime::spawn_blocking(move || deployment::list_history(&app, target, &channel, 60))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_roblox_version(
    app: AppHandle,
    target: String,
    channel: String,
    version_hash: String,
    version_label: Option<String>,
) -> Result<Value, String> {
    let target = match target.trim().to_ascii_lowercase().as_str() {
        "studio" => Target::Studio,
        "player" | "" => Target::Player,
        _ => return Err("未知的客户端目标".into()),
    };
    let channel = normalize_channel(&channel)?;
    let hash = deployment::normalize_pinned_version(&version_hash)?;
    if hash.is_empty() {
        return Err("请先选择或输入要下载的 Roblox 版本哈希".into());
    }
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<RuntimeState>();
        let _files = state
            .files
            .try_lock()
            .map_err(|_| "正在操作客户端文件，请稍后重试".to_string())?;
        if *lock(&state.launch) != Phase::Idle {
            return Err("已有启动任务正在执行，请稍后再下载版本".into());
        }
        let _lease = storage::lease(&handle)?;
        tauri::async_runtime::block_on(deployment::install_custom(
            &handle,
            target,
            &channel,
            &hash,
            version_label.as_deref(),
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_cache(app: AppHandle) -> Result<Vec<CacheItem>, String> {
    tauri::async_runtime::spawn_blocking(move ||scan_cache_internal(&app)).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn clean_cache(app: AppHandle, ids: Vec<String>) -> Result<Vec<CacheItem>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state=app.state::<RuntimeState>();
        let _files=state.files.try_lock().map_err(|_|"正在操作客户端文件，请稍后重试")?;
        let _lease = storage::lease(&app)?;
        if ids.is_empty(){return Err("请先选择要清理的目录".into());}
        for (_,path) in cache_candidates(&app) {
            if !ids.contains(&stable_id(&path)) || !path.exists() { continue; }
            guard_path(&path)?;
            if path.is_dir() {
                fs::remove_dir_all(&path).map_err(|e|format!("清理 {} 失败：{e}",path.display()))?;
            }
        }
        scan_cache_internal(&app)
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn scan_mods(app:AppHandle)->Result<Vec<ModItem>,String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RuntimeState>();
        let _files = state.files.try_lock().map_err(|_|"正在操作客户端文件，请稍后重试")?;
        scan_mods_internal(&app,&read_config(&app)?)
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn import_mod(app: AppHandle, source_path: String) -> Result<Vec<ModItem>, String> {
    tauri::async_runtime::spawn_blocking(move ||{
        let state=app.state::<RuntimeState>();
        let _files=state.files.try_lock().map_err(|_|"正在操作客户端文件，请稍后重试")?;
        resources::import(&PathBuf::from(source_path),&mods_root(&app)?)?;
        scan_mods_internal(&app,&read_config(&app)?)
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
fn open_mods_folder(app: AppHandle) -> Result<(), String> {
    let root = mods_root(&app)?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    Command::new(PathBuf::from(std::env::var_os("SystemRoot").ok_or("找不到资源管理器")?).join("explorer.exe"))
        .arg(root)
        .spawn()
        .map_err(|e| format!("无法打开 Mods 文件夹: {e}"))?;
    Ok(())
}

#[tauri::command]
fn open_official_link(key: String) -> Result<(), String> {
    let url = match key.as_str() {
        "website" => "https://flowstrap.app",
        "github" => "https://github.com/Flowstrap/Flowstrap",
        "afdian" => "https://afdian.com/a/Yatmt",
        "qq_group" => "https://qm.qq.com/q/bBTqDm2XL2",
        "license" => "https://github.com/Flowstrap/Flowstrap/blob/main/LICENSE",
        _ => return Err("不支持的外部链接".to_string()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let op: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = std::ffi::OsStr::new(url).encode_wide().chain(Some(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(op.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            return Err("系统未能打开外部链接".to_string());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("当前平台不支持打开外部链接".to_string())
    }
}

#[tauri::command]
fn validate_fast_flags(app: AppHandle, mode: String, flags: Value) -> Result<FlagValidation, String> {
    if !matches!(mode.as_str(), "player" | "studio") {
        return Err("校验模式必须是 player 或 studio".to_string());
    }
    let (allowed, _) = load_cached_allowlist(&app);
    Ok(validate_flags_for_mode(&mode, &flags, &allowed))
}


// Save only this choice, not the uncommitted edits on other settings pages.
#[tauri::command]
fn set_app_update_channel(app: AppHandle, channel: app_update::Channel) -> Result<(), String> {
    let state = app.state::<RuntimeState>();
    let _guard = lock(&state.config);
    let mut config = read_config(&app)?;
    config["appUpdateChannel"] = json!(channel);
    config["updatedAt"] = json!(Utc::now().to_rfc3339());
    write_config(&app, &config)?;
    lock(&state.update).select(channel);
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SupporterCredit {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    roblox_username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    avatar_data_url: Option<String>,
}

fn is_allowed_supporter_avatar(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://flowstrap.app/supporters/") else {
        return false;
    };
    let Some((stem, ext)) = rest.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty() && stem.bytes().all(|b| b.is_ascii_digit()) && matches!(ext, "png" | "webp")
}

async fn fetch_supporter_avatar(client: &reqwest::Client, url: &str) -> Option<String> {
    if !is_allowed_supporter_avatar(url) {
        return None;
    }
    let resp = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let bytes = resp.bytes().await.ok()?;
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
        return None;
    }
    let mime = if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return None;
    };
    use base64::Engine;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
}

#[tauri::command]
async fn list_supporters() -> Result<Vec<SupporterCredit>, String> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct RemoteSupporter {
        name: String,
        #[serde(default)]
        roblox_username: Option<String>,
        #[serde(default)]
        avatar_url: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Supporters {
        status: String,
        #[serde(default)]
        names: Vec<String>,
        #[serde(default)]
        supporters: Vec<RemoteSupporter>,
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;
    let result = client
        .get("https://flowstrap.app/api/supporters")
        .send().await.and_then(|r| r.error_for_status()).map_err(|e| e.to_string())?
        .json::<Supporters>().await.map_err(|e| e.to_string())?;
    match result.status.as_str() {
        "ready" => {
            let source: Vec<RemoteSupporter> = if !result.supporters.is_empty() {
                result.supporters
            } else {
                result.names.into_iter().map(|name| RemoteSupporter {
                    name,
                    roblox_username: None,
                    avatar_url: None,
                }).collect()
            };
            let mut out = Vec::with_capacity(source.len());
            for item in source {
                let avatar_data_url = match item.avatar_url.as_deref() {
                    Some(url) => fetch_supporter_avatar(&client, url).await,
                    None => None,
                };
                out.push(SupporterCredit {
                    name: item.name,
                    roblox_username: item.roblox_username,
                    avatar_data_url,
                });
            }
            Ok(out)
        }
        "unconfigured" => Err("unconfigured".into()),
        _ => Err("unavailable".into()),
    }
}

#[tauri::command]
async fn check_app_update(app: AppHandle, request_id: u32) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<RuntimeState>();
        let (channel, generation) = {
            let updates = lock(&state.update);
            if let Some((info, _)) = &updates.pending {
                return Ok(json!({"release": info, "staged": true, "managed": true}));
            }
            (updates.channel, updates.generation)
        };
        let info = app_update::check_channel(&app.package_info().version.to_string(), channel)?;
        #[cfg(windows)]
        let managed = installer::managed_launcher()?;
        #[cfg(not(windows))]
        let managed = false;
        let stage = managed && info.installer.is_some();
        if stage {
            // Only transfers sharing the cache path are serialized. A channel
            // change never waits for HTTP and invalidates even an A→B→A check.
            let _download = lock(&state.update_download);
            {
                let updates = lock(&state.update);
                updates.ensure_current(generation)?;
                if let Some((ready, _)) = &updates.pending {
                    return Ok(json!({"release": ready, "staged": true, "managed": true}));
                }
            }
            let mut last = None;
            let verified = info.download(&data_dir(&app)?, |percent| {
                lock(&state.update).ensure_current(generation)?;
                if last.replace(percent) != Some(percent) {
                    let _ = app.emit_to("main", "flowstrap:app-update-progress",
                        json!({"requestId": request_id, "percent": percent, "version": info.latest_version}));
                }
                Ok(())
            })?;
            let mut updates = lock(&state.update);
            updates.ensure_current(generation)?;
            updates.pending = Some((info.clone(), verified));
        }
        Ok(json!({"release": info, "staged": stage, "managed": managed}))
    }).await.map_err(|_| "启动器更新意外中断".to_string())?
}

fn apply_pending_update(app: &AppHandle, restart: bool) -> Result<(), String> {
    let state = app.state::<RuntimeState>();
    // Never block shutdown on a network request or run a partial download.
    // Take locks in the same order as the setting writer.
    let _config = state.config.try_lock().map_err(|_| "正在保存设置")?;
    let mut updates = state.update.try_lock().map_err(|_| "安装包尚未就绪")?;
    let Some((info, setup)) = &updates.pending else {
        return if restart { Err("安装包尚未就绪".into()) } else { Ok(()) };
    };
    if info.channel != app_update::Channel::from_config(&read_config(app)?)? {
        return Err("更新频道已更改，请重新检查更新".into());
    }
    let _files = state.files.try_lock().map_err(|_| "正在操作客户端文件，请稍后重试")?;
    let mut phase = lock(&state.launch);
    if *phase != Phase::Idle { return Err("请等待当前任务完成".into()); }
    #[cfg(windows)] {
        if !installer::managed_launcher()? { return Err("安装目录已变更，请重新检查更新".into()); }
        if activity::running("flowstrap.exe")?.iter().any(|id| *id != std::process::id()) {
            return Err("请先关闭其他 Flowstrap 窗口".into());
        }
        if restart && overlay::capture_busy(app) {
            return Err("请先结束当前录制或等待回放保存完成".into());
        }
    }
    setup.launch_update(restart)?;
    updates.pending = None;
    *phase = Phase::Restarting;
    Ok(())
}

#[tauri::command]
fn restart_for_update(app: AppHandle) -> Result<(), String> {
    apply_pending_update(&app, true)?;
    app.exit(0);
    Ok(())
}

pub(crate) fn is_vulkan_configured(config: &Value) -> bool {
    if let Some(value) = config["fastFlags"].get("FFlagDebugGraphicsPreferVulkan") {
        return match value {
            Value::Bool(b) => *b,
            Value::String(s) => s.eq_ignore_ascii_case("true"),
            _ => false,
        };
    }
    config["engine"]["renderer"].as_str() == Some("Vulkan")
}

fn sync_runtime_hints(app: &AppHandle, config: &Value) {
    let state = app.state::<RuntimeState>();
    *lock(&state.network) = relay::NetworkConfig::from_config(config);
    state
        .vulkan_active
        .store(is_vulkan_configured(config), Ordering::Release);
}

pub(crate) fn current_network_config(app: &AppHandle) -> relay::NetworkConfig {
    lock(&app.state::<RuntimeState>().network).clone()
}

pub(crate) fn launcher_network_config(app: &AppHandle) -> relay::NetworkConfig {
    read_config(app)
        .map(|cfg| relay::NetworkConfig::from_config(&cfg))
        .unwrap_or_default()
}

pub(crate) fn launcher_relay_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = data_dir(app)?.join("launcher-relay");
    guard_path(&dir)?;
    Ok(dir)
}

pub(crate) fn ensure_launcher_relay(
    app: &AppHandle,
    process_name: &str,
) -> Result<relay::RelayEndpoint, String> {
    let Some(shared) = app.try_state::<relay::SharedRelay>() else {
        return Err("转发层服务未初始化".into());
    };
    let dir = launcher_relay_dir(app)?;
    shared.ensure(&dir, process_name)
}

pub(crate) fn ensure_accelerator_relay(
    app: &AppHandle,
    process_name: &str,
) -> Result<relay::RelayEndpoint, String> {
    let Some(shared) = app.try_state::<relay::SharedRelay>() else {
        return Err("转发层服务未初始化".into());
    };
    let dir = launcher_relay_dir(app)?;
    shared.ensure_for_accelerator(&dir, process_name)
}

pub(crate) fn detect_intercepted_launcher_relay(
    app: &AppHandle,
    process_name: &str,
) -> Option<relay::RelayEndpoint> {
    let shared = app.try_state::<relay::SharedRelay>()?;
    let dir = launcher_relay_dir(app).ok()?;
    shared.detect_intercepted(&dir, process_name)
}

pub(crate) fn warm_launcher_relay(
    app: &AppHandle,
    process_name: &str,
) -> Option<relay::RelayEndpoint> {
    app.try_state::<relay::SharedRelay>()
        .and_then(|shared| shared.active_if_matching(process_name))
}

pub(crate) fn warm_latency_relay(app: &AppHandle) -> Option<relay::RelayEndpoint> {
    app.try_state::<relay::SharedRelay>()
        .and_then(|shared| shared.active_latency())
}

pub(crate) fn ensure_latency_relay(
    app: &AppHandle,
    process_name: &str,
    require_intercepted: bool,
) -> Option<relay::RelayEndpoint> {
    let shared = app.try_state::<relay::SharedRelay>()?;
    let dir = launcher_relay_dir(app).ok()?;
    shared.ensure_for_latency(&dir, process_name, require_intercepted)
}

pub(crate) fn shutdown_launcher_relay_if_process(app: &AppHandle, exe_name: &str) {
    if let Some(shared) = app.try_state::<relay::SharedRelay>() {
        shared.shutdown_if_process(exe_name);
    }
}

pub fn maybe_run_relay_worker() -> bool {
    relay::maybe_run_worker()
}

pub fn run() {
    #[cfg(not(debug_assertions))]
    {
        std::env::remove_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS");
    }
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(not(debug_assertions))]
    for window in &mut context.config_mut().app.windows {
        window.devtools = Some(false);
    }
    #[cfg(windows)]
    match std::env::args_os().nth(1).as_deref().and_then(|s| s.to_str()) {
        Some("--flowstrap-setup") => return installer::run(context, false),
        Some("--flowstrap-uninstall") => return installer::run(context, true),
        _ => {}
    }
    let Some(_instance_guard) = single_instance::acquire_or_forward() else {
        return;
    };
    let runtime_state = RuntimeState {
        main_visible: AtomicBool::new(true),
        installations_dirty: AtomicBool::new(true),
        pending_protocol: Mutex::new(protocol::startup().transpose()),
        ..RuntimeState::default()
    };
    let handlers: Box<tauri::ipc::InvokeHandler<tauri::Wry>> = Box::new(
        tauri::generate_handler![
            linker::rb_linker_get_config,
            linker::rb_linker_save_config,
            linker::rb_linker_start,
            linker::rb_linker_stop,
            linker::rb_linker_status,
            linker::rb_linker_qr,
            linker::rb_linker_logout,
            activity::recent_game_icon,
            overlay::island_signal,
            overlay::chat_signal,
            overlay::chat_snapshot,
            overlay::chat_avatar,
            overlay::chat_send,
            overlay::configure_overlay,
            overlay::overlay_snapshot,
            overlay::overlay_room_icon,
            overlay::layout::save_overlay_layout,
            overlay::overlay_audio,
            overlay::overlay_action,
            game_fonts::import_game_font,
            game_fonts::read_game_font,
            launch_window::set_launch_region,
            set_app_update_channel,
            display_resolution::get_display_info,
            list_supporters,
            check_app_update,
            restart_for_update,
            load_backend_state,
            save_config,
            tray::set_keep_in_background,
            configure_activity,
            clear_history,
            begin_launch,
            abort_launch,
            launch,
            stop_launch,
            check_update,
            probe_roblox_relay,
            storage::roblox_storage,
            storage::relocate_roblox,
            storage::cancel_roblox_move,
            list_roblox_versions,
            install_roblox_version,
            scan_cache,
            clean_cache,
            community::fetch_mod_catalog,
            community::fetch_mod_thumbnail,
            community::fetch_mod_details,
            community::install_community_mod,
            accounts::accounts_list,
            accounts::accounts_add_cookie,
            accounts::accounts_update_meta,
            accounts::accounts_set_default,
            accounts::accounts_refresh,
            accounts::accounts_remove,
            accounts::accounts_open_login,
            scan_mods,
            import_mod,
            open_mods_folder,
            open_official_link,
            validate_fast_flags
        ]
    );
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(runtime_state)
        .manage(community::Catalog::default())
        .manage(accounts::Accounts::default())
        .manage(overlay::Overlay::default())
        .manage(linker::Linker::default())
        .manage(relay::SharedRelay::default())
        .setup(|app| {
            overlay::setup(app)?;
            tray::setup(app.handle());
            single_instance::start_listener(app.handle().clone());
            let handle=app.handle().clone();
            thread::spawn(move ||watch_clients(handle));
            Ok(())
        })
        .invoke_handler(move |invoke| {
            let allowed = match invoke.message.webview_ref().label() {
                "main" => !matches!(invoke.message.command(), "chat_signal" | "chat_snapshot" | "chat_avatar" | "chat_send" | "island_signal" | "save_overlay_layout" | "overlay_room_icon"),
                "overlay" => matches!(invoke.message.command(), "overlay_snapshot" | "overlay_room_icon" | "overlay_audio" | "overlay_action" | "save_overlay_layout"),
                "island" => invoke.message.command() == "island_signal",
                "chat" => matches!(invoke.message.command(), "chat_signal" | "chat_snapshot" | "chat_avatar" | "chat_send"),
                _ => false,
            };
            if !allowed {
                invoke.resolver.reject("游戏内窗口无权执行该操作");
                return true;
            }
            handlers(invoke)
        })
        .build(context)
        .expect("error while building Flowstrap")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                display_resolution::restore_display_if_needed();
                #[cfg(windows)]
                overlay::stop_trace();
                if let Some(shared) = app.try_state::<relay::SharedRelay>() {
                    shared.shutdown();
                }
                // Only a real exit, never an intercepted close, preview or minimize.
                app.state::<RuntimeState>().exiting.store(true, Ordering::Release);
    if let Err(error) = apply_pending_update(app, false) {
                    eprintln!("Flowstrap 退出时未能更新：{error}");
                }
            }
        });
}

fn watch_clients(app: AppHandle) {
    let state = app.state::<RuntimeState>();
    let mut was_player_running = false;
    let mut was_studio_running = false;
    let mut cached_installations: Option<Value> = None;
    let mut last_install_scan = std::time::Instant::now() - Duration::from_secs(30);
    let mut last_emitted: Option<Value> = None;
    let mut was_visible = true;

    loop {
        if state.exiting.load(Ordering::Acquire) {
            break;
        }
        let visible = state.main_visible.load(Ordering::Acquire)
            && app
                .get_webview_window("main")
                .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));

        let (player_running, studio_running) =
            match activity::running_pair(Target::Player.exe(), Target::Studio.exe()) {
                Ok((p, s)) => (!p.is_empty(), !s.is_empty()),
                Err(_) => (was_player_running, was_studio_running),
            };
        state.player_running.store(player_running, Ordering::Release);

        let process_changed =
            player_running != was_player_running || studio_running != was_studio_running;
        if player_running != was_player_running {
            was_player_running = player_running;
            overlay::notify_update(&app);
            activity::wake();
        }
        was_studio_running = studio_running;

        // Avoid expensive PE header / disk / Defender-triggering installation
        // checks while the launcher is hidden in the tray or minimized.
        if visible {
            let dirty = state.installations_dirty.swap(false, Ordering::AcqRel);
            let became_visible = !was_visible;
            if cached_installations.is_none()
                || dirty
                || process_changed
                || became_visible
                || last_install_scan.elapsed() >= Duration::from_secs(10)
            {
                if let Ok(installations) = deployment::installations(&app) {
                    cached_installations = Some(installations);
                }
                last_install_scan = std::time::Instant::now();
            }

            let mut snapshot = json!({
                "playerRunning": player_running,
                "studioRunning": studio_running,
            });
            if let Some(ref installations) = cached_installations {
                snapshot["installations"] = installations.clone();
            }
            if became_visible || last_emitted.as_ref() != Some(&snapshot) {
                let _ = app.emit_to("main", "flowstrap:client-state", &snapshot);
                last_emitted = Some(snapshot);
            }
        }
        was_visible = visible;

        let interval = if visible || player_running || studio_running {
            Duration::from_millis(1500)
        } else {
            Duration::from_secs(3)
        };
        thread::sleep(interval);
    }
}

pub(crate) fn enabled(config:&Value,key:&str)->bool {config["integrations"][key].as_bool()==Some(true)}

fn launch_argument(mode:&str, place:Option<&str>)->Result<Option<String>,String>{
    match (mode,place){
        ("studio"|"player"|"multi",None)=>Ok(None),
        ("player"|"multi",Some(id)) if id.bytes().all(|b| b.is_ascii_digit()) && id.parse::<u64>().is_ok_and(|n|n>0 && n.to_string()==id)=>Ok(Some(format!("roblox://experiences/start?placeId={id}"))),
        _=>Err("启动模式或 Place ID 无效".into())
    }
}

fn launch_worker(app:&AppHandle,request:LaunchRequest)->Result<LaunchResult,String>{
    let state=app.state::<RuntimeState>();
    let _files=lock(&state.files);
    let _lease=storage::lease(app)?;
    let config=&request.config;
    let studio=request.mode=="studio";
    let target=if studio {Target::Studio}else{Target::Player};
    let channel=normalize_channel(config["deployment"]["channel"].as_str().unwrap_or("LIVE"))?;
    let rejoining=request.rejoin_job.is_some();
    let auto=!rejoining && config["deployment"]["autoUpdate"].as_bool()!=Some(false);
    let pinned_key = if studio { "pinnedStudioVersion" } else { "pinnedPlayerVersion" };
    let pinned = deployment::normalize_pinned_version(
        config["deployment"][pinned_key].as_str().unwrap_or_default()
    )?;
    let pinned_opt = (!pinned.is_empty()).then_some(pinned.as_str());
    let net = relay::NetworkConfig::from_config(config);
    if !studio {
        sync_runtime_hints(app, config);
    }
    let account_id = if !studio {
        request.account_id.as_deref().map(str::trim).filter(|s| !s.is_empty())
    } else {
        None
    };
    enum LaunchTargetArg {
        Rejoin(String),
        Protocol(String),
        Standard(Option<String>),
    }
    let launch_target = match request.rejoin_job.as_deref() {
        Some(job) => LaunchTargetArg::Rejoin(overlay::reconnect(app, job, request.rematch)?),
        None if request.from_protocol => match lock(&state.pending_protocol).take() {
            Some(Ok(uri)) => LaunchTargetArg::Protocol(uri),
            Some(Err(err)) => return Err(err),
            None => return Err("无效的协议启动请求".into()),
        },
        None => {
            let plain = launch_argument(&request.mode, request.game_id.as_deref())?;
            LaunchTargetArg::Standard(plain)
        }
    };
    let mut warnings=Vec::new();
    let running=activity::running(target.exe())?;
    let multi=!rejoining && !studio && (request.mode=="multi" || enabled(config,"multiInstance"));
    if !running.is_empty() && !multi {return Err(format!("{} 已在运行，请先关闭已有客户端再应用设置",target.exe()));}
    progress(app,4,if auto {"正在检查 Roblox 版本"}else{"正在查找本地客户端"},&format!("{} · {channel}",target.api()))?;
    let mut prepared = tauri::async_runtime::block_on(deployment::prepare(app, target, &channel, auto, pinned_opt, &net, &mut warnings))?;
    let mut retry = running.is_empty() && !prepared.rebuilt;
    let settings_path = loop {
        ensure_not_cancelled(app)?;
        let prior_warnings = warnings.len();
        let path = if running.is_empty() {
            apply_client_settings(app, target, &channel, &prepared.dir, config, &mut warnings)?
        } else {
            warnings.push("已有 Player 正在运行，未改写使用中的设置或资源。新窗口由客户端决定是否保留。".into());
            None
        };
        let arg = match (&launch_target, account_id) {
            (LaunchTargetArg::Rejoin(rejoin_uri), Some(acc)) => {
                progress(app, 92, "正在获取账号启动票据", "重连当前房间")?;
                Some(accounts::issue_launch_uri(app, acc, None, Some(rejoin_uri), &channel, &net)?)
            }
            (LaunchTargetArg::Rejoin(rejoin_uri), None) => Some(rejoin_uri.clone()),
            (LaunchTargetArg::Protocol(uri), Some(acc))
                if uri.to_ascii_lowercase().contains("placeid=") =>
            {
                progress(app, 92, "正在获取账号启动票据", "处理体验启动链接")?;
                Some(accounts::issue_launch_uri(app, acc, None, Some(uri), &channel, &net)?)
            }
            (LaunchTargetArg::Protocol(uri), _) => Some(uri.clone()),
            (LaunchTargetArg::Standard(_), Some(acc)) => {
                progress(app, 92, "正在获取账号启动票据", "匹配当前网络通道")?;
                Some(accounts::issue_launch_uri(
                    app,
                    acc,
                    request.game_id.as_deref(),
                    None,
                    &channel,
                    &net,
                )?)
            }
            (LaunchTargetArg::Standard(plain), None) => plain.clone(),
        };
        // If the relay worker ran under the game's own executable name (e.g.
        // RobloxPlayerBeta.exe) for game-process-only accelerators, stop it
        // cleanly right before launching the real Roblox client.
        shutdown_launcher_relay_if_process(app, target.exe());
        match start_client(app, target, &prepared.dir, arg.as_deref(), &running)? {
            StartOutcome::Started(pid) => {
                if matches!(target, Target::Player) {
                    if let Ok(res_spec) = display_resolution::parse_engine_resolution(&config["engine"]) {
                        display_resolution::apply_for_launch(res_spec, target.exe(), pid, &mut warnings);
                    }
                }
                break path;
            }
            StartOutcome::Broken(reason) if retry => {
                retry = false;
                // No accepted process survives. Resume cancellable preparation
                // and rebuild once; never recursively retry settings or apps.
                deployment::mark_failed_launch(&prepared.dir, target)?;
                lock(&state.launch).retry()?;
                progress(app, 4, "客户端未能启动，正在自动修复", &reason)?;
                warnings.truncate(prior_warnings);
                prepared = tauri::async_runtime::block_on(deployment::prepare(app, target, &channel, false, pinned_opt, &net, &mut warnings))?;
                warnings.push("已修复客户端并重新启动".into());
            }
            StartOutcome::Broken(reason) if prepared.rebuilt => {
                return Err(format!("已重新安装并验证客户端，但仍无法启动：{reason}"));
            }
            StartOutcome::Broken(reason) => return Err(reason),
        }
    };
    for item in config["customApps"].as_array().into_iter().flatten().filter(|i|!rejoining && i["enabled"]==true){
        let path=PathBuf::from(item["path"].as_str().unwrap_or_default());
        if !local_exe(&path) || !path.is_file() || std::env::current_exe().is_ok_and(|p| p==path) {
            warnings.push(format!("跳过无效的联动程序：{}",path.display()));continue;
        }
        if let Err(e)=Command::new(&path).current_dir(path.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn(){
            warnings.push(format!("联动程序启动失败：{}，{e}",path.display()));
        }
    }
    Ok(LaunchResult{started:true,mode:request.mode,settings_path,warnings})
}

fn apply_client_settings(app: &AppHandle, target: Target, channel: &str, dir: &Path,
    config: &Value, warnings: &mut Vec<String>) -> Result<Option<String>, String> {
    let studio = matches!(target, Target::Studio);
    let (allowed,_)=load_cached_allowlist(app);
    let validation=validate_flags_for_mode(if studio {"studio"}else{"player"},&config["fastFlags"],&allowed);
    warnings.extend(validation.warnings.iter().cloned());
    progress(app,81,"正在准备客户端设置",&format!("{} 项 FastFlags",object_len(&validation.accepted)))?;
    let data=data_dir(app)?;
    let backup=storage::root(app)?.join("backups").join(target.api()).join(channel).join(dir.file_name().ok_or("版本目录无效")?);
    let settings_path=resources::flags(dir,&backup,&validation.accepted)?;
    if !studio {
        ensure_not_cancelled(app)?;
        progress(app,87,"正在应用资源包与字体",game_fonts::display_name(config))?;
        warnings.extend(resources::apply(&mods_root(app)?,&data.join("fonts"),dir,&backup,config,&||ensure_not_cancelled(app))?);
        ensure_not_cancelled(app)?;
        let fps=config["engine"]["fps"].as_u64().unwrap_or_default();
        if let Some(root)=roblox_root(){
            if let Err(error)=resources::fps(&root.join("GlobalBasicSettings_13.xml"),&data.join("original-fps.json"),fps){warnings.push(error);}
        }
    }
    Ok(settings_path)
}

enum StartOutcome { Started(u32), Broken(String) }

fn repairable_spawn(error: &std::io::Error) -> bool {
    // Missing file/path/module, bad image, missing entry point or DLL init failure.
    // In particular, never download again for access denied or system policy.
    matches!(error.raw_os_error(), Some(2 | 3 | 126 | 127 | 193 | 216 | 267 | 1114))
}

fn repairable_exit(code: Option<i32>) -> bool {
    // An orderly exit (including a console close) is not evidence of a crash.
    code.is_some_and(|n| n != 0 && n as u32 != 0xc000013a)
}

fn start_client(app: &AppHandle, target: Target, dir: &Path, arg: Option<&str>, running: &[u32])
    -> Result<StartOutcome, String> {
    progress(app, 96, "正在启动客户端", target.exe())?;
    let mut command = Command::new(dir.join(target.exe()));
    command.current_dir(dir);
    if let Some(arg) = arg { command.arg(arg); }
    // Cancellation and crossing the process boundary are mutually exclusive.
    lock(&app.state::<RuntimeState>().launch).submit()?;
    let mut child = match command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        Ok(child) => child,
        Err(error) => {
            let reason = format!("无法启动 {}：{error}", target.exe());
            return if repairable_spawn(&error) { Ok(StartOutcome::Broken(reason)) } else { Err(reason) };
        }
    };
    let _ = progress(app, 98, "正在打开客户端", target.exe());
    thread::sleep(Duration::from_millis(if running.is_empty() { 1200 } else { 3000 }));
    if let Some(exit) = child.try_wait().map_err(io_error)? {
        let reason = format!("客户端已提前退出（{exit}）");
        return if repairable_exit(exit.code()) { Ok(StartOutcome::Broken(reason)) } else { Err(reason) };
    }
    if !running.is_empty() {
        let now = activity::running(target.exe())?;
        if !now.contains(&child.id()) || !running.iter().any(|pid| now.contains(pid)) {
            return Err("未检测到两个同时运行的 Player，当前版本可能不支持多开".into());
        }
    }
    Ok(StartOutcome::Started(child.id()))
}

fn local_exe(path:&Path)->bool {
    path.is_absolute() && path.extension().is_some_and(|s|s.eq_ignore_ascii_case("exe"))
        && !path.to_string_lossy().starts_with([ '\\','/' ]) && path.parent().is_some()
}

pub(crate) fn progress(app:&AppHandle,pct:u8,title:&str,sub:&str)->Result<(),String>{
    let cancellable = matches!(*lock(&app.state::<RuntimeState>().launch), Phase::Preparing | Phase::Updating);
    app.emit("flowstrap:launch-progress", LaunchProgress {
        visible: true, cancellable, pct, title: title.into(), sub: sub.into(),
        log_line: format!("{pct}% · {title} · {sub}"),
    }).map_err(|e| e.to_string())
}

fn toast(app:&AppHandle,text:&str){
    let _=app.emit("flowstrap:toast",ToastEvent{text:text.into(),icon:"alert".into()});
}

pub(crate) fn default_config() -> Value {
    json!({
        "schemaVersion": 3,
        "keepInBackground": false,
        "appUpdateChannel": app_update::Channel::default(),
        "theme": {
            "color": "#00AEC9",
            "colorMode": "fixed",
            "scheme": "dark",
            "variant": "expressive",
            "expressiveMotion": true,
            "splashStyle": "m3e"
        },
        "overlay": overlay::Preferences::default(),
        "integrations": {
            "activityTracking": false,
            "serverLocation": false,
            "discordRpc": false,
            "discordAppId": "",
            "discordJoin": false,
            "multiInstance": false
        },
        "customApps": [],
        "engine": {
            "fps": 0,
            "resolutionMode": "default",
            "resolutionWidth": display_resolution::DEFAULT_WIDTH,
            "resolutionHeight": display_resolution::DEFAULT_HEIGHT,
            "renderer": "Automatic",
            "lighting": "Game",
            "texture": "Auto",
            "msaa": "Auto",
            "disableShadows": false,
            "disableAltEnter": false
        },
        "fastFlags": {},
        "font": "Builder Sans",
        "fontScope": "all",
        "customFont": null,
        "mods": [],
        "modCatalog": { "sources": [], "autoCheck": true },
        "deployment": {
            "channel": "LIVE",
            "autoUpdate": true,
            "pinnedPlayerVersion": "",
            "pinnedStudioVersion": "",
            "robloxNetworkMode": "auto",
            "relayProcessName": relay::DEFAULT_PROCESS_NAME
        },
        "recentGames": []
    })
}

fn config_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|e| format!("无法定位 Flowstrap 配置目录: {e}"))?;
    guard_path(&dir.join("config.json"))?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("config.json"))
}

fn mods_root(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法定位 Flowstrap 数据目录: {e}"))?
        .join("mods");
    guard_path(&dir)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn read_config(app: &AppHandle) -> Result<Value, String> {
    let path = config_path(app)?;
    let mut parsed = if path.exists() {
        let text = fs::read_to_string(&path).map_err(|e| format!("读取配置失败: {e}"))?;
        serde_json::from_str::<Value>(&text).map_err(|e|format!("配置损坏，保留原文件 {}：{e}",path.display()))?
    } else { json!({}) };
    // Actions stamps the Tauri package, not Cargo.toml. An explicit choice
    // survives both a manual install and upgrades between release stages.
    if parsed.is_object() && parsed.get("appUpdateChannel").is_none() {
        parsed["appUpdateChannel"] = json!(app_update::Channel::for_version(&app.package_info().version));
    }
    normalize_config(parsed)
}

fn normalize_config(mut cfg:Value)->Result<Value,String>{
    if !cfg.is_object(){return Err("配置必须是 JSON 对象".into());}
    if let Some(rows)=cfg["fastFlags"].as_array(){
        let mut map=Map::new();
        for row in rows {
            let name=row["name"].as_str().ok_or("旧版 FastFlag 缺少名称")?;
            map.insert(name.into(),row["value"].clone());
        }
        cfg["fastFlags"]=Value::Object(map);
    }
    // Keep the scope of existing, explicitly configured Builder Sans overrides.
    if cfg.get("fontScope").is_none() && matches!(cfg["font"].as_str(),Some("Inter"|"Noto Sans SC"|"JetBrains Mono")) {
        cfg["fontScope"] = json!("builder");
    }
    // Before configurable pills, `hud` only affected the location, never recording.
    if let Some(old) = cfg["overlay"]["hud"].as_bool().filter(|_| cfg["overlay"].get("hudRegion").is_none()) {
        cfg["overlay"]["hudRegion"]=json!(old);
        cfg["overlay"]["hud"]=json!(true);
    }
    let assign_chat_key = cfg["overlay"].get("chatShortcut").is_none();
    let mut cfg=merge_defaults(default_config(),cfg);
    app_update::Channel::from_config(&cfg)?;
    for field in ["theme","engine","integrations","deployment","fastFlags"]{
        if !cfg[field].is_object(){return Err(format!("配置项 {field} 必须是对象"));}
    }
    for field in ["mods","customApps","recentGames"]{
        if !cfg[field].as_array().is_some_and(|a|a.iter().all(Value::is_object)) {return Err(format!("配置项 {field} 格式错误"));}
    }
    if !cfg["engine"]["fps"].as_u64().is_some_and(resources::is_valid_fps){return Err("帧率必须在 0–360 内，或设为 9999（无限制）".into());}
    display_resolution::parse_engine_resolution(&cfg["engine"])?;
    let theme=&cfg["theme"];
    if !theme["color"].as_str().and_then(|s|s.strip_prefix('#')).is_some_and(|s|s.len()==6 && s.bytes().all(|b|b.is_ascii_hexdigit()))
        || !matches!(theme["colorMode"].as_str(),Some("fixed"|"time"))
        || !matches!(theme["scheme"].as_str(),Some("dark"|"light"))
        || !matches!(theme["variant"].as_str(),Some("tonal-spot"|"vibrant"|"expressive"|"monochrome"))
        || !matches!(theme["splashStyle"].as_str(),Some("m3e"|"fluent"|"vista"|"minimal")) {return Err("外观配置无效".into());}
    for key in ["activityTracking","serverLocation","discordRpc","discordJoin","multiInstance"] {
        if !cfg["integrations"][key].is_boolean(){return Err(format!("集成开关 {key} 格式错误"));}
    }
    if !enabled(&cfg,"activityTracking"){cfg["integrations"]["serverLocation"]=json!(false);cfg["integrations"]["discordRpc"]=json!(false);}
    if !enabled(&cfg,"discordRpc"){cfg["integrations"]["discordJoin"]=json!(false);}
    let mut overlay:overlay::Preferences=serde_json::from_value(cfg["overlay"].clone()).map_err(|_|"游戏内菜单设置无效")?;
    if assign_chat_key { overlay.assign_chat_shortcut(); }
    overlay.validate()?;
    cfg["overlay"]=json!(overlay);
    community::validate_settings(&cfg["modCatalog"])?;
    game_fonts::validate_config(&cfg)?;
    let channel=normalize_channel(cfg["deployment"]["channel"].as_str().unwrap_or_default())?;
    cfg["deployment"]["channel"]=json!(channel);
    let net_mode=relay::normalize_network_mode(cfg["deployment"]["robloxNetworkMode"].as_str().unwrap_or("auto"))?;
    cfg["deployment"]["robloxNetworkMode"]=json!(net_mode);
    let relay_proc=relay::normalize_process_name(
        cfg["deployment"]["relayProcessName"].as_str().unwrap_or(relay::DEFAULT_PROCESS_NAME)
    )?;
    cfg["deployment"]["relayProcessName"]=json!(relay_proc);
    for key in ["pinnedPlayerVersion", "pinnedStudioVersion"] {
        let pinned = deployment::normalize_pinned_version(cfg["deployment"][key].as_str().unwrap_or_default())?;
        cfg["deployment"][key] = json!(pinned);
    }
    let id=cfg["integrations"]["discordAppId"].as_str().unwrap_or_default();
    if enabled(&cfg,"discordRpc") && !valid_discord_id(id) {
        return Err("请在「集成」中填写 Discord Application ID，或关闭 Discord 状态".into());
    }
    let invalid=validate_flags_for_mode("studio",&cfg["fastFlags"],&[]).rejected;
    if !invalid.is_empty() || object_len(&cfg["fastFlags"])>4096 {return Err("FastFlags 名称、值或数量无效".into());}
    Ok(cfg)
}

fn merge_defaults(defaults: Value, current: Value) -> Value {
    match (defaults, current) {
        (Value::Object(mut defaults), Value::Object(current)) => {
            for (key, value) in current {
                defaults.insert(
                    key.clone(),
                    if let Some(default_value) = defaults.get(&key).cloned() {
                        merge_defaults(default_value, value)
                    } else {
                        value
                    },
                );
            }
            Value::Object(defaults)
        }
        (_, current) => current,
    }
}

fn write_config(app: &AppHandle, config: &Value) -> Result<(), String> {
    let path = config_path(app)?;
    write_json_atomic(&path, config)
}

fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    write_text_atomic(path, &format!("{text}\n"))
}

fn write_text_atomic(path:&Path,text:&str)->Result<(),String>{write_bytes(path,text.as_bytes())}

fn write_bytes(path:&Path,bytes:&[u8])->Result<(),String>{
    guard_path(path)?;
    let parent=path.parent().ok_or("文件路径无效")?;
    fs::create_dir_all(parent).map_err(io_error)?;
    let mut tmp=tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
    tmp.write_all(bytes).map_err(io_error)?;
    tmp.as_file().sync_all().map_err(io_error)?;
    tmp.persist(path).map_err(|e|format!("写入 {} 失败：{e}",path.display()))?;
    Ok(())
}

fn recent_games_from_config(config: &Value) -> Vec<RecentGame> {
    serde_json::from_value(config.get("recentGames").cloned().unwrap_or_else(|| json!([])))
        .unwrap_or_default()
}

fn roblox_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|p| p.join("Roblox"))
}

fn cache_candidates(app:&AppHandle)->Vec<(String,PathBuf)>{
    let mut candidates=Vec::new();
    if let Some(root)=roblox_root(){
        for (name,dir) in [("Roblox 日志","logs"),("Roblox 下载缓存","Downloads")] {candidates.push((name.into(),root.join(dir)));}
    }
    if let Ok(dir)=storage::root(app){candidates.push(("Flowstrap 安装包缓存".into(),dir.join("packages")));}
    candidates
}

fn scan_cache_internal(app: &AppHandle) -> Result<Vec<CacheItem>, String> {
    let mut result = Vec::new();
    for (name, path) in cache_candidates(app) {
        if !path.is_dir() || guard_path(&path).is_err()
        {
            continue;
        }
        let size_mb = bytes_to_mb(directory_size(&path));
        result.push(CacheItem {
            id: stable_id(&path),
            name,
            path: path.display().to_string(),
            size_mb,
            selected: path.ends_with("packages"),
        });
    }
    Ok(result)
}

fn directory_size(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if is_link(&metadata) {
        return 0;
    }
    if metadata.is_file() {
        return metadata.len();
    }
    if !metadata.is_dir() { return 0; }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| directory_size(&entry.path()))
        .sum()
}

fn bytes_to_mb(bytes: u64) -> f64 {
    let value = bytes as f64 / 1024.0 / 1024.0;
    (value * 10.0).round() / 10.0
}

fn scan_mods_internal(app: &AppHandle, config: &Value) -> Result<Vec<ModItem>, String> {
    let root = mods_root(app)?;
    let enabled = config
        .get("mods")
        .and_then(Value::as_array)
        .map(|mods| {
            mods.iter()
                .filter(|m|m["enabled"].as_bool()==Some(true))
                .filter_map(|mod_item| {
                    mod_item
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| mod_item.get("name").and_then(Value::as_str).map(str::to_string))
                })
                .collect::<HashSet<_>>()
        })
        .unwrap_or_default();

    let mut result = Vec::new();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_link(&metadata) || !metadata.is_dir() || entry.file_name().to_string_lossy().starts_with(".import-") {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("未命名 Mod")
            .to_string();
        let id = format!("mod-{}", stable_id(&path));
        let desc = read_mod_description(&path).unwrap_or_else(|| "本地资源覆盖包".to_string());
        let file_count = count_files(&path).saturating_sub(u64::from(path.join("mod.json").is_file()));
        let size = format_bytes(directory_size(&path));
        let community = community::receipt(&path);
        let is_enabled = enabled.contains(&id) || (community.is_none() && enabled.contains(&name));
        let name = community.as_ref().map(|r|r.name.clone()).unwrap_or(name);
        result.push(ModItem {
            id,
            name,
            desc,
            files: file_count,
            size,
            enabled: is_enabled,
            community,
        });
    }
    result.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(result)
}

pub(crate) fn read_mod_description(path: &Path) -> Option<String> {
    let manifest = path.join("mod.json");
    guard_path(&manifest).ok()?;
    if fs::metadata(&manifest).ok()?.len()>65536 {return None;}
    let text = fs::read_to_string(manifest).ok()?;
    let value = serde_json::from_str::<Value>(&text).ok()?;
    value
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn count_files(path: &Path) -> u64 {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return 0;
    };
    if is_link(&metadata) {
        return 0;
    }
    if metadata.is_file() {
        return 1;
    }
    fs::read_dir(path)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| count_files(&entry.path()))
        .sum()
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 * 1024 {
        format!("{} KB", (bytes as f64 / 1024.0).ceil() as u64)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}

pub(crate) fn stable_id(path: &Path) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

fn allowlist_cache_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("player-fastflags.json"))
}

fn load_cached_allowlist(app: &AppHandle) -> (Vec<String>, Option<String>) {
    let fallback = PLAYER_ALLOWED_FLAGS.iter().map(|value| value.to_string()).collect::<Vec<_>>();
    let Ok(path) = allowlist_cache_path(app) else {
        return (fallback, None);
    };
    let Ok(text) = fs::read_to_string(path) else {
        return (fallback, None);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (fallback, None);
    };
    let flags = value
        .get("flags")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|flag| is_valid_flag_name(flag))
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .filter(|items| items.len() >= 12)
        .unwrap_or(fallback);
    let updated_at = value
        .get("updatedAt")
        .and_then(Value::as_str)
        .map(str::to_string);
    (flags, updated_at)
}

fn refresh_player_allowlist_background(app: AppHandle) {
    thread::spawn(move || {
        let net = launcher_network_config(&app);
        let result = fetch_player_allowlist(&app, &net);
        let Ok(flags) = result else {
            return;
        };
        let updated_at = Utc::now().to_rfc3339();
        let value = json!({ "source": "Roblox DevForum", "updatedAt": updated_at, "flags": flags });
        let Ok(path) = allowlist_cache_path(&app) else {
            return;
        };
        if write_json_atomic(&path, &value).is_ok() {
            let _ = app.emit("flowstrap:allowlist-updated", value);
        }
    });
}

fn fetch_player_allowlist(app: &AppHandle, net: &relay::NetworkConfig) -> Result<Vec<String>, String> {
    let fetch_with = |proxy_url: Option<&str>, no_proxy: bool| -> Result<Value, String> {
        let mut builder = Client::builder()
            .https_only(true)
            .timeout(Duration::from_secs(10))
            .user_agent("Flowstrap/0.1 (FastFlag allowlist reader)");
        if let Some(url) = proxy_url {
            let proxy = reqwest::Proxy::all(url).map_err(|e| e.to_string())?;
            builder = builder.proxy(proxy);
        } else if no_proxy {
            builder = builder.no_proxy();
        }
        builder
            .build()
            .map_err(|e| e.to_string())?
            .get("https://devforum.roblox.com/t/allowlist-for-local-client-configuration-via-fast-flags/3966569.json")
            .send()
            .map_err(|e| e.to_string())?
            .error_for_status()
            .map_err(|e| e.to_string())?
            .json()
            .map_err(|e| e.to_string())
    };
    let topic = match net.mode.as_str() {
        "relay" => {
            let ep = ensure_accelerator_relay(app, &net.relay_process_name)?;
            fetch_with(Some(&ep.proxy_url), false)?
        }
        "direct" => fetch_with(None, true)?,
        "system" => fetch_with(None, false)?,
        _ => match fetch_with(None, false) {
            Ok(v) => v,
            Err(first_err) => {
                if let Ok(ep) = ensure_accelerator_relay(app, &net.relay_process_name) {
                    fetch_with(Some(&ep.proxy_url), false).map_err(|_| first_err)?
                } else {
                    return Err(first_err);
                }
            }
        },
    };
    let post = topic
        .pointer("/post_stream/posts")
        .and_then(Value::as_array)
        .and_then(|posts| {
            posts.iter().find(|post| {
                post.get("username").and_then(Value::as_str) == Some("Roblox")
            })
        })
        .and_then(|post| post.get("cooked").and_then(Value::as_str))
        .ok_or_else(|| "Roblox FastFlag 公告格式已更改".to_string())?;
    let pattern = regex::Regex::new(r"<li>\s*((?:DFFlag|DFInt|FFlag|FInt|FString)[A-Za-z0-9_]*)\s*</li>")
        .map_err(|e| e.to_string())?;
    let mut flags = pattern
        .captures_iter(post)
        .filter_map(|capture| capture.get(1).map(|value| value.as_str().to_string()))
        .collect::<Vec<_>>();
    flags.sort();
    flags.dedup();
    if flags.len() < 12 {
        return Err("Roblox FastFlag 公告返回的允许列表不完整".to_string());
    }
    Ok(flags)
}

fn is_valid_flag_name(flag: &str) -> bool {
    !flag.is_empty()
        && flag.len() <= 160
        && flag
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
        && flag.chars().next().is_some_and(|character| character.is_ascii_alphabetic())
}

fn ensure_not_cancelled(app: &AppHandle) -> Result<(), String> {
    match *lock(&app.state::<RuntimeState>().launch) {
        Phase::Cancelled => Err("启动流程已取消".into()),
        Phase::UpdateCancelled => Err("更新已取消".into()),
        _ => Ok(()),
    }
}

fn validate_flags_for_mode(mode: &str, flags: &Value, allowed_flags: &[String]) -> FlagValidation {
    let mut accepted = Map::new();
    let mut rejected = Vec::new();
    let mut warnings = Vec::new();
    let Some(object) = flags.as_object() else {
        return FlagValidation {
            accepted: json!({}),
            rejected: vec!["fastFlags 不是 JSON 对象".to_string()],
            warnings: vec!["FastFlags 已忽略".to_string()],
            allowed: allowed_flags.to_vec(),
        };
    };

    for (key, value) in object {
        let valid_name = is_valid_flag_name(key);
        let valid_value = matches!(value, Value::Bool(_) | Value::Number(_) | Value::String(_))
            && value.as_str().map(|text| text.len() <= 1024).unwrap_or(true);
        if valid_name && valid_value {
            accepted.insert(key.clone(), value.clone());
        } else {
            rejected.push(key.clone());
        }
    }
    if mode == "player" && object.iter().any(|(key,value)| {
        is_valid_flag_name(key)
            && (matches!(value, Value::Bool(_) | Value::Number(_) | Value::String(_))
                && value.as_str().map(|text|text.len()<=1024).unwrap_or(true))
            && !allowed_flags.iter().any(|flag|flag==key)
    }) {
        warnings.push("Player 将尝试写入允许列表外的 FastFlags；Roblox 可能忽略这些设置".to_string());
    }
    if mode == "player" && !rejected.is_empty() {
        warnings.push("Player 有格式无效的 FastFlags，已跳过这些项目".to_string());
    }
    if mode == "studio" && !object.is_empty() {
        warnings.push("Studio 设置将写入本地 ClientAppSettings.json，请以 Studio 内置 Flag Editor 的实际结果为准".to_string());
    }
    FlagValidation {
        accepted: Value::Object(accepted),
        rejected,
        warnings,
        allowed: allowed_flags.to_vec(),
    }
}

fn object_len(value: &Value) -> usize {
    value.as_object().map(Map::len).unwrap_or(0)
}

#[cfg(test)]
mod runtime_hint_tests {
    use super::*;

    #[test]
    fn vulkan_configured_respects_flag_override_and_renderer() {
        assert!(!is_vulkan_configured(&json!({
            "engine": { "renderer": "Automatic" },
            "fastFlags": {}
        })));
        assert!(is_vulkan_configured(&json!({
            "engine": { "renderer": "Vulkan" },
            "fastFlags": {}
        })));
        assert!(is_vulkan_configured(&json!({
            "engine": { "renderer": "Automatic" },
            "fastFlags": { "FFlagDebugGraphicsPreferVulkan": "True" }
        })));
        assert!(!is_vulkan_configured(&json!({
            "engine": { "renderer": "Vulkan" },
            "fastFlags": { "FFlagDebugGraphicsPreferVulkan": false }
        })));
    }
}

