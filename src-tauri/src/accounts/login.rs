//! Interactive official Roblox login window using an isolated WebView2 profile.
//! No script injection or anti-bot bypass: the user signs in directly on
//! https://www.roblox.com/login, completes any 2FA/CAPTCHA themselves, and the
//! temporary WebView2 cookies are cleared immediately after saving to DPAPI.

use super::Accounts;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};

fn is_roblox_domain(domain: &str) -> bool {
    let cleaned = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let cleaned = cleaned.strip_prefix('.').unwrap_or(&cleaned);
    cleaned == "roblox.com" || cleaned.ends_with(".roblox.com")
}

#[cfg(windows)]
mod platform {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        sync::{mpsc, Arc},
        thread,
        time::{Duration, Instant},
    };
    use tauri::{Emitter, WebviewUrl, WebviewWindowBuilder, WindowEvent};
    use webview2_com::{
        take_pwstr, Microsoft::Web::WebView2::Win32::ICoreWebView2_2, GetCookiesCompletedHandler,
    };
    use windows::core::{Interface, HSTRING, PWSTR};

    const LOGIN_LABEL: &str = "account-login";
    const LOGIN_URL: &str = "https://www.roblox.com/login";

    fn emit_login_status(app: &AppHandle, state: &str, message: impl Into<String>) {
        let msg = message.into();
        let _ = app.emit_to(
            "main",
            "flowstrap:account-login-status",
            serde_json::json!({ "state": state, "message": msg }),
        );
    }

    fn emit_toast(app: &AppHandle, text: impl Into<String>, icon: &str) {
        let _ = app.emit_to(
            "main",
            "flowstrap:toast",
            serde_json::json!({ "text": text.into(), "icon": icon }),
        );
    }

    fn is_logged_in_url(window: &tauri::WebviewWindow) -> bool {
        let Ok(url) = window.url() else {
            return false;
        };
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        if !is_roblox_domain(&host) {
            return false;
        }
        let path = url.path().to_ascii_lowercase();
        !path.starts_with("/login")
            && !path.starts_with("/newlogin")
            && !path.starts_with("/account/signupredir")
    }

    fn read_roblox_cookie_for_uri(
        window: &tauri::WebviewWindow,
        uri: &str,
    ) -> Result<Option<String>, String> {
        let target = HSTRING::from(uri);
        let (tx, rx) = mpsc::channel::<Result<Option<String>, String>>();
        window
            .with_webview(move |webview| {
                let core = match unsafe { webview.controller().CoreWebView2() } {
                    Ok(core) => core,
                    Err(e) => {
                        let _ = tx.send(Err(format!("无法访问 WebView2 核心（0x{:08X}）", e.code().0 as u32)));
                        return;
                    }
                };
                let core2 = match core.cast::<ICoreWebView2_2>() {
                    Ok(core2) => core2,
                    Err(e) => {
                        let _ = tx.send(Err(format!("WebView2 版本不支持 Cookie 接口（0x{:08X}）", e.code().0 as u32)));
                        return;
                    }
                };
                let manager = match unsafe { core2.CookieManager() } {
                    Ok(manager) => manager,
                    Err(e) => {
                        let _ = tx.send(Err(format!("无法打开 Cookie 管理器（0x{:08X}）", e.code().0 as u32)));
                        return;
                    }
                };
                let tx_cb = tx.clone();
                let handler = GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                    if let Err(e) = status {
                        let _ = tx_cb.send(Err(format!("读取登录 Cookie 失败（0x{:08X}）", e.code().0 as u32)));
                        return Ok(());
                    }
                    let mut found = None;
                    if let Some(list) = list {
                        let mut count = 0u32;
                        if unsafe { list.Count(&mut count) }.is_ok() {
                            for i in 0..count {
                                let Ok(cookie) = (unsafe { list.GetValueAtIndex(i) }) else {
                                    continue;
                                };
                                let mut name_ptr = PWSTR::null();
                                let mut val_ptr = PWSTR::null();
                                let mut domain_ptr = PWSTR::null();
                                let name_ok = unsafe { cookie.Name(&mut name_ptr) }.is_ok();
                                let val_ok = unsafe { cookie.Value(&mut val_ptr) }.is_ok();
                                let dom_ok = unsafe { cookie.Domain(&mut domain_ptr) }.is_ok();
                                let name = if name_ok && !name_ptr.is_null() {
                                    take_pwstr(name_ptr)
                                } else {
                                    String::new()
                                };
                                let value = if val_ok && !val_ptr.is_null() {
                                    take_pwstr(val_ptr)
                                } else {
                                    String::new()
                                };
                                let domain = if dom_ok && !domain_ptr.is_null() {
                                    take_pwstr(domain_ptr)
                                } else {
                                    String::new()
                                };
                                if name == ".ROBLOSECURITY"
                                    && is_roblox_domain(&domain)
                                    && !value.trim().is_empty()
                                {
                                    found = Some(value);
                                    break;
                                }
                            }
                        }
                    }
                    let _ = tx_cb.send(Ok(found));
                    Ok(())
                }));
                if let Err(e) = unsafe { manager.GetCookies(&target, &handler) } {
                    let _ = tx.send(Err(format!("发起 Cookie 读取失败（0x{:08X}）", e.code().0 as u32)));
                }
            })
            .map_err(|e| format!("无法调度登录窗口读取：{e}"))?;

        rx.recv_timeout(Duration::from_secs(4))
            .map_err(|_| "读取登录窗口 Cookie 超时".to_string())?
    }

    fn read_roblox_cookie(window: &tauri::WebviewWindow) -> Result<Option<String>, String> {
        // Query all cookies in the isolated login profile first so cookies scoped
        // to .roblox.com / roblox.com / subdomains are never missed by URI matching.
        match read_roblox_cookie_for_uri(window, "") {
            Ok(Some(cookie)) => Ok(Some(cookie)),
            Ok(None) => read_roblox_cookie_for_uri(window, "https://www.roblox.com"),
            Err(first_err) => match read_roblox_cookie_for_uri(window, "https://www.roblox.com") {
                Ok(val) => Ok(val),
                Err(_) => Err(first_err),
            },
        }
    }

    fn clear_cookies(window: &tauri::WebviewWindow) {
        let (tx, rx) = mpsc::channel::<()>();
        let dispatched = window.with_webview(move |webview| {
            if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
                if let Ok(core2) = core.cast::<ICoreWebView2_2>() {
                    if let Ok(manager) = unsafe { core2.CookieManager() } {
                        let _ = unsafe { manager.DeleteAllCookies() };
                    }
                }
            }
            let _ = tx.send(());
        });
        if dispatched.is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(800));
        }
    }

    fn cookie_fingerprint(raw: &str) -> [u8; 32] {
        Sha256::digest(raw.as_bytes()).into()
    }

    pub(super) fn open_login_window(app: AppHandle) -> Result<(), String> {
        if let Some(existing) = app.get_webview_window(LOGIN_LABEL) {
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
            emit_login_status(&app, "waiting", "已聚焦 Roblox 官方登录窗口，完成登录后会自动保存。");
            return Ok(());
        }

        let state = app.state::<Accounts>();
        if state.login_busy.swap(true, Ordering::AcqRel) {
            return Err("登录窗口正在打开中，请稍候".into());
        }

        let base_dir = match super::super::accounts_dir(&app) {
            Ok(dir) => dir,
            Err(err) => {
                state.login_busy.store(false, Ordering::Release);
                return Err(err);
            }
        };
        if let Err(err) = std::fs::create_dir_all(&base_dir) {
            state.login_busy.store(false, Ordering::Release);
            return Err(crate::io_error(err));
        }
        let temp_profile = match tempfile::Builder::new()
            .prefix("flowstrap-login-")
            .tempdir_in(&base_dir)
        {
            Ok(dir) => dir,
            Err(err) => {
                state.login_busy.store(false, Ordering::Release);
                return Err(crate::io_error(err));
            }
        };

        let url = LOGIN_URL.parse().map_err(|_| {
            state.login_busy.store(false, Ordering::Release);
            "登录地址无效".to_string()
        })?;

        let window = match WebviewWindowBuilder::new(&app, LOGIN_LABEL, WebviewUrl::External(url))
            .title("登录 Roblox 账号")
            .data_directory(temp_profile.path().to_path_buf())
            .inner_size(520.0, 720.0)
            .min_inner_size(420.0, 560.0)
            .center()
            .resizable(true)
            .build()
        {
            Ok(win) => win,
            Err(err) => {
                state.login_busy.store(false, Ordering::Release);
                return Err(format!("无法打开登录窗口：{err}"));
            }
        };

        emit_login_status(
            &app,
            "waiting",
            "已打开 Roblox 官方登录窗口，完成登录与双重验证后会自动保存并关闭窗口。",
        );

        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_ev = stop.clone();
        let app_ev = app.clone();
        window.on_window_event(move |event| {
            if matches!(event, WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }) {
                stop_ev.store(true, Ordering::Release);
                app_ev
                    .state::<Accounts>()
                    .login_busy
                    .store(false, Ordering::Release);
            }
        });

        let poll_app = app.clone();
        thread::spawn(move || {
            let _temp_guard = temp_profile;
            let mut last_attempt: Option<([u8; 32], Instant)> = None;
            let mut last_reported_err: Option<(String, Instant)> = None;
            let mut logged_in_since: Option<Instant> = None;
            let mut notified_missing_cookie = false;

            while !stop.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1000));
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let Some(win) = poll_app.get_webview_window(LOGIN_LABEL) else {
                    break;
                };

                let on_app_page = is_logged_in_url(&win);
                if on_app_page {
                    logged_in_since.get_or_insert_with(Instant::now);
                } else {
                    logged_in_since = None;
                    notified_missing_cookie = false;
                }

                let raw_cookie = match read_roblox_cookie(&win) {
                    Ok(Some(cookie)) => cookie,
                    Ok(None) => {
                        if let Some(since) = logged_in_since {
                            if !notified_missing_cookie && since.elapsed() >= Duration::from_secs(4) {
                                notified_missing_cookie = true;
                                let msg = "已进入 Roblox 页面，但尚未读取到 .ROBLOSECURITY Cookie，请稍候或改用手动粘贴。";
                                emit_login_status(&poll_app, "error", msg);
                                emit_toast(&poll_app, msg, "alert");
                            }
                        }
                        continue;
                    }
                    Err(err) => {
                        if on_app_page {
                            let should_report = last_reported_err.as_ref().is_none_or(|(prev, at)| {
                                prev != &err || at.elapsed() >= Duration::from_secs(12)
                            });
                            if should_report {
                                last_reported_err = Some((err.clone(), Instant::now()));
                                emit_login_status(&poll_app, "error", &err);
                                emit_toast(&poll_app, &err, "alert");
                            }
                        }
                        continue;
                    }
                };

                let fp = cookie_fingerprint(&raw_cookie);
                if let Some((prev_fp, at)) = last_attempt {
                    if prev_fp == fp && at.elapsed() < Duration::from_secs(6) {
                        continue;
                    }
                }
                last_attempt = Some((fp, Instant::now()));
                emit_login_status(&poll_app, "verifying", "检测到 Roblox 登录，正在验证并保存账号…");

                match super::super::save_cookie_and_notify(&poll_app, raw_cookie, None, None, false)
                {
                    Ok(summary) => {
                        stop.store(true, Ordering::Release);
                        let label = if summary.display_name.is_empty() {
                            summary.username
                        } else {
                            summary.display_name
                        };
                        let msg = format!("已自动保存启动账号 {label}");
                        emit_login_status(&poll_app, "saved", &msg);
                        emit_toast(&poll_app, msg, "checkCircle");
                        clear_cookies(&win);
                        let _ = win.close();
                        break;
                    }
                    Err(err) => {
                        let should_report = last_reported_err.as_ref().is_none_or(|(prev, at)| {
                            prev != &err || at.elapsed() >= Duration::from_secs(12)
                        });
                        if should_report {
                            last_reported_err = Some((err.clone(), Instant::now()));
                            let msg = format!("检测到登录但保存失败：{err}");
                            emit_login_status(&poll_app, "error", &msg);
                            emit_toast(&poll_app, msg, "alert");
                        }
                    }
                }
            }
            poll_app
                .state::<Accounts>()
                .login_busy
                .store(false, Ordering::Release);
        });

        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn open_login_window(app: AppHandle) -> Result<(), String> {
    platform::open_login_window(app)
}

#[cfg(not(windows))]
pub(super) fn open_login_window(_app: AppHandle) -> Result<(), String> {
    Err("官方登录窗口仅支持 Windows，请使用手动导入凭据".into())
}

#[cfg(test)]
mod tests {
    use super::is_roblox_domain;

    #[test]
    fn matches_only_roblox_domains() {
        assert!(is_roblox_domain(".roblox.com"));
        assert!(is_roblox_domain("roblox.com"));
        assert!(is_roblox_domain("www.roblox.com"));
        assert!(is_roblox_domain("auth.roblox.com."));
        assert!(!is_roblox_domain("evilroblox.com"));
        assert!(!is_roblox_domain("roblox.com.evil.example"));
        assert!(!is_roblox_domain(""));
    }
}
