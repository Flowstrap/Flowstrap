//! RB-Linker is explicitly started by the user, independently of the drawer
//! and game lifetime. Only the main window may invoke these commands.
use rb_linker::{
    config::AppConfig,
    engine::run_engine,
    models::{LinkerEvent, SharedDashboard},
    vault,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{
    sync::{broadcast, Mutex},
    task::JoinHandle,
};

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    config: AppConfig,
    account: String,
}

fn directory(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map(|dir| dir.join("rb-linker"))
        .map_err(|_| "无法定位 RB-Linker 配置目录")?;
    crate::guard_path(&dir.join("settings.dat"))?;
    crate::guard_path(&dir.join("bilibili.dat"))?;
    Ok(dir)
}

fn load(dir: &std::path::Path) -> Result<Stored, String> {
    vault::read(&dir.join("settings.dat"))
        .map(Option::unwrap_or_default)
        .map_err(|_| {
            "无法解密 RB-Linker 配置，请使用保存时的 Windows 账户。原配置未被覆盖。".into()
        })
}

impl Stored {
    fn public(&self) -> Value {
        json!({"config": &self.config, "hasAccount": !self.account.is_empty()})
    }

    fn update(&mut self, config: AppConfig, account: Option<String>) -> Result<(), String> {
        config.validate_settings().map_err(|e| e.to_string())?;
        if let Some(raw) = account.filter(|s| !s.trim().is_empty()) {
            let value = raw.trim();
            let value = value.strip_prefix(".ROBLOSECURITY=").unwrap_or(value);
            if value.is_empty()
                || value.len() > 8192
                || value.bytes().any(|b| !b.is_ascii_graphic() || b == b';')
            {
                return Err("Roblox 凭据格式不正确，请勿输入完整的 Cookie 头。".into());
            }
            self.account = value.into();
        }
        self.config = config;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Linker(Mutex<Option<Run>>);

struct Run {
    task: JoinHandle<()>,
    dashboard: SharedDashboard,
    failed: Arc<AtomicBool>,
}

impl Run {
    fn running(&self) -> bool {
        !self.failed.load(Ordering::Acquire) && !self.task.is_finished()
    }
}

fn changed(app: &AppHandle) {
    // Only the main window can pull a QR image. No login data in broadcast events.
    let _ = app.emit_to("main", "rb-linker-status", ());
}

async fn serve(
    app: AppHandle,
    config: AppConfig,
    dashboard: SharedDashboard,
    failed: Arc<AtomicBool>,
) {
    let (tx, mut rx) = broadcast::channel::<LinkerEvent>(256);
    let mut changes = dashboard.subscribe();
    let engine = run_engine(Arc::new(config), dashboard.clone(), Some(tx));
    tokio::pin!(engine);
    loop {
        tokio::select! {
            _ = &mut engine => break,
            _ = changes.changed() => changed(&app),
            message = rx.recv() => match message {
                Ok(event) => {
                    let _ = app.emit_to("main", "rb-linker-event", &event);
                    crate::overlay::linker_event(&app, &event);
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
    // Do not forward raw HTTP errors: they can contain QR polling URLs.
    dashboard.set_qr(None);
    failed.store(true, Ordering::Release);
    changed(&app);
}

#[tauri::command]
pub(crate) async fn rb_linker_get_config(
    app: AppHandle,
    state: State<'_, Linker>,
) -> Result<Value, String> {
    let _guard = state.0.lock().await;
    Ok(load(&directory(&app)?)?.public())
}

#[tauri::command]
pub(crate) async fn rb_linker_save_config(
    app: AppHandle,
    state: State<'_, Linker>,
    config: AppConfig,
    account: Option<String>,
) -> Result<Value, String> {
    let guard = state.0.lock().await;
    if guard.as_ref().is_some_and(Run::running) {
        return Err("请先停止 RB-Linker 再更改配置".into());
    }
    let dir = directory(&app)?;
    let mut saved = load(&dir)?;
    saved.update(config, account)?;
    vault::write(&dir.join("settings.dat"), &saved).map_err(|_| "无法安全保存 RB-Linker 配置")?;
    Ok(saved.public())
}

#[tauri::command]
pub(crate) async fn rb_linker_start(
    app: AppHandle,
    state: State<'_, Linker>,
) -> Result<(), String> {
    let mut guard = state.0.lock().await;
    if guard.as_ref().is_some_and(Run::running) {
        return Ok(());
    }
    let dir = directory(&app)?;
    let Stored {
        mut config,
        account,
    } = load(&dir)?;
    config.roblox_security_cookie = account;
    config.bili_credential_cache_file = dir.join("bilibili.dat");
    config.validate().map_err(|e| e.to_string())?;
    let dashboard = SharedDashboard::new(64);
    let failed = Arc::new(AtomicBool::new(false));
    let task = tokio::spawn(serve(
        app.clone(),
        config,
        dashboard.clone(),
        failed.clone(),
    ));
    *guard = Some(Run {
        task,
        dashboard,
        failed,
    });
    changed(&app);
    Ok(())
}

async fn stop(state: &Linker) {
    let mut guard = state.0.lock().await;
    if let Some(run) = guard.take() {
        run.task.abort();
        let _ = run.task.await;
    }
}

pub(crate) fn shutdown(app: AppHandle) {
    tauri::async_runtime::spawn(async move { stop(&app.state::<Linker>()).await });
}

#[tauri::command]
pub(crate) async fn rb_linker_stop(app: AppHandle, state: State<'_, Linker>) -> Result<(), String> {
    stop(&state).await;
    changed(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn rb_linker_status(state: State<'_, Linker>) -> Result<Value, String> {
    let guard = state.0.lock().await;
    let Some(run) = guard.as_ref() else {
        return Ok(json!({"running":false}));
    };
    if !run.running() {
        return Ok(
            json!({"running":false,"error":"连接失败，请检查网络、B 站登录状态和直播间号后重试。"}),
        );
    }
    let mut status = run.dashboard.status().await;
    status["running"] = json!(true);
    Ok(status)
}

#[tauri::command]
pub(crate) async fn rb_linker_qr(state: State<'_, Linker>) -> Result<Option<String>, String> {
    Ok(state
        .0
        .lock()
        .await
        .as_ref()
        .filter(|run| run.running())
        .and_then(|run| run.dashboard.qr()))
}

#[tauri::command]
pub(crate) async fn rb_linker_logout(
    app: AppHandle,
    state: State<'_, Linker>,
) -> Result<(), String> {
    let guard = state.0.lock().await;
    if guard.as_ref().is_some_and(Run::running) {
        return Err("请先停止 RB-Linker".into());
    }
    let dir = directory(&app)?;
    let mut saved = load(&dir)?;
    saved.account.clear();
    vault::write(&dir.join("settings.dat"), &saved).map_err(|_| "无法清除 Roblox 凭据")?;
    match std::fs::remove_file(dir.join("bilibili.dat")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("无法清除 B 站登录缓存".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn stop_cancels_the_run_and_releases_the_qr() {
        let state = Linker::default();
        let dashboard = SharedDashboard::new(32);
        let mut updates = dashboard.subscribe();
        dashboard.set_qr(Some("test-only-qr".into()));
        updates.changed().await.unwrap();
        let status = dashboard.status().await;
        assert_eq!(status["hasQr"], true);
        assert!(!status.to_string().contains("test-only-qr"));
        let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = receiver.await;
        });
        *state.0.lock().await = Some(Run {
            task,
            dashboard,
            failed: Arc::default(),
        });
        stop(&state).await;
        assert!(sender.is_closed());
        assert!(state.0.lock().await.is_none());
        stop(&state).await;
    }

    #[test]
    fn no_secret_in_config_or_status() {
        let mut stored = Stored::default();
        let cfg = AppConfig {
            bili_room_id: 123,
            ..Default::default()
        };
        stored
            .update(cfg.clone(), Some("test-only-credential".into()))
            .unwrap();
        stored.update(cfg.clone(), None).unwrap();
        stored.update(cfg, Some(String::new())).unwrap();
        assert_eq!(stored.account, "test-only-credential");
        assert_eq!(stored.public()["hasAccount"], true);
        assert!(!stored.public().to_string().contains("test-only-credential"));
        assert!(stored.update(AppConfig::default(), None).is_err());
        assert!(!stored.config.auto_accept);
        #[cfg(windows)]
        {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.dat");
            vault::write(&path, &stored).unwrap();
            assert_eq!(load(dir.path()).unwrap().account, stored.account);
            assert!(
                !String::from_utf8_lossy(&std::fs::read(&path).unwrap()).contains(&stored.account)
            );
        }
    }
}
