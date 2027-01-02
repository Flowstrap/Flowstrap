//! One blocking Win32 message pump owns both hotkey registration and the
//! out-of-context WinEvent subscriptions. No low-level input or render hooks.
pub(super) mod chat;
mod drawer;
pub(super) mod island;
pub(super) mod slide;
#[cfg(all(test, feature = "custom-protocol"))]
mod smoke;
use super::*;
pub(super) use drawer::{from_menu, DISMISSED, READY};
use drawer::{Drawer, BUILT, DESTROYED, PRESENTED};
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, WAIT_OBJECT_0},
    Graphics::{Dwm::*, Gdi::*},
    System::Threading::*,
    UI::{
        Accessibility::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*,
        WindowsAndMessaging::*,
    },
};

pub(super) const UPDATE: u32 = WM_APP + 20;
pub(super) const CLOSE: u32 = UPDATE + 1;
pub(super) const QUIT: u32 = UPDATE + 2;
pub(super) const LAYOUT: u32 = UPDATE + 14;
pub(super) const TICK: u32 = UPDATE + 15;
pub(super) const HUD_TICK: u32 = UPDATE + 21;
const FOREGROUND: u32 = UPDATE + 3;
const GAME_WINDOW: u32 = UPDATE + 4;
const MENU: i32 = 1;
const SAVE: i32 = 2;
const REPLY: i32 = 3;
const WATCH_TICK_MS: u32 = 1_000;

#[derive(Default)]
struct VulkanRestoreTracker {
    target_hwnd: usize,
    was_iconic: bool,
    last_nudge: Option<Instant>,
}

impl VulkanRestoreTracker {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, hwnd: usize, is_iconic: bool, now: Instant) -> bool {
        if hwnd != self.target_hwnd {
            self.target_hwnd = hwnd;
            self.was_iconic = is_iconic;
            self.last_nudge = None;
            return false;
        }
        if is_iconic {
            self.was_iconic = true;
            return false;
        }
        if self.was_iconic {
            self.was_iconic = false;
            if self
                .last_nudge
                .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(800))
            {
                self.last_nudge = Some(now);
                return true;
            }
        }
        false
    }
}

fn size_lparam(w: i32, h: i32) -> isize {
    let lo = (w.max(0) as u32) & 0xFFFF;
    let hi = (h.max(0) as u32) & 0xFFFF;
    ((hi << 16) | lo) as isize
}

// Roblox's Windows Vulkan swapchain can stop presenting after minimize/restore
// until a WM_SIZE event fires. Nudge normal windowed clients by 1px async; for
// maximized/borderless-fullscreen clients, post a non-flicker WM_SIZE pair.
fn nudge_vulkan_window(player: Player) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        unsafe {
            let hwnd = player.window();
            if !player.valid() || IsIconic(hwnd) != 0 {
                return;
            }
            let zoomed = IsZoomed(hwnd) != 0;
            if zoomed || player.fullscreen() {
                let mut client = RECT::default();
                if GetClientRect(hwnd, &mut client) == 0 {
                    return;
                }
                let cw = client.right - client.left;
                let ch = client.bottom - client.top;
                if cw < 640 || ch < 480 {
                    return;
                }
                let size_type = if zoomed { SIZE_MAXIMIZED } else { SIZE_RESTORED } as usize;
                if PostMessageW(hwnd, WM_SIZE, size_type, size_lparam(cw - 1, ch)) == 0 {
                    return;
                }
                std::thread::sleep(Duration::from_millis(60));
                if player.valid() && IsIconic(hwnd) == 0 {
                    let _ = PostMessageW(hwnd, WM_SIZE, size_type, size_lparam(cw, ch));
                }
                return;
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return;
            }
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if w < 640 || h < 480 {
                return;
            }
            let flags = SWP_ASYNCWINDOWPOS
                | SWP_NOMOVE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_NOOWNERZORDER;
            if SetWindowPos(hwnd, null_mut(), 0, 0, w - 1, h, flags) == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(80));
            if !player.valid() || IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 {
                return;
            }
            let mut current = RECT::default();
            if GetWindowRect(hwnd, &mut current) != 0
                && current.right - current.left == w - 1
                && current.bottom - current.top == h
            {
                let _ = SetWindowPos(hwnd, null_mut(), 0, 0, w, h, flags);
            }
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Player {
    pub hwnd: usize,
    pub pid: u32,
}

impl Player {
    pub fn window(self) -> HWND {
        self.hwnd as HWND
    }
    fn identify(hwnd: HWND) -> Option<Self> {
        let mut pid = 0;
        // Only query the executable name. No VM access, remote threads or DLLs.
        unsafe {
            if hwnd.is_null()
                || IsWindowVisible(hwnd) == 0
                || GetWindowThreadProcessId(hwnd, &mut pid) == 0
            {
                return None;
            }
            #[cfg(all(test, feature = "custom-protocol"))]
            if pid == std::process::id() && smoke::is_fixture(hwnd) {
                return Some(Self {
                    hwnd: hwnd as usize,
                    pid,
                });
            }
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(handle);
            let mut name = [0u16; 1024];
            let mut n = name.len() as u32;
            if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, name.as_mut_ptr(), &mut n) == 0
            {
                return None;
            }
            let image = String::from_utf16_lossy(&name[..n as usize]);
            image
                .rsplit('\\')
                .next()?
                .eq_ignore_ascii_case(Target::Player.exe())
                .then_some(Self {
                    hwnd: hwnd as usize,
                    pid,
                })
        }
    }
    pub fn valid(self) -> bool {
        Self::identify(self.window()) == Some(self)
    }
    pub fn foreground(self, app: &AppHandle) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        fg == self.window()
            || chat::is_reply(app, self, fg)
            || app
                .get_webview_window("overlay")
                .is_some_and(|w| w.hwnd().is_ok_and(|h| h.0 == fg))
    }
    pub fn rect(self) -> Option<RECT> {
        let mut r = RECT::default();
        unsafe {
            (GetWindowRect(self.window(), &mut r) != 0 && IsIconic(self.window()) == 0).then_some(r)
        }
    }
    // Exclude the title bar and invisible resize borders. Keep signed screen
    // coordinates: the game may be on a monitor left of the primary display.
    pub fn client_rect(self) -> Option<RECT> {
        let mut r = RECT::default();
        let mut origin = POINT::default();
        let screen = self.screen()?.rcMonitor;
        unsafe {
            if IsIconic(self.window()) != 0
                || GetClientRect(self.window(), &mut r) == 0
                || ClientToScreen(self.window(), &mut origin) == 0
            {
                return None;
            }
        }
        r.left = origin.x.max(screen.left);
        r.top = origin.y.max(screen.top);
        r.right = (r.right + origin.x).min(screen.right);
        r.bottom = (r.bottom + origin.y).min(screen.bottom);
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }
    pub fn monitor(self) -> usize {
        unsafe { MonitorFromWindow(self.window(), MONITOR_DEFAULTTONEAREST) as usize }
    }
    pub fn screen(self) -> Option<MONITORINFO> {
        let mut screen = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        unsafe {
            let mon = MonitorFromWindow(self.window(), MONITOR_DEFAULTTONEAREST);
            (GetMonitorInfoW(mon, &mut screen) != 0).then_some(screen)
        }
    }
    pub fn fullscreen(self) -> bool {
        let Some(r) = self.rect() else { return false };
        self.screen().is_some_and(|s| {
            let m = s.rcMonitor;
            r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
        })
    }
}

pub(super) fn menu_target(menu: &WebviewWindow) -> Result<Player, String> {
    let state = menu.state::<Overlay>();
    if menu.label() != "overlay"
        || !state.ready.load(Ordering::Acquire)
        || !lock(&state.settings).prefs.enabled
        || menu.hwnd().map_err(|e| e.to_string())?.0 != unsafe { GetForegroundWindow() }
    {
        return Err("菜单不在前台".into());
    }
    let player = *lock(&state.target);
    player
        .filter(|p| p.valid())
        .ok_or("Roblox Player 已关闭".into())
}

pub(super) fn request_close(player: Player) -> Result<(), String> {
    // Only the confirmed window gets WM_CLOSE. Never terminate or close other instances.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, player.pid);
        if handle.is_null() {
            return Err("无法等待 Player 退出".into());
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        if !player.valid() || PostMessageW(player.window(), WM_CLOSE, 0, 0) == 0 {
            return Err("无法确认或正常关闭 Player".into());
        }
        if WaitForSingleObject(handle.as_raw_handle(), 12_000) != WAIT_OBJECT_0 {
            return Err("Player 尚未退出，请在游戏中确认退出后再试".into());
        }
    }
    Ok(())
}

fn post(app: &AppHandle, message: u32, hwnd: usize) -> bool {
    let thread = app.state::<Overlay>().thread.load(Ordering::Acquire);
    thread != 0 && unsafe { PostThreadMessageW(thread, message, hwnd, 0) != 0 }
}

pub(super) fn notify(app: &AppHandle, message: u32) {
    post(app, message, 0);
}

// Tao's undecorated top-level windows still carry WS_CAPTION, WS_SYSMENU and
// WS_EX_WINDOWEDGE. Its show()/set_ignore_cursor_events() rewrite both styles.
// Install a real borderless popup before its first native show, and don't let a
// second visibility/style pass put a classic non-client frame behind WebView2.
unsafe fn popup(hwnd: HWND) -> bool {
    let frame = WS_OVERLAPPEDWINDOW | WS_DLGFRAME | WS_BORDER;
    let edges = WS_EX_WINDOWEDGE
        | WS_EX_CLIENTEDGE
        | WS_EX_STATICEDGE
        | WS_EX_DLGMODALFRAME
        | WS_EX_APPWINDOW;
    let style = (GetWindowLongW(hwnd, GWL_STYLE) as u32 & !frame) | WS_POPUP | WS_CLIPCHILDREN;
    let ex = (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & !edges) | WS_EX_TOOLWINDOW;
    // Never give the host a native title, even at startup.
    if GetWindowTextLengthW(hwnd) != 0 {
        SetWindowTextW(hwnd, windows_sys::core::w!(""));
    }
    SetWindowLongW(hwnd, GWL_STYLE, style as i32);
    SetWindowLongW(hwnd, GWL_EXSTYLE, ex as i32);
    for (attr, value) in [
        (DWMWA_TRANSITIONS_FORCEDISABLED, 1i32),
        (DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED),
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND),
    ] {
        DwmSetWindowAttribute(
            hwnd,
            attr as u32,
            (&value as *const i32).cast(),
            size_of::<i32>() as u32,
        );
    }
    SetWindowPos(
        hwnd,
        null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    ) != 0
        && GetWindowTextLengthW(hwnd) == 0
        && GetWindowLongW(hwnd, GWL_STYLE) as u32 & frame == 0
        && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & edges == 0
}

unsafe extern "system" fn event(
    _: HWINEVENTHOOK,
    kind: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if kind == EVENT_SYSTEM_FOREGROUND || (object == OBJID_WINDOW && child == 0) {
        let msg = if kind == EVENT_SYSTEM_FOREGROUND {
            FOREGROUND
        } else {
            GAME_WINDOW
        };
        PostThreadMessageW(GetCurrentThreadId(), msg, hwnd as usize, kind as isize);
    }
}

struct Hook(HWINEVENTHOOK);
impl Hook {
    fn new(kind: u32, pid: u32) -> Self {
        Self(unsafe {
            SetWinEventHook(
                kind,
                kind,
                null_mut(),
                Some(event),
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        })
    }
}
impl Drop for Hook {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                UnhookWinEvent(self.0);
            }
        }
    }
}

// Retain failed registrations for the foreground interval. A 1 Hz replay
// update must not retry a contested chord or spam the user with notifications.
#[derive(Default)]
struct Keys {
    desired: (Option<String>, Option<String>, Option<String>),
    menu: Option<String>,
    save: bool,
    reply: bool,
}
impl Keys {
    fn register(id: i32, key: &str) -> bool {
        chord(key).is_ok_and(|(mods, vk)| unsafe {
            RegisterHotKey(null_mut(), id, mods | MOD_NOREPEAT, vk) != 0
        })
    }
    fn sync(
        &mut self,
        app: &AppHandle,
        desired: Option<&Preferences>,
        replay: bool,
        reply: Option<&str>,
    ) {
        // Reply stays registered while focus moves between Player and its editor.
        // Never reserve the menu or replay chords while the streamer is typing.
        let next = (
            desired.map(|p| p.shortcut.clone()),
            desired.filter(|_| replay).map(|p| p.save_shortcut.clone()),
            reply.map(str::to_owned),
        );
        if self.desired == next {
            return;
        }
        if self.menu.take().is_some() {
            unsafe {
                UnregisterHotKey(null_mut(), MENU);
            }
        }
        if self.save {
            unsafe {
                UnregisterHotKey(null_mut(), SAVE);
            }
            self.save = false;
        }
        let change_reply = self.desired.2 != next.2;
        if change_reply && self.reply {
            unsafe {
                UnregisterHotKey(null_mut(), REPLY);
            }
            self.reply = false;
        }
        self.desired = next;
        let mut warning = String::new();
        if let Some(p) = desired {
            if Self::register(MENU, &p.shortcut) {
                self.menu = Some(p.shortcut.clone());
            } else if p.shortcut == "Alt+F"
                && chord(&p.save_shortcut) != chord("Alt+Shift+F")
                && (reply.is_none() || chord(&p.chat_shortcut) != chord("Alt+Shift+F"))
                && Self::register(MENU, "Alt+Shift+F")
            {
                self.menu = Some("Alt+Shift+F".into());
                warning = "Alt + F 已被占用，游戏内暂用 Alt + Shift + F。".into();
            } else {
                warning = format!("{} 无法注册，请更换菜单快捷键。", p.shortcut);
            }
            if replay {
                self.save = Self::register(SAVE, &p.save_shortcut);
                if !self.save {
                    warning.push_str(&format!(
                        "{} 已被占用，仍可在菜单中保存回放。",
                        p.save_shortcut
                    ));
                }
            }
        }
        if let Some(key) = reply {
            if change_reply {
                self.reply = Self::register(REPLY, key);
            }
            if !self.reply {
                warning.push_str(&format!("{key} 已被占用，请更换回复弹幕快捷键。"));
            }
        }
        if desired.is_some() {
            let _ = app.emit_to("main", "flowstrap:hotkey-status", &warning);
            if !warning.is_empty() {
                crate::toast(app, &warning);
            }
        }
        *lock(&app.state::<Overlay>().active_key) = self.menu.clone();
    }
}

fn sheet_bounds(client: RECT, dpi: u32, anchor: layout::Position) -> RECT {
    let scale = |v: i32| (v * dpi.max(96) as i32 + 48) / 96;
    let width = scale(384).min(client.right - client.left);
    let height = scale(688).min(client.bottom - client.top);
    let (x, y) = anchor.offset(
        client.right - client.left - width,
        client.bottom - client.top - height,
    );
    let left = client.left + x;
    let top = client.top + y;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn position(hwnd: HWND, player: Player, anchor: layout::Position) -> bool {
    let Some(client) = player.client_rect() else {
        return false;
    };
    unsafe {
        let r = sheet_bounds(client, GetDpiForWindow(player.window()), anchor);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOACTIVATE,
        ) != 0
    }
}

pub(super) fn start(app: AppHandle) {
    std::thread::spawn(move || unsafe {
        let mut drawer = Drawer::default();
        let mut chat = chat::Presenter::default();
        let mut island = island::Presenter::default();
        let state = app.state::<Overlay>();
        let mut msg = MSG::default();
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        let foreground = Hook::new(EVENT_SYSTEM_FOREGROUND, 0);
        if foreground.0.is_null() {
            crate::toast(
                &app,
                &format!("无法监听前台窗口：{}", io::Error::last_os_error()),
            );
            return;
        }
        state.thread.store(GetCurrentThreadId(), Ordering::Release);
        let mut settle = 0;
        let mut watch = 0usize;
        let mut keys = Keys::default();
        let mut notified_nvidia = false;
        let mut sharing = false;
        let mut nvidia = capture::nvidia::Watch::start(app.clone());
        let mut target = None;
        let mut vulkan_restore = VulkanRestoreTracker::default();
        let mut hooks = Vec::new();
        let mut hud = hud::Hud::default();
        notify(&app, UPDATE);
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                QUIT => break,
                WM_TIMER if settle != 0 && msg.wParam == settle => {
                    KillTimer(null_mut(), settle);
                    settle = 0;
                }
                // Recheck the live foreground window if a WinEvent was missed or delayed.
                WM_TIMER if watch != 0 && msg.hwnd.is_null() && msg.wParam == watch => (),
                WM_TIMER if island.timer(msg.wParam) => island.timeout(&app),
                WM_TIMER if hud.timer(msg.wParam) => {
                    hud.update(&app, target.filter(|_| !drawer.active()));
                    continue;
                }
                GAME_WINDOW if !target.is_some_and(|p: Player| p.hwnd == msg.wParam) => continue,
                TICK => {
                    // VSync-paced animation tick; skip foreground/hook reconciliation.
                    drawer.handle(&app, &msg);
                    continue;
                }
                HUD_TICK => {
                    // VSync-paced HUD morph / lyric line-slide tick.
                    if hud.vsync_matches(msg.wParam) {
                        hud.update_anim(&app, target.filter(|_| !drawer.active()));
                    }
                    continue;
                }
                WM_TIMER if drawer.timer(msg.wParam) => {
                    // A short-lived animation clock is not a foreground poll.
                    drawer.handle(&app, &msg);
                    continue;
                }
                chat::BUILT | chat::READY | chat::FAILED | chat::DESTROYED | chat::LEAVE => {
                    chat.handle(&app, &msg)
                }
                island::BUILT | island::READY | island::DONE | island::DESTROYED => {
                    island.handle(&app, &msg)
                }
                FOREGROUND | UPDATE | LAYOUT | CLOSE | GAME_WINDOW | WM_HOTKEY | READY | BUILT
                | DESTROYED | DISMISSED | PRESENTED => (),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    continue;
                }
            }
            let mut prefs = lock(&state.settings).prefs.clone();
            prefs.enabled &= state.ready.load(Ordering::Acquire);
            // At EVENT_SYSTEM_FOREGROUND delivery GetForegroundWindow can still
            // report the previous owner. Use the ordered event, and recheck
            // the live owner for every WM_HOTKEY and every IPC command.
            let live = GetForegroundWindow();
            let fg = if msg.message == FOREGROUND {
                msg.wParam as HWND
            } else {
                live
            };
            if msg.message == FOREGROUND && live != fg {
                // One delayed reconciliation if activation is still in flight.
                // Never schedule another on the timer path.
                if settle != 0 {
                    KillTimer(null_mut(), settle);
                }
                settle = SetTimer(null_mut(), 0, 75, None);
            }
            let in_menu = drawer.owns(fg);
            let in_chat = chat.owns(fg);
            let game = if in_menu || in_chat {
                None
            } else {
                Player::identify(fg)
            };
            let lost = target.is_some_and(|p| {
                !p.valid()
                    || (msg.message == GAME_WINDOW && msg.lParam as u32 == EVENT_OBJECT_DESTROY)
            });
            if msg.message == FOREGROUND && game.is_some() {
                activity::wake();
            }
            if lost || game.is_some() && game != target {
                drawer.discard(&app);
                state.capture.stop();
                hooks.clear();
                target = game;
                notified_nvidia = false;
                {
                    let mut current = lock(&state.target);
                    lock(&state.notices).clear();
                    *current = target;
                }
                if let Some(p) = target {
                    hooks.push(Hook::new(EVENT_OBJECT_DESTROY, p.pid));
                    hooks.push(Hook::new(EVENT_OBJECT_LOCATIONCHANGE, p.pid));
                }
                let _ = app.emit_to("overlay", "flowstrap:overlay-update", ());
            }
            if let Some(p) = target {
                if vulkan_restore.update(p.hwnd, IsIconic(p.window()) != 0, Instant::now())
                    && app
                        .state::<crate::RuntimeState>()
                        .vulkan_active
                        .load(Ordering::Acquire)
                {
                    nudge_vulkan_window(p);
                }
            } else {
                vulkan_restore.reset();
            }
            let eligible =
                prefs.enabled && target.is_some() && (game.is_some() || in_menu || in_chat);
            // Never reserve a shortcut for a merely pending game activation.
            let bind =
                eligible && (fg == live || in_menu && target.is_some_and(|p| p.window() == live));
            // Start the ring on actual game activation, not on the first menu
            // interaction. Keep a window-only stream across Alt+Tab.
            let chat_foreground =
                chat.owns(live) && target.is_some_and(|p| chat::is_reply(&app, p, live));
            nvidia.sync(&state.capture, target.filter(|_| prefs.enabled));
            state
                .capture
                .sync(&app, target, bind || chat_foreground, &prefs);
            let status = state.capture.status_for(target);
            let share = prefs.enabled && prefs.third_party_overlay && !status.monitor;
            if share != sharing {
                sharing = share;
                for label in ["overlay", "island"] {
                    if let Some(window) = app.get_webview_window(label) {
                        if let Ok(hwnd) = window.hwnd() {
                            if !public_capture(hwnd.0, share) {
                                crate::toast(&app, "无法更改叠加层的录制权限");
                            }
                        }
                    }
                }
            }
            if !status.nvidia || !prefs.enabled {
                if notified_nvidia {
                    lock(&state.notices)
                        .retain(|n| !matches!(n, island::Notice::RecordingDisabled { .. }));
                }
                notified_nvidia = false;
            } else if !notified_nvidia && target.is_some_and(|p| p.foreground(&app)) {
                island::push(
                    &app,
                    target,
                    island::Notice::RecordingDisabled {
                        stopped: state.capture.interrupted(),
                    },
                );
                notified_nvidia = true;
            }
            let can_reply = prefs.enabled
                && prefs.chat_enabled
                && !drawer.active()
                && !in_menu
                && chat.can_bind(&app, target)
                && target.is_some_and(|p| {
                    (p.window() == live || chat_foreground) && p.client_rect().is_some()
                });
            keys.sync(
                &app,
                (bind && !in_chat && !chat.owns(live)).then_some(&prefs),
                status.replay && !status.nvidia,
                can_reply.then_some(prefs.chat_shortcut.as_str()),
            );
            let toggle = msg.message == WM_HOTKEY
                && msg.wParam == MENU as usize
                && keys.menu.is_some()
                && eligible;
            // A normal return to Player during the exit animation must not
            // truncate it. Switching outside the pair always disposes at once.
            if !eligible {
                drawer.discard(&app);
            } else {
                if msg.message == FOREGROUND && !in_menu && drawer.interactive() {
                    drawer.close(&app);
                }
                if target.is_some() && !drawer.active() {
                    drawer.warm(&app);
                }
            }
            if toggle {
                if let Some(p) = target {
                    drawer.toggle(&app, p);
                }
            } else if msg.message == WM_HOTKEY
                && msg.wParam == SAVE as usize
                && keys.save
                && eligible
                && status.replay
            {
                if let Some(p) = target {
                    if let Err(e) = state.capture.command(&app, p, "save", &prefs) {
                        crate::toast(&app, &e);
                    }
                }
            }
            drawer.handle(&app, &msg);
            if eligible && !drawer.active() {
                drawer.warm(&app);
            }
            chat.sync(
                &app,
                target.filter(|_| prefs.enabled && prefs.chat_enabled),
                !drawer.active()
                    && target.is_some_and(|p| {
                        (live == p.window() || chat.owns(live)) && p.client_rect().is_some()
                    }),
                keys.reply,
                &msg,
            );
            state.lyrics.set_state(
                &app,
                prefs.enabled && prefs.hud && prefs.hud_lyrics,
                target.is_some(),
            );
            hud.update(
                &app,
                target.filter(|_| {
                    eligible && !in_menu && !drawer.active() && (prefs.hud || status.monitor)
                }),
            );
            island.sync(
                &app,
                target.filter(|_| prefs.enabled),
                target.is_some_and(|p| live == p.window() || drawer.owns(live) || chat_foreground),
                keys.menu.as_deref(),
                matches!(
                    msg.message,
                    GAME_WINDOW | LAYOUT | FOREGROUND | PRESENTED | DESTROYED
                ),
                &hud,
            );
            // Keep the 1s reconciliation timer armed only while overlay is enabled
            // and a Roblox Player is running or active; otherwise sleep in GetMessageW.
            let need_watch = prefs.enabled
                && (target.is_some()
                    || app
                        .state::<crate::RuntimeState>()
                        .player_running
                        .load(Ordering::Acquire));
            if need_watch && watch == 0 {
                watch = SetTimer(null_mut(), 0, WATCH_TICK_MS, None);
            } else if !need_watch && watch != 0 {
                KillTimer(null_mut(), watch);
                watch = 0;
            }
        }
        if settle != 0 {
            KillTimer(null_mut(), settle);
        }
        if watch != 0 {
            KillTimer(null_mut(), watch);
        }
        chat.dispose(&app);
        island.dismiss(&app);
        drawer.discard(&app);
        state.lyrics.shutdown();
        state.thread.store(0, Ordering::Release);
        keys.sync(&app, None, false, None);
    });
}

// Display affinity is a system-wide property of our top-level windows. This
// helper is only for public UI, never the independently protected chat HWND.
pub(super) fn public_capture(hwnd: HWND, share: bool) -> bool {
    let affinity = if share {
        WDA_NONE
    } else {
        WDA_EXCLUDEFROMCAPTURE
    };
    let mut current = 0;
    unsafe {
        (GetWindowDisplayAffinity(hwnd, &mut current) != 0 && current == affinity)
            || SetWindowDisplayAffinity(hwnd, affinity) != 0
    }
}

pub(super) fn monitor_allowed(app: &AppHandle, player: Player) -> bool {
    let state = app.state::<Overlay>();
    let prefs = lock(&state.settings).prefs.clone();
    prefs.enabled && prefs.allow_monitor() && player.fullscreen() && player.foreground(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vulkan_restore_tracker_fires_once_per_minimize_restore_with_cooldown() {
        let mut tracker = VulkanRestoreTracker::default();
        let t0 = Instant::now();
        assert!(!tracker.update(100, false, t0));
        assert!(!tracker.update(100, true, t0 + Duration::from_millis(50)));
        assert!(tracker.update(100, false, t0 + Duration::from_millis(200)));
        assert!(!tracker.update(100, false, t0 + Duration::from_millis(300)));
        // Immediate minimize/restore inside 800 ms cooldown is suppressed.
        assert!(!tracker.update(100, true, t0 + Duration::from_millis(400)));
        assert!(!tracker.update(100, false, t0 + Duration::from_millis(500)));
        // After cooldown, fires again.
        assert!(!tracker.update(100, true, t0 + Duration::from_millis(900)));
        assert!(tracker.update(100, false, t0 + Duration::from_millis(1100)));
        // Switching target resets state cleanly.
        assert!(!tracker.update(100, true, t0 + Duration::from_millis(1200)));
        assert!(!tracker.update(200, false, t0 + Duration::from_millis(2500)));
        assert_eq!(size_lparam(1919, 1080), ((1080isize) << 16) | 1919isize);
    }

    #[test]
    fn drawer_fits_client_and_anchors_to_its_right_edge() {
        let small = RECT {
            left: -1400,
            top: -90,
            right: -1050,
            bottom: 400,
        };
        let sheet = sheet_bounds(small, 144, layout::Layout::default().menu);
        assert_eq!(
            (sheet.left, sheet.top, sheet.right, sheet.bottom),
            (-1400, -90, -1050, 400)
        );
        let large = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let sheet = sheet_bounds(large, 120, layout::Layout::default().menu);
        assert_eq!(
            (sheet.left, sheet.top, sheet.right, sheet.bottom),
            (-480, 110, 0, 970)
        );
        let left = sheet_bounds(large, 120, layout::Position { x: 0, y: 100 });
        assert_eq!((left.left, left.bottom), (-1920, 1080));
        let center = sheet_bounds(large, 120, layout::Position { x: 50, y: 50 });
        assert_eq!((center.left, center.top), (-1200, 110));
    }
}
