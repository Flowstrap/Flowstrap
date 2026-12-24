//! RB-Linker is explicitly started by the user, independently of the drawer
//! and game lifetime. Only the main window may invoke these commands.
use crate::relay::{self, RelayHandle};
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
    sync::{Arc, OnceLock},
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
    #[serde(default)]
    linked_account_id: Option<String>,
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
        json!({
            "config": &self.config,
            "hasAccount": !self.account.is_empty(),
            "linkedAccountId": self.linked_account_id.as_deref().unwrap_or("")
        })
    }

    fn update(&mut self, mut config: AppConfig, account: Option<String>) -> Result<(), String> {
        let trimmed_proc = config.relay_process_name.trim().to_string();
        if !trimmed_proc.is_empty() {
            config.relay_process_name = trimmed_proc;
        }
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
    failure: Arc<OnceLock<&'static str>>,
    relay: Option<RelayHandle>,
}

impl Run {
    fn running(&self) -> bool {
        self.failure.get().is_none() && !self.task.is_finished()
    }

    async fn status(&self) -> Value {
        let mut status = self.dashboard.status().await;
        let running = self.running();
        status["running"] = json!(running);
        if let Some(ref relay) = self.relay {
            status["relayActive"] = json!(running);
            status["relayProcess"] = json!(relay.status.process_name);
            status["relayIntercepted"] = json!(relay.status.intercepted);
        } else {
            status["relayActive"] = json!(false);
        }
        if !running {
            status["hasQr"] = json!(false);
            status["error"] = json!(self
                .failure
                .get()
                .copied()
                .unwrap_or("联动已意外停止，请重新启动。"));
        }
        status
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
    failure: Arc<OnceLock<&'static str>>,
) {
    let (tx, mut rx) = broadcast::channel::<LinkerEvent>(256);
    let mut changes = dashboard.subscribe();
    let chat = app.state::<crate::overlay::Overlay>().chat.clone();
    let mut phase = chat.subscribe();
    let mut messages = chat.messages();
    let mut next_update = tokio::time::Instant::now();
    let engine = run_engine(chat, Arc::new(config), dashboard.clone(), Some(tx));
    tokio::pin!(engine);
    let result = loop {
        tokio::select! {
            result = &mut engine => break result,
            _ = changes.changed() => changed(&app),
            _ = phase.changed() => {
                crate::overlay::changed(&app);
                changed(&app);
            }
            // Coalesce bursts. Neither text nor login data is broadcast.
            _ = async {
                tokio::time::sleep_until(next_update).await;
                let _ = messages.changed().await;
            } => {
                next_update = tokio::time::Instant::now() + std::time::Duration::from_millis(90);
                let _ = app.emit_to("chat", "flowstrap:chat-update", ());
            }
            message = rx.recv() => match message {
                Ok(event) => {
                    let _ = app.emit_to("main", "rb-linker-event", &event);
                    crate::overlay::linker_event(&app, &event);
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break Ok(()),
            }
        }
    };
    // The engine only returns static UI messages, never raw HTTP errors or QR URLs.
    let _ = failure.set(result.err().unwrap_or("联动已停止，请重新启动。"));
    dashboard.set_qr(None);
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
    linked_account_id: Option<String>,
) -> Result<Value, String> {
    let mut guard = state.0.lock().await;
    if guard.as_ref().is_some_and(Run::running) {
        return Err("请先停止 RB-Linker 再更改配置".into());
    }
    let dir = directory(&app)?;
    let mut saved = load(&dir)?;
    saved.update(config, account)?;
    if let Some(raw_link) = linked_account_id {
        let trimmed = raw_link.trim();
        if trimmed.is_empty() {
            saved.linked_account_id = None;
        } else {
            if !crate::accounts::has_account(&app, trimmed)? {
                return Err("所选的启动账号不存在，请刷新后重试".into());
            }
            saved.linked_account_id = Some(trimmed.to_string());
        }
    }
    vault::write(&dir.join("settings.dat"), &saved).map_err(|_| "无法安全保存 RB-Linker 配置")?;
    *guard = None;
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
        linked_account_id,
    } = load(&dir)?;
    config.roblox_security_cookie = match linked_account_id.as_deref().filter(|s| !s.is_empty()) {
        Some(acc_id) => crate::accounts::get_cookie(&app, acc_id)?,
        None => account,
    };
    config.bili_credential_cache_file = dir.join("bilibili.dat");
    config.validate().map_err(|e| e.to_string())?;

    let mut relay = None;
    match config.roblox_network_mode.as_str() {
        "direct" => {
            config.runtime_roblox_no_proxy = true;
            config.runtime_roblox_proxy = None;
        }
        "relay" => {
            let relay_dir = dir.join("relay");
            let process_name = config.relay_process_name.clone();
            let handle =
                tokio::task::spawn_blocking(move || relay::spawn_relay(&relay_dir, &process_name))
                    .await
                    .map_err(|_| "转发层启动任务意外中断".to_string())??;
            config.runtime_roblox_no_proxy = true;
            config.runtime_roblox_proxy = Some(handle.proxy_url.clone());
            relay = Some(handle);
        }
        _ => {
            config.runtime_roblox_no_proxy = false;
            config.runtime_roblox_proxy = None;
        }
    }

    let dashboard = SharedDashboard::new(64);
    let failure = Arc::new(OnceLock::new());
    let task = tokio::spawn(serve(
        app.clone(),
        config,
        dashboard.clone(),
        failure.clone(),
    ));
    *guard = Some(Run {
        task,
        dashboard,
        failure,
        relay,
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
    crate::overlay::changed(&app);
    changed(&app);
    Ok(())
}

#[tauri::command]
pub(crate) async fn rb_linker_status(
    app: AppHandle,
    state: State<'_, Linker>,
) -> Result<Value, String> {
    let guard = state.0.lock().await;
    let Some(run) = guard.as_ref() else {
        return Ok(json!({"running":false}));
    };
    let mut status = run.status().await;
    let overlay = app.state::<crate::overlay::Overlay>();
    status["chatPhase"] = json!(overlay.chat.phase());
    status["chatIssue"] = json!(*crate::lock(&overlay.chat_issue));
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
    let mut guard = state.0.lock().await;
    if guard.as_ref().is_some_and(Run::running) {
        return Err("请先停止 RB-Linker".into());
    }
    let dir = directory(&app)?;
    let mut saved = load(&dir)?;
    saved.account.clear();
    saved.linked_account_id = None;
    vault::write(&dir.join("settings.dat"), &saved).map_err(|_| "无法清除 Roblox 凭据")?;
    *guard = None;
    match std::fs::remove_file(dir.join("bilibili.dat")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err("无法清除 B 站登录缓存".into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn startup_failure_reports_only_its_stage_and_clears_the_qr() {
        let dashboard = SharedDashboard::new(8);
        dashboard.set_qr(Some("test-only-qr".into()));
        dashboard.error("private diagnostics".to_owned()).await;
        let run = Run {
            task: tokio::spawn(std::future::pending()),
            dashboard,
            failure: Arc::default(),
            relay: None,
        };
        run.failure.set("未找到直播间，请检查直播间号。").unwrap();
        let status = run.status().await;
        assert_eq!(status["error"], "未找到直播间，请检查直播间号。");
        assert_eq!(status["hasQr"], false);
        assert_eq!(status["running"], false);
        assert_eq!(status["relayActive"], false);
        assert!(!status.to_string().contains("test-only-qr"));
        assert!(!status.to_string().contains("private diagnostics"));
        run.task.abort();
    }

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
            failure: Arc::default(),
            relay: None,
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
            roblox_network_mode: "relay".into(),
            relay_process_name: "RobloxStudioBeta.exe".into(),
            ..Default::default()
        };
        stored
            .update(cfg.clone(), Some("test-only-credential".into()))
            .unwrap();
        stored.update(cfg.clone(), None).unwrap();
        stored.update(cfg, Some(String::new())).unwrap();
        assert_eq!(stored.account, "test-only-credential");
        assert_eq!(stored.config.roblox_network_mode, "relay");
        assert_eq!(stored.config.relay_process_name, "RobloxStudioBeta.exe");
        assert_eq!(stored.public()["hasAccount"], true);
        assert!(!stored.public().to_string().contains("test-only-credential"));
        assert!(stored.update(AppConfig::default(), None).is_err());
        assert!(stored
            .update(
                AppConfig {
                    bili_room_id: 123,
                    roblox_network_mode: "relay".into(),
                    relay_process_name: "../bad.exe".into(),
                    ..Default::default()
                },
                None
            )
            .is_err());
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
