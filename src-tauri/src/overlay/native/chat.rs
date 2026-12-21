//! Private companion to one verified Player and one live broadcast. The webview
//! can leave reply mode, but only the foreground pump's hotkey can enter it.
use super::*;
use std::time::{Duration, Instant};
use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion, Win32::System::SystemInformation::OSVERSIONINFOW,
};

pub(super) const BUILT: u32 = UPDATE + 16;
pub(super) const READY: u32 = UPDATE + 17;
pub(super) const LEAVE: u32 = UPDATE + 18;
pub(super) const DESTROYED: u32 = UPDATE + 19;
pub(super) const FAILED: u32 = UPDATE + 20;
const LABEL: &str = "chat";
const PRIVATE: &str = "无法启用系统捕获保护，弹幕已隐藏";
const UNAVAILABLE: &str = "弹幕窗口加载失败，请重新开启直播间弹幕";
const INACTIVE: &str = "请在游戏内按快捷键回复弹幕";
static NEXT_EPOCH: AtomicU32 = AtomicU32::new(1);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    player: Player,
    session: u64,
}

#[derive(Clone, Copy)]
pub(in crate::overlay) struct Access {
    owner: Owner,
    hwnd: usize,
    epoch: u32,
    replying: bool,
    key_available: bool,
    panel: Panel,
}

fn protected(hwnd: HWND) -> bool {
    let mut affinity = 0;
    unsafe {
        GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity == WDA_EXCLUDEFROMCAPTURE
    }
}

fn supported() -> bool {
    // Older versions silently treat EXCLUDEFROMCAPTURE as WDA_MONITOR.
    let mut os = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    unsafe { RtlGetVersion(&mut os) == 0 && os.dwBuildNumber >= 19041 }
}

pub(in crate::overlay) fn is_reply(app: &AppHandle, player: Player, fg: HWND) -> bool {
    let state = app.state::<Overlay>();
    let access = *lock(&state.chat_view);
    access.is_some_and(|a| {
        a.replying
            && a.hwnd == fg as usize
            && a.owner.player == player
            && state.chat.session() == Some(a.owner.session)
            && protected(fg)
    })
}

fn access(window: &WebviewWindow) -> Option<Access> {
    let state = window.state::<Overlay>();
    let access = (*lock(&state.chat_view))?;
    let hwnd = window.hwnd().ok()?.0;
    let player = access.owner.player;
    if hwnd as usize != access.hwnd
        || !state.ready.load(Ordering::Acquire)
        || *lock(&state.target) != Some(player)
        || !player.valid()
        || player.client_rect().is_none()
        || state.chat.session() != Some(access.owner.session)
        || unsafe { IsWindowVisible(hwnd) == 0 }
        || !protected(hwnd)
    {
        return None;
    }
    let expected = if access.replying {
        hwnd
    } else {
        player.window()
    };
    (unsafe { GetForegroundWindow() } == expected).then_some(access)
}

pub(in crate::overlay) fn snapshot(window: &WebviewWindow) -> Option<Value> {
    let view = access(window)?;
    let state = window.state::<Overlay>();
    let settings = lock(&state.settings);
    let p = &settings.prefs;
    if !p.enabled || !p.chat_enabled {
        return None;
    }
    let limit = if view.replying {
        40
    } else {
        usize::from(p.chat_lines)
    };
    let lines = state.chat.snapshot(view.owner.session, limit)?;
    Some(json!({
        "epoch": view.epoch, "replying": view.replying, "lines": lines,
        "draftId": view.owner.session.to_string(),
        "compactHeight": 100. * f64::from(view.panel.read_height) / f64::from(view.panel.height),
        "sendIntervalMs": rb_linker::chat::REPLY_INTERVAL.as_millis(),
        "theme": &settings.theme, "avatars": p.chat_avatars, "opacity": p.chat_opacity,
        "shortcut": view.key_available.then_some(&p.chat_shortcut),
    }))
}

pub(in crate::overlay) fn avatar_session(window: &WebviewWindow, epoch: u32) -> Option<u64> {
    let view = access(window)?;
    let state = window.state::<Overlay>();
    let enabled = lock(&state.settings).prefs.chat_avatars;
    (view.epoch == epoch && enabled).then_some(view.owner.session)
}

pub(in crate::overlay) fn reply_session(window: &WebviewWindow, epoch: u32) -> Result<u64, String> {
    access(window)
        .filter(|a| a.replying && a.epoch == epoch)
        .map(|a| a.owner.session)
        .ok_or_else(|| INACTIVE.into())
}

pub(in crate::overlay) fn signal(
    window: &WebviewWindow,
    signal: &str,
    epoch: Option<u32>,
) -> Result<(), String> {
    let id = window.hwnd().map_err(|e| e.to_string())?.0 as usize;
    let msg = match signal {
        "ready" => READY,
        "leave" => {
            reply_session(window, epoch.ok_or(INACTIVE)?)?;
            LEAVE
        }
        _ => return Err(INACTIVE.into()),
    };
    post(window.app_handle(), msg, id)
        .then_some(())
        .ok_or_else(|| INACTIVE.into())
}

fn build(app: AppHandle) {
    std::thread::spawn(move || {
        let result = tauri::WebviewWindowBuilder::new(
            &app,
            LABEL,
            tauri::WebviewUrl::App("chat.html".into()),
        )
        .title("")
        .inner_size(384., 442.)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .visible(false)
        .focused(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .disable_drag_drop_handler()
        .devtools(false)
        .build();
        let Ok(window) = result else {
            post(&app, BUILT, 0);
            return;
        };
        let Ok(handle) = window.hwnd() else {
            let _ = window.destroy();
            post(&app, BUILT, 0);
            return;
        };
        let id = handle.0 as usize;
        let owner = app.clone();
        window.on_window_event(move |event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                post(&owner, LEAVE, id);
            }
            // Clicking Player already moved focus; reconcile instead of requesting
            // activation (which could steal it back from an unrelated application).
            tauri::WindowEvent::Focused(false) => notify(&owner, UPDATE),
            tauri::WindowEvent::Destroyed => {
                post(&owner, DESTROYED, id);
            }
            _ => {}
        });
        if !app.state::<Overlay>().ready.load(Ordering::Acquire) || !post(&app, BUILT, id) {
            let _ = window.destroy();
        }
    });
}

fn bounds(client: RECT, dpi: u32, prefs: &Preferences, replying: bool) -> RECT {
    let px = |n: i32| (n * dpi.max(96) as i32 + 48) / 96;
    let line = if prefs.chat_avatars { 42 } else { 34 };
    let height = if replying {
        442
    } else {
        66 + i32::from(prefs.chat_lines) * line
    };
    let width = px(384).min(client.right - client.left);
    let height = px(height).min(client.bottom - client.top);
    let dx = client.right - client.left - width;
    let dy = client.bottom - client.top - height;
    let mx = px(20).min(dx / 2);
    let my = px(24).min(dy / 2);
    let (x, y) = layout::Position {
        x: prefs.chat_x,
        y: prefs.chat_y,
    }
    .offset(dx - 2 * mx, dy - 2 * my);
    let left = client.left + mx + x;
    let top = client.top + my + y;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

// Transparent pixels in a protected WebView can show up white on Windows.
// As with the drawer, move the full-size child with the native clip. Never
// resize the WebView or ask JS to reposition it on an animation frame.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Panel {
    width: i32,
    height: i32,
    read_top: i32,
    read_height: i32,
    diameter: i32,
}

impl Panel {
    fn new(host: RECT, read: RECT, dpi: u32) -> Self {
        Self {
            width: host.right - host.left,
            height: host.bottom - host.top,
            read_top: read.top - host.top,
            read_height: read.bottom - read.top,
            diameter: (56 * dpi.max(96) as i32 + 48) / 96,
        }
    }

    fn edges(self, progress: f64) -> (i32, i32) {
        let inset = |n: i32| (f64::from(n) * (1. - progress)).round() as i32;
        (
            inset(self.read_top),
            self.height - inset(self.height - self.read_top - self.read_height),
        )
    }

    unsafe fn region(self, top: i32, bottom: i32) -> HRGN {
        let d = self.diameter.min(self.width).min(bottom - top);
        CreateRoundRectRgn(0, top, self.width + 1, bottom + 1, d, d)
    }

    unsafe fn apply(self, w: &WebviewWindow, hwnd: HWND, edges: (i32, i32), show: bool) -> bool {
        // Cover a newly exposed strip *before* opening the mask. When closing,
        // clip first and only then move the WebView away from the old edge.
        let align = || {
            w.as_ref()
                .set_position(tauri::PhysicalPosition::new(0, edges.0))
                .is_ok()
        };
        let mut old = RECT::default();
        let reveal = !show && GetWindowRgnBox(hwnd, &mut old) > NULLREGION && edges.0 < old.top;
        if reveal && !align() {
            return false;
        }
        let clip = self.region(edges.0, edges.1);
        if clip.is_null() {
            return false;
        }
        if SetWindowRgn(hwnd, clip, 0) == 0 {
            DeleteObject(clip);
            return false;
        }
        // USER32 owns the region now. Show only after installing the mask,
        // but before moving the child: WRY resets its origin on the first WM_SIZE.
        if show {
            if !protected(hwnd) {
                return false;
            }
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        reveal || align()
    }
}

impl Access {
    fn current(self, window: &WebviewWindow) -> bool {
        lock(&window.state::<Overlay>().chat_view)
            .is_some_and(|a| a.epoch == self.epoch && a.hwnd == self.hwnd && a.panel == self.panel)
    }
}

fn animate(window: WebviewWindow, view: Access, from: f64, expressive: bool) {
    // The compact panel stays visible. Ease into both endpoints instead of
    // accelerating off-screen as the drawer does on exit.
    let start = if view.replying { from } else { 1. - from };
    let motion = slide::Slide::new(start, true, expressive && view.replying);
    std::thread::spawn(move || {
        let mut last = view.panel.edges(from);
        let pending = std::sync::Arc::new(AtomicBool::new(false));
        while view.current(&window) {
            let tick = Instant::now();
            if unsafe { DwmFlush() } < 0 || tick.elapsed() < Duration::from_millis(1) {
                std::thread::sleep(Duration::from_millis(8));
            }
            let (progress, done) = motion.sample();
            let edges = view.panel.edges(if view.replying {
                progress
            } else {
                1. - progress
            });
            // Never replay an animation backlog after a busy GUI thread.
            if done || (edges != last && !pending.swap(true, Ordering::AcqRel)) {
                let queued = pending.clone();
                let w = window.clone();
                // Reversals, resizes and lost broadcasts invalidate queued frames.
                if window
                    .run_on_main_thread(move || unsafe {
                        queued.store(false, Ordering::Release);
                        let hwnd = view.hwnd as HWND;
                        if view.current(&w)
                            && w.hwnd().is_ok_and(|h| h.0 == hwnd)
                            && (!protected(hwnd) || !view.panel.apply(&w, hwnd, edges, false))
                        {
                            hide(w.app_handle(), hwnd);
                            post(w.app_handle(), FAILED, view.hwnd);
                        }
                    })
                    .is_err()
                {
                    return;
                }
                last = edges;
            }
            if done {
                break;
            }
        }
    });
}

unsafe fn input_mode(hwnd: HWND, replying: bool) -> bool {
    let pass = WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
    let base = WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    let wanted = if replying { base } else { base | pass };
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if style & (base | pass) != wanted {
        SetWindowLongW(hwnd, GWL_EXSTYLE, ((style & !pass) | wanted) as i32);
    }
    GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & (base | pass) == wanted
}

unsafe fn hide(app: &AppHandle, hwnd: HWND) {
    let state = app.state::<Overlay>();
    let old = lock(&state.chat_view).take();
    if let Some(a) = old {
        let player = a.owner.player;
        if a.replying
            && GetForegroundWindow() == hwnd
            && player.valid()
            && player.client_rect().is_some()
        {
            SetForegroundWindow(player.window());
        }
        let _ = app.emit_to(LABEL, "flowstrap:chat-update", ());
    }
    ShowWindow(hwnd, SW_HIDE);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Sync,
    Toggle,
    Leave,
    Hide,
    Dispose,
}

impl Action {
    // Only the hotkey may enter. A click on the game already moved focus, so
    // a queued toggle or reconciliation must never pull it back into the editor.
    fn replying(self, was_reply: bool, in_editor: bool, can_enter: bool) -> bool {
        match self {
            Self::Toggle => !was_reply && !in_editor && can_enter,
            Self::Sync => was_reply && in_editor,
            _ => false,
        }
    }
}

// All HWND changes are serialized on the GUI thread. Re-check the actual
// foreground and the broadcast here; either can change while work is queued.
fn present(app: &AppHandle, id: usize, owner: Owner, action: Action, key_available: bool) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || unsafe {
        let Some(window) = handle.get_webview_window(LABEL) else {
            return;
        };
        let hwnd = id as HWND;
        if !window.hwnd().is_ok_and(|h| h.0 == hwnd) {
            return;
        }
        let state = handle.state::<Overlay>();
        if matches!(action, Action::Dispose | Action::Hide) {
            hide(&handle, hwnd);
            if action == Action::Dispose {
                let _ = window.destroy();
            }
            return;
        }
        let prefs = lock(&state.settings).prefs.clone();
        let previous = *lock(&state.chat_view);
        let player = owner.player;
        let fg = GetForegroundWindow();
        let was_reply = previous.is_some_and(|a| a.replying && a.owner == owner && a.hwnd == id);
        let Some(client) = player.client_rect().filter(|_| {
            state.ready.load(Ordering::Acquire)
                && prefs.enabled
                && prefs.chat_enabled
                && state.chat.session() == Some(owner.session)
                && player.valid()
                && *lock(&state.target) == Some(player)
                && (fg == player.window() || (fg == hwnd && was_reply))
        }) else {
            return hide(&handle, hwnd);
        };
        let replying = action.replying(
            was_reply,
            fg == hwnd,
            key_available
                && fg == player.window()
                && previous.is_some_and(|a| a.owner == owner && a.hwnd == id),
        );
        let entering = replying && !was_reply;
        let first = IsWindowVisible(hwnd) == 0;
        let changed = first || replying != was_reply || previous.is_none();
        let fail = || {
            hide(&handle, hwnd);
            post(&handle, FAILED, id);
        };
        if first && (!popup(hwnd) || !supported()) {
            return fail();
        }
        if !input_mode(hwnd, replying) {
            return fail();
        }
        if first
            && (SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0
                || SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) == 0)
        {
            return fail();
        }
        if !protected(hwnd) {
            return fail();
        }
        if !replying && was_reply && GetForegroundWindow() == hwnd {
            SetForegroundWindow(player.window());
        }
        if GetForegroundWindow() != player.window()
            && !(replying && was_reply && GetForegroundWindow() == hwnd)
        {
            return hide(&handle, hwnd);
        }
        let dpi = GetDpiForWindow(player.window());
        let r = bounds(client, dpi, &prefs, true);
        let panel = Panel::new(r, bounds(client, dpi, &prefs, false), dpi);
        let mut old = RECT::default();
        let place = first
            || GetWindowRect(hwnd, &mut old) == 0
            || (old.left, old.top, old.right, old.bottom) != (r.left, r.top, r.right, r.bottom);
        if place
            && SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                r.left,
                r.top,
                panel.width,
                panel.height,
                SWP_NOACTIVATE,
            ) == 0
        {
            return fail();
        }
        let resized = previous.is_none_or(|a| a.panel != panel);
        let mut region = RECT::default();
        let from = (changed
            && !place
            && !resized
            && panel.height > panel.read_height
            && slide::enabled()
            && GetWindowRgnBox(hwnd, &mut region) > NULLREGION)
            .then(|| {
                (f64::from(region.bottom - region.top - panel.read_height)
                    / f64::from(panel.height - panel.read_height))
                .clamp(0., 1.)
            });
        if (changed || place || resized)
            && from.is_none()
            && !panel.apply(
                &window,
                hwnd,
                panel.edges(if replying { 1. } else { 0. }),
                first,
            )
        {
            return fail();
        }
        if !protected(hwnd) {
            return fail();
        }
        let refresh =
            changed || resized || previous.is_some_and(|a| a.key_available != key_available);
        if refresh {
            // Publish the protected owner before activation can fire the foreground
            // event. IPC still requires actual foreground ownership in access().
            let epoch = match previous {
                Some(a) if !changed => a.epoch,
                _ => NEXT_EPOCH.fetch_add(1, Ordering::Relaxed),
            };
            let view = Access {
                owner,
                hwnd: id,
                epoch,
                replying,
                key_available,
                panel,
            };
            *lock(&state.chat_view) = Some(view);
            if entering {
                if GetForegroundWindow() != player.window()
                    || (SetForegroundWindow(hwnd) == 0 && GetForegroundWindow() != hwnd)
                {
                    hide(&handle, hwnd);
                    notify(&handle, UPDATE);
                    return;
                }
                let _ = window.as_ref().set_focus();
            }
            if changed && !replying {
                // The pump may only reserve the shortcut once protection is active.
                notify(&handle, UPDATE);
            }
            let _ = handle.emit_to(LABEL, "flowstrap:chat-update", ());
            if let Some(from) = from {
                let expressive = lock(&state.settings).theme["expressiveMotion"] != false;
                animate(window, view, from, expressive);
            }
        }
    });
}

#[derive(Default)]
pub(super) struct Presenter {
    owner: Option<Owner>,
    hwnd: usize,
    ready: usize,
    started: Option<Instant>,
    shown: bool,
    closing: bool,
    blocked: Option<u64>,
}

impl Presenter {
    pub fn owns(&self, hwnd: HWND) -> bool {
        self.hwnd != 0 && self.hwnd == hwnd as usize
    }
    pub fn can_bind(&self, app: &AppHandle, player: Option<Player>) -> bool {
        let state = app.state::<Overlay>();
        let view = *lock(&state.chat_view);
        !self.closing
            && self.shown
            && view.is_some_and(|a| {
                a.hwnd == self.hwnd
                    && protected(self.hwnd as HWND)
                    && Some(a.owner.player) == player
                    && state.chat.session() == Some(a.owner.session)
            })
    }
    fn block(&mut self, app: &AppHandle, reason: &'static str) {
        self.blocked = self.owner.map(|o| o.session);
        *lock(&app.state::<Overlay>().chat_issue) = Some(reason);
        let _ = app.emit_to("main", "rb-linker-status", ());
        crate::toast(app, reason);
        self.dispose(app);
    }
    pub fn dispose(&mut self, app: &AppHandle) {
        if self.closing {
            return;
        }
        self.shown = false;
        if let Some(owner) = self.owner.filter(|_| self.hwnd != 0) {
            self.closing = true;
            present(app, self.hwnd, owner, Action::Dispose, false);
        } else if self.started.is_none() {
            self.owner = None;
        }
    }
    pub fn handle(&mut self, app: &AppHandle, msg: &MSG) {
        let id = msg.wParam;
        match msg.message {
            BUILT if self.started.is_some() => {
                self.hwnd = id;
                if id == 0 {
                    self.started = None;
                    self.block(app, UNAVAILABLE);
                }
            }
            READY if self.started.is_some() => self.ready = id,
            FAILED if id == self.hwnd && !self.closing => self.block(app, PRIVATE),
            DESTROYED if id == self.hwnd => {
                *lock(&app.state::<Overlay>().chat_view) = None;
                *self = Self {
                    blocked: self.blocked,
                    ..Self::default()
                };
            }
            _ => {}
        }
    }
    pub fn sync(
        &mut self,
        app: &AppHandle,
        target: Option<Player>,
        visible: bool,
        key: bool,
        msg: &MSG,
    ) {
        let state = app.state::<Overlay>();
        let session = state.chat.session();
        if self.blocked.is_some() && self.blocked != session {
            self.blocked = None;
            *lock(&state.chat_issue) = None;
            let _ = app.emit_to("main", "rb-linker-status", ());
        }
        let wanted = target
            .zip(session)
            .map(|(player, session)| Owner { player, session });
        if self.closing {
            return;
        }
        if self.owner.is_some() && (self.owner != wanted || self.blocked.is_some()) {
            return self.dispose(app);
        }
        let Some(owner) = wanted else { return };
        if self.blocked.is_some() {
            return;
        }
        if self.owner.is_none() {
            if visible {
                self.owner = Some(owner);
                self.started = Some(Instant::now());
                build(app.clone());
            }
            return;
        }
        if self.hwnd == 0 || self.ready != self.hwnd {
            if self.hwnd != 0
                && self
                    .started
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(10))
            {
                self.block(app, UNAVAILABLE);
            }
            return;
        }
        self.started = None;
        if !visible && !self.shown {
            return;
        }
        self.shown = visible;
        let action = if !visible {
            Action::Hide
        } else if msg.message == WM_HOTKEY && msg.wParam == REPLY as usize && key {
            Action::Toggle
        } else if msg.message == LEAVE && msg.wParam == self.hwnd {
            Action::Leave
        } else {
            Action::Sync
        };
        present(app, self.hwnd, owner, action, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_registered_toggle_opens_and_player_focus_always_collapses() {
        assert!(Action::Toggle.replying(false, false, true));
        assert!(!Action::Toggle.replying(false, false, false));
        assert!(Action::Sync.replying(true, true, false));
        assert!(!Action::Toggle.replying(true, true, false));
        assert!(!Action::Sync.replying(true, false, true));
        assert!(!Action::Toggle.replying(true, false, true));
        assert!(!Action::Leave.replying(true, true, true));
    }
    #[test]
    fn native_mask_excludes_the_unused_reply_surface_at_every_anchor() {
        let client = RECT {
            left: -2560,
            top: -100,
            right: 0,
            bottom: 1340,
        };
        for dpi in [96, 120, 144, 192] {
            for (chat_lines, chat_avatars) in [(3, false), (5, true), (7, true)] {
                for chat_y in [0, 33, 50, 100] {
                    let prefs = Preferences {
                        chat_lines,
                        chat_avatars,
                        chat_y,
                        ..Preferences::default()
                    };
                    let host = bounds(client, dpi, &prefs, true);
                    let read = bounds(client, dpi, &prefs, false);
                    let panel = Panel::new(host, read, dpi);
                    assert_eq!(
                        panel.edges(0.),
                        (read.top - host.top, read.bottom - host.top)
                    );
                    assert_eq!(panel.edges(1.), (0, host.bottom - host.top));
                    for progress in [0., 0.25, 0.5, 0.75, 1.] {
                        let (top, bottom) = panel.edges(progress);
                        assert!(0 <= top && top < bottom && bottom <= panel.height);
                        unsafe {
                            let region = panel.region(top, bottom);
                            assert!(!region.is_null());
                            let mut actual = RECT::default();
                            assert_ne!(GetRgnBox(region, &mut actual), RGN_ERROR);
                            assert_eq!(
                                (actual.left, actual.top, actual.right, actual.bottom),
                                (0, top, panel.width, bottom)
                            );
                            assert_eq!(PtInRegion(region, panel.width / 2, top - 1), 0);
                            assert_eq!(PtInRegion(region, panel.width / 2, bottom), 0);
                            assert_eq!(PtInRegion(region, 0, top), 0);
                            assert_ne!(PtInRegion(region, panel.width / 2, top), 0);
                            DeleteObject(region);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn anchor_tracks_available_space_and_grows_upward_at_bottom_right() {
        let client = RECT {
            left: -1920,
            top: -100,
            right: 0,
            bottom: 980,
        };
        let prefs = Preferences::default();
        for dpi in [96, 120, 144, 192] {
            let read = bounds(client, dpi, &prefs, false);
            let reply = bounds(client, dpi, &prefs, true);
            assert_eq!((read.left, read.bottom), (reply.left, reply.bottom));
            assert!(read.top > reply.top && reply.top >= client.top);
            assert!(read.right < 0 && read.left >= client.left);
        }
        let tiny = RECT {
            left: -190,
            top: 0,
            right: 0,
            bottom: 174,
        };
        let r = bounds(tiny, 144, &prefs, true);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-190, 0, 0, 174));
    }
}
