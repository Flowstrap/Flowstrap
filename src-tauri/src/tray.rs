//! Closing the launcher must never leave a hidden process with no way back.
use crate::{lock, read_config, toast, write_config, RuntimeState};
use std::sync::atomic::Ordering;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WebviewWindow, WebviewWindowBuilder,
};

const ID: &str = "main";

#[cfg(windows)]
fn set_webview_suspended(window: &tauri::WebviewWindow, suspend: bool) {
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::ICoreWebView2_3, TrySuspendCompletedHandler,
    };
    use windows::core::Interface;

    let _ = window.with_webview(move |webview| {
        let controller = webview.controller();
        if suspend {
            let _ = unsafe { controller.SetIsVisible(false) };
            if let Ok(core) = unsafe { controller.CoreWebView2() } {
                if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                    let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
                    let _ = unsafe { core3.TrySuspend(&handler) };
                }
            }
        } else {
            if let Ok(core) = unsafe { controller.CoreWebView2() } {
                if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                    let _ = unsafe { core3.Resume() };
                }
            }
            let _ = unsafe { controller.SetIsVisible(true) };
        }
    });
}

#[cfg(not(windows))]
fn set_webview_suspended(_window: &tauri::WebviewWindow, _suspend: bool) {}

pub(crate) fn show(app: &AppHandle) {
    let state = app.state::<RuntimeState>();
    if let Some(main) = app.get_webview_window("main") {
        state.main_visible.store(true, Ordering::Release);
        state.installations_dirty.store(true, Ordering::Release);
        set_webview_suspended(&main, false);
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
        return;
    }

    if state
        .main_recreating
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }

    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == "main")
        .cloned()
    else {
        state.main_recreating.store(false, Ordering::Release);
        toast(app, "无法重新打开 Flowstrap：找不到主窗口配置");
        return;
    };

    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = WebviewWindowBuilder::from_config(&app, &config)
            .and_then(|builder| builder.build());
        match result {
            Ok(main) => {
                attach_main_window_events(&app, &main);
                let state = app.state::<RuntimeState>();
                state.main_visible.store(true, Ordering::Release);
                state.installations_dirty.store(true, Ordering::Release);
                let _ = main.set_focus();
            }
            Err(error) => toast(&app, &format!("无法重新打开 Flowstrap：{error}")),
        }
        app.state::<RuntimeState>()
            .main_recreating
            .store(false, Ordering::Release);
    });
}

fn ensure(app: &AppHandle) -> tauri::Result<()> {
    // Tauri retains a registered icon in its resource table. On Windows the
    // initial Shell_NotifyIcon(NIM_ADD) can fail even when build() succeeded
    // (e.g. Explorer restarting). A tooltip update checks the actual Shell entry.
    if let Some(tray) = app.tray_by_id(ID) {
        if tray.set_tooltip(Some("Flowstrap")).is_ok() {
            return tray.set_visible(true);
        }
        app.remove_tray_by_id(ID);
    }
    let open = MenuItem::with_id(app, "tray_show", "显示 Flowstrap", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "tray_quit", "退出 Flowstrap", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let tray = TrayIconBuilder::with_id(ID)
        .icon(tauri::include_image!("icons/icon.png"))
        .tooltip("Flowstrap")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show(tray.app_handle());
            }
        })
        .build(app)?;
    tray.set_tooltip(Some("Flowstrap"))
}

pub(crate) fn setup(app: &AppHandle) {
    app.on_menu_event(|app, event| match event.id.as_ref() {
        "tray_show" => show(app),
        "tray_quit" => {
            let state = app.state::<RuntimeState>();
            if !lock(&state.launch).moving() {
                crate::display_resolution::restore_display_if_needed();
                state.exiting.store(true, Ordering::Release);
                app.exit(0);
            }
        }
        _ => {}
    });
    if let Err(error) = ensure(app) {
        eprintln!("Flowstrap: 初始化系统托盘失败：{error}");
    }
    let Some(main) = app.get_webview_window("main") else {
        return;
    };
    attach_main_window_events(app, &main);
}

fn attach_main_window_events(app: &AppHandle, main: &WebviewWindow) {
    let app = app.clone();
    main.on_window_event(move |event| {
        let tauri::WindowEvent::CloseRequested { api, .. } = event else {
            return;
        };
        let state = app.state::<RuntimeState>();
        if lock(&state.launch).moving() {
            api.prevent_close();
            return;
        }
        if state.keep_in_background.load(Ordering::Acquire)
            && !state.exiting.load(Ordering::Acquire)
        {
            api.prevent_close();
            if let Some(main) = app.get_webview_window("main") {
                if let Err(error) = ensure(&app).and_then(|_| main.hide()) {
                    toast(
                        &app,
                        &format!("无法最小化到托盘，请重试或关闭后台驻留：{error}"),
                    );
                } else {
                    state.main_visible.store(false, Ordering::Release);
                    if *lock(&state.launch) == crate::Phase::Idle {
                        set_webview_suspended(&main, true);
                    }
                }
            }
        }
    });
}

/// Release the main WebView after a successful game launch when the launcher
/// is already in the tray. The tray process stays alive and recreates the
/// window when the user opens it again.
pub(crate) fn destroy_main_if_in_tray(app: &AppHandle) {
    let state = app.state::<RuntimeState>();
    if !state.keep_in_background.load(Ordering::Acquire)
        || state.exiting.load(Ordering::Acquire)
    {
        return;
    }
    if state.main_visible.load(Ordering::Acquire) {
        return;
    }
    if app.get_webview_window("main").is_none() {
        state.main_visible.store(false, Ordering::Release);
        return;
    }

    // Launch completion runs on the worker thread. WebView2 window destruction
    // must be dispatched to Tauri's UI thread on Windows.
    let app = app.clone();
    let callback_app = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        let state = callback_app.state::<RuntimeState>();
        // The user may have reopened the tray window while the UI callback was
        // waiting in the event queue. Keep the newly visible window alive.
        if !state.keep_in_background.load(Ordering::Acquire)
            || state.exiting.load(Ordering::Acquire)
            || state.main_visible.load(Ordering::Acquire)
        {
            return;
        }
        let Some(main) = callback_app.get_webview_window("main") else {
            return;
        };
        if let Err(error) = main.destroy() {
            eprintln!("Flowstrap: failed to destroy tray main window: {error}");
        }
    }) {
        eprintln!("Flowstrap: failed to dispatch tray main window destruction: {error}");
    }
}

// Write only this setting. Closing immediately after a toggle must work without
// committing any unrelated, unsaved edits on the other settings pages.
#[tauri::command]
pub(crate) fn set_keep_in_background(app: AppHandle, enabled: bool) -> Result<(), String> {
    if enabled {
        ensure(&app).map_err(|e| format!("无法启用系统托盘：{e}"))?;
    }
    let state = app.state::<RuntimeState>();
    let _guard = lock(&state.config);
    let mut config = read_config(&app)?;
    config["keepInBackground"] = enabled.into();
    config["updatedAt"] = chrono::Utc::now().to_rfc3339().into();
    write_config(&app, &config)?;
    state.keep_in_background.store(enabled, Ordering::Release);
    Ok(())
}
