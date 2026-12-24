//! Interactive official Roblox login window using an isolated WebView2 profile.
//! No script injection or anti-bot bypass: the user signs in directly on
//! https://www.roblox.com/login, completes any 2FA/CAPTCHA themselves, and the
//! temporary WebView2 cookies are cleared immediately after saving to DPAPI.

use super::Accounts;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};

#[cfg(windows)]
mod platform {
    use super::*;
    use std::{
        sync::{mpsc, Arc},
        thread,
        time::Duration,
    };
    use tauri::{WebviewUrl, WebviewWindowBuilder, WindowEvent};
    use webview2_com::{
        take_pwstr,
        Microsoft::Web::WebView2::Win32::{ICoreWebView2_2},
        GetCookiesCompletedHandler,
    };
    use windows::core::{Interface, HSTRING, PWSTR};

    const LOGIN_LABEL: &str = "account-login";
    const LOGIN_URL: &str = "https://www.roblox.com/login";

    fn read_roblox_cookie(window: &tauri::WebviewWindow) -> Option<String> {
        let (tx, rx) = mpsc::channel::<Option<String>>();
        let dispatched = window.with_webview(move |webview| {
            let core = unsafe { webview.controller().CoreWebView2() };
            let Ok(core) = core else {
                let _ = tx.send(None);
                return;
            };
            let Ok(core2) = core.cast::<ICoreWebView2_2>() else {
                let _ = tx.send(None);
                return;
            };
            let Ok(manager) = (unsafe { core2.CookieManager() }) else {
                let _ = tx.send(None);
                return;
            };
            let target = HSTRING::from("https://www.roblox.com");
            let tx_cb = tx.clone();
            let handler = GetCookiesCompletedHandler::create(Box::new(move |status, list| {
                let mut found = None;
                if status.is_ok() {
                    if let Some(list) = list {
                        let mut count = 0u32;
                        if unsafe { list.Count(&mut count) }.is_ok() {
                            for i in 0..count {
                                let Ok(cookie) = (unsafe { list.GetValueAtIndex(i) }) else {
                                    continue;
                                };
                                let mut name_ptr = PWSTR::null();
                                let mut val_ptr = PWSTR::null();
                                if unsafe { cookie.Name(&mut name_ptr) }.is_ok()
                                    && unsafe { cookie.Value(&mut val_ptr) }.is_ok()
                                {
                                    let name = take_pwstr(name_ptr);
                                    let value = take_pwstr(val_ptr);
                                    if name == ".ROBLOSECURITY" && !value.trim().is_empty() {
                                        found = Some(value);
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = tx_cb.send(found);
                Ok(())
            }));
            if unsafe { manager.GetCookies(&target, &handler) }.is_err() {
                let _ = tx.send(None);
            }
        });
        if dispatched.is_err() {
            return None;
        }
        rx.recv_timeout(Duration::from_secs(3)).ok().flatten()
    }

    fn clear_cookies(window: &tauri::WebviewWindow) {
        let _ = window.with_webview(|webview| {
            if let Ok(core) = unsafe { webview.controller().CoreWebView2() } {
                if let Ok(core2) = core.cast::<ICoreWebView2_2>() {
                    if let Ok(manager) = unsafe { core2.CookieManager() } {
                        let _ = unsafe { manager.DeleteAllCookies() };
                    }
                }
            }
        });
    }

    pub(super) fn open_login_window(app: AppHandle) -> Result<(), String> {
        if let Some(existing) = app.get_webview_window(LOGIN_LABEL) {
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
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
            while !stop.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1200));
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let Some(win) = poll_app.get_webview_window(LOGIN_LABEL) else {
                    break;
                };
                let Some(raw_cookie) = read_roblox_cookie(&win) else {
                    continue;
                };
                match super::super::save_cookie_and_notify(&poll_app, raw_cookie, None, None, false)
                {
                    Ok(_) => {
                        stop.store(true, Ordering::Release);
                        clear_cookies(&win);
                        thread::sleep(Duration::from_millis(150));
                        let _ = win.close();
                        break;
                    }
                    Err(_) => {
                        // Cookie may still be a pre-login or expired token; keep polling until user finishes.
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
