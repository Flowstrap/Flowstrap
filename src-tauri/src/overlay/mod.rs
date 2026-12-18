//! External companion windows. IPC never accepts a process id, HWND, executable or join URI.
use crate::{activity, lock, Target};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod hud;
pub(crate) mod layout;
#[cfg(windows)]
mod native;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Preferences {
    enabled: bool,
    shortcut: String,
    save_shortcut: String,
    auto_replay: bool,
    hud: bool,
    monitor_fallback: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            shortcut: "Alt+F".into(),
            save_shortcut: "Alt+Shift+S".into(),
            auto_replay: true,
            hud: false,
            monitor_fallback: false,
        }
    }
}

// These bits are the MOD_* constants accepted by RegisterHotKey. No unmodified
// keys, Windows shortcuts, or reserved F12; Escape belongs to the menu only.
fn chord(text: &str) -> Result<(u32, u32), String> {
    let invalid = || "请使用 Ctrl、Alt 或 Shift 搭配字母、数字或 F1–F11".to_owned();
    let (mods, key) = text.rsplit_once('+').ok_or_else(invalid)?;
    let mut bits = 0;
    for m in mods.split('+') {
        let bit = match m {
            "Alt" => 1,
            "Ctrl" => 2,
            "Shift" => 4,
            _ => return Err(invalid()),
        };
        if bits & bit != 0 {
            return Err(invalid());
        }
        bits |= bit;
    }
    let vk = match key.as_bytes() {
        [b @ (b'A'..=b'Z' | b'0'..=b'9')] => u32::from(*b),
        _ => {
            0x6f + key
                .strip_prefix('F')
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|n| (1..=11).contains(n))
                .ok_or_else(invalid)?
        }
    };
    if bits == 1 && vk == 0x73 {
        return Err("Alt+F4 已用于关闭窗口".into());
    }
    Ok((bits, vk))
}
impl Preferences {
    pub fn validate(&self) -> Result<(), String> {
        if chord(&self.shortcut)? == chord(&self.save_shortcut)? {
            return Err("菜单和回放不能使用相同的快捷键".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Room {
    #[serde(skip)]
    pub pid: u32,
    pub title: String,
    pub region: String,
    pub place_id: String,
    pub job_id: String,
    pub link: Option<String>,
}

impl Room {
    fn uri(&self) -> String {
        format!(
            "roblox://experiences/start?placeId={}&gameInstanceId={}",
            self.place_id, self.job_id
        )
    }
    fn matches(&self, job: Option<&str>, ids: &[u32]) -> bool {
        self.link.is_some() && Some(self.job_id.as_str()) == job && ids == [self.pid]
    }
}

#[derive(Default, Clone)]
struct Settings {
    prefs: Preferences,
    theme: Value,
    tracking: bool,
    rpc: bool,
    rpc_available: bool,
}

#[derive(Default)]
pub(crate) struct Overlay {
    settings: Mutex<Settings>,
    layout: Mutex<layout::Layout>,
    room: Mutex<Option<Room>>,
    #[cfg(windows)]
    target: Mutex<Option<native::Player>>,
    #[cfg(windows)]
    capture: capture::Recorder,
    #[cfg(windows)]
    notices: Mutex<std::collections::VecDeque<native::island::Notice>>,
    thread: AtomicU32,
    ready: AtomicBool,
    active_key: Mutex<Option<String>>,
}

pub(crate) fn setup(app: &mut tauri::App) -> tauri::Result<()> {
    #[cfg(windows)]
    {
        let handle = app.handle().clone();
        app.get_webview_window("main")
            .unwrap()
            .on_window_event(move |event| {
                if let tauri::WindowEvent::Destroyed = event {
                    handle
                        .state::<Overlay>()
                        .ready
                        .store(false, Ordering::Release);
                    native::notify(&handle, native::QUIT);
                    if handle.try_state::<crate::linker::Linker>().is_some() {
                        crate::linker::shutdown(handle.clone());
                    }
                    let app = handle.clone();
                    std::thread::spawn(move || {
                        app.state::<Overlay>().capture.shutdown();
                    });
                }
            });
        layout::restore(app.handle());
        native::start(app.handle().clone());
    }
    Ok(())
}

pub(crate) fn linker_event(app: &AppHandle, event: &rb_linker::models::LinkerEvent) {
    #[cfg(windows)]
    native::island::enqueue(app, event);
}

#[tauri::command]
pub(crate) fn island_signal(window: WebviewWindow, signal: String) -> Result<(), String> {
    #[cfg(windows)]
    if window.label() == "island" {
        return native::island::signal(&window, &signal);
    }
    Err("仅游戏提示窗可执行此操作".into())
}

pub(crate) fn tracking(app: &AppHandle, config: &Value) {
    let state = app.state::<Overlay>();
    let mut settings = lock(&state.settings);
    settings.tracking = crate::enabled(config, "activityTracking");
    settings.rpc = crate::enabled(config, "discordRpc");
    settings.rpc_available = crate::valid_discord_id(
        config["integrations"]["discordAppId"]
            .as_str()
            .unwrap_or_default(),
    );
    if !settings.tracking {
        *lock(&state.room) = None;
    }
    drop(settings);
    changed(app);
}

pub(crate) fn room(app: &AppHandle, next: Option<Room>) {
    let state = app.state::<Overlay>();
    let settings = lock(&state.settings);
    let mut current = lock(&state.room);
    if *current == next || !settings.tracking {
        return;
    }
    *current = next;
    drop(current);
    drop(settings);
    changed(app);
}

fn changed(app: &AppHandle) {
    #[cfg(windows)]
    native::notify(app, native::UPDATE);
    let _ = app.emit_to("overlay", "flowstrap:overlay-update", ());
}

#[tauri::command]
pub(crate) fn configure_overlay(
    window: WebviewWindow,
    prefs: Preferences,
    theme: Value,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("仅主窗口可以更改设置".into());
    }
    prefs.validate()?;
    let app = window.app_handle();
    let state = app.state::<Overlay>();
    {
        let mut current = lock(&state.settings);
        current.prefs = prefs.clone();
        current.theme = theme;
    }
    #[cfg(windows)]
    {
        state.ready.store(true, Ordering::Release);
        if !prefs.enabled {
            state.capture.stop();
        }
    }
    changed(app);
    Ok(())
}

#[tauri::command]
pub(crate) fn overlay_snapshot(window: WebviewWindow) -> Result<Value, String> {
    let app = window.app_handle();
    let state = app.state::<Overlay>();
    let settings = lock(&state.settings).clone();
    let mut data = json!({
        "prefs":settings.prefs, "theme":settings.theme, "tracking":settings.tracking,
        "layout": *lock(&state.layout),
        "rpc":settings.rpc, "rpcAvailable":settings.rpc_available
    });
    #[cfg(windows)]
    {
        if let Some(key) = lock(&state.active_key).as_ref() {
            data["prefs"]["shortcut"] = json!(key);
        }
        let target = *lock(&state.target);
        if settings.tracking {
            data["room"] = json!(lock(&state.room)
                .as_ref()
                .filter(|r| target.is_some_and(|p| r.pid == p.pid)));
        }
        data["capture"] = json!(state.capture.status());
    }
    Ok(data)
}

#[tauri::command]
pub(crate) async fn overlay_audio(
    window: WebviewWindow,
    volume: Option<u8>,
    muted: Option<bool>,
) -> Result<Value, String> {
    #[cfg(windows)]
    {
        let player = native::menu_target(&window)?;
        tauri::async_runtime::spawn_blocking(move || audio::session(player.pid, volume, muted))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[tauri::command]
pub(crate) fn overlay_action(
    window: WebviewWindow,
    action: String,
    job: Option<String>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let app = window.app_handle();
        if action == "stop" && window.label() == "main" {
            app.state::<Overlay>().capture.pause();
            return Ok(());
        }
        if window.label() == "overlay" {
            let message = match action.as_str() {
                "ready" => Some(native::READY),
                "close" => Some(native::CLOSE),
                "dismissed" => Some(native::DISMISSED),
                _ => None,
            };
            if let Some(message) = message {
                return native::from_menu(&window, message);
            }
        }
        let player = native::menu_target(&window)?;
        let state = app.state::<Overlay>();
        let prefs = lock(&state.settings).clone();
        match action.as_str() {
            "rpc" => {
                if !prefs.tracking || !prefs.rpc_available {
                    return Err("请先在集成中启用活动追踪并填写 Discord Application ID".into());
                }
                app.emit_to("main", "flowstrap:overlay-rpc", !prefs.rpc)
                    .map_err(|e| e.to_string())
            }
            "rejoin" => {
                let room = current_room(app, job.as_deref())?;
                native::from_menu(&window, native::CLOSE)?;
                app.emit_to("main", "flowstrap:rejoin", room.job_id)
                    .map_err(|e| e.to_string())
            }
            "record" | "save" => state.capture.command(app, player, &action, &prefs.prefs),
            _ => Err("未知菜单操作".into()),
        }
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

fn current_room(app: &AppHandle, expected: Option<&str>) -> Result<Room, String> {
    let state = app.state::<Overlay>();
    let room = lock(&state.room)
        .clone()
        .ok_or("未识别到房间，请检查活动追踪")?;
    if !room.matches(expected, &activity::running(Target::Player.exe())?) {
        return Err("房间已变化、非公开或正在多开，未关闭游戏".into());
    }
    Ok(room)
}

pub(crate) fn reconnect(app: &AppHandle, job: &str) -> Result<String, String> {
    #[cfg(windows)]
    {
        let room = current_room(app, Some(job))?;
        let state = app.state::<Overlay>();
        let player = lock(&state.target)
            .filter(|p| p.pid == room.pid)
            .ok_or("无法确认当前 Player 窗口")?;
        crate::progress(app, 2, "正在重连原房间", "正在等待 Roblox Player 正常退出")?;
        crate::ensure_not_cancelled(app)?;
        native::request_close(player)?;
        Ok(room.uri())
    }
    #[cfg(not(windows))]
    Err("仅支持 Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_overlay_settings_get_auto_replay_unless_disabled() {
        let legacy: Preferences = serde_json::from_value(json!({"shortcut":"Ctrl+F"})).unwrap();
        assert!(legacy.auto_replay);
        assert_eq!(legacy.shortcut, "Ctrl+F");
        let off: Preferences = serde_json::from_value(json!({"autoReplay":false})).unwrap();
        assert!(!off.auto_replay);
        assert_eq!(json!(off)["autoReplay"], false);
    }
    #[test]
    fn reconnect_only_targets_the_confirmed_public_instance() {
        let job = "00000000-1111-2222-3333-444444444444";
        let mut room = Room {
            pid: 42,
            title: String::new(),
            region: String::new(),
            place_id: "123".into(),
            job_id: job.into(),
            link: Some(crate::discord::join_url("123", job)),
        };
        assert_eq!(
            room.uri(),
            format!("roblox://experiences/start?placeId=123&gameInstanceId={job}")
        );
        assert!(room.matches(Some(job), &[42]));
        assert!(!room.matches(Some("stale"), &[42]));
        assert!(!room.matches(Some(job), &[43]));
        assert!(!room.matches(Some(job), &[42, 43]));
        room.link = None;
        assert!(!room.matches(Some(job), &[42]));
        assert!(json!(room).get("pid").is_none());
    }
    #[test]
    fn shortcuts_are_scoped_chords() {
        assert_eq!(chord("Alt+F"), Ok((1, 70)));
        assert_eq!(chord("Ctrl+Shift+F11"), Ok((6, 122)));
        for s in [
            "F",
            "Alt+Alt+F",
            "Alt+F4",
            "Alt+F12",
            "Win+D",
            "Ctrl+;",
            "Alt+É",
            "Ctrl+F0",
        ] {
            assert!(chord(s).is_err());
        }
        let p = Preferences {
            shortcut: "Shift+Alt+S".into(),
            ..Default::default()
        };
        assert!(p.validate().is_err());
    }
}
