//! A content-sized native status pill. It has no input surface, WebView or
//! hotkey affordance. No useful status means no visible window or timer.
mod surface;
use super::{capture::Status, layout::Position, lock, native::Player, AppHandle, Manager, Overlay};
use std::ptr::{null, null_mut};
use surface::{Palette, Surface};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

// Segoe MDL2 Assets: Record, History, Accept, Monitor and Globe.
const RECORD: u16 = 0xe7c8;
#[cfg(test)]
const REPLAY: u16 = 0xe81c;
const SAVED: u16 = 0xe73e;
const SCREEN: u16 = 0xe7f4;
const WORLD: u16 = 0xe909;

#[derive(PartialEq, Eq)]
struct Pill {
    items: Vec<(u16, String)>,
    colors: Palette,
    dpi: u32,
    anchor: Position,
    left: i32,
    available_height: i32,
    top: i32,
    available: i32,
}

fn items(status: &Status, region: Option<&str>) -> Vec<(u16, String)> {
    let mut items = Vec::new();
    if status.recording {
        items.push((
            RECORD,
            if status.pending {
                "准备录制"
            } else {
                "录制中"
            }
            .into(),
        ));
    }
    if status.highlight.is_some_and(|t| t.elapsed().as_secs() < 3) {
        items.push((SAVED, "回放已保存".into()));
    }
    if status.monitor && (status.recording || status.replay) {
        items.push((SCREEN, "屏幕".into()));
    }
    if let Some(region) = region.map(str::trim).filter(|s| !s.is_empty()) {
        items.push((WORLD, region.chars().take(36).collect()));
    }
    items
}

#[derive(Default)]
pub(super) struct Hud {
    hwnd: HWND,
    tick: usize,
    last: Option<Pill>,
}

impl Hud {
    pub fn timer(&self, id: usize) -> bool {
        self.tick != 0 && self.tick == id
    }
    fn dismiss(&mut self) {
        unsafe {
            if self.tick != 0 {
                KillTimer(null_mut(), self.tick);
                self.tick = 0;
            }
            self.last = None;
            if !self.hwnd.is_null() {
                DestroyWindow(std::mem::replace(&mut self.hwnd, null_mut()));
            }
        }
    }
    fn create(&mut self, app: &AppHandle) -> bool {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: w!("FlowstrapStatus"),
                ..Default::default()
            };
            RegisterClassW(&class);
            self.hwnd = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                class.lpszClassName,
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                class.hInstance,
                null(),
            );
            if self.hwnd.is_null() {
                return false;
            }
            if SetWindowDisplayAffinity(self.hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
                crate::toast(app, "系统未能从录制中排除状态胶囊");
            }
            true
        }
    }
    pub fn update(&mut self, app: &AppHandle, player: Option<Player>) {
        let Some(p) = player.filter(|p| p.window() == unsafe { GetForegroundWindow() }) else {
            return self.dismiss();
        };
        let Some(r) = p.client_rect() else {
            return self.dismiss();
        };
        let state = app.state::<Overlay>();
        let status = state.capture.status();
        let (hud, colors) = {
            let settings = lock(&state.settings);
            (
                settings.prefs.hud && settings.tracking,
                Palette::from_theme(&settings.theme),
            )
        };
        let parts = {
            let room = lock(&state.room);
            items(
                &status,
                room.as_ref()
                    .filter(|room| hud && room.pid == p.pid)
                    .map(|room| room.region.as_str()),
            )
        };
        let dpi = unsafe { GetDpiForWindow(p.window()) }.max(96);
        let inset = dpi as i32 / 6;
        let available = r.right - r.left - 2 * inset;
        if parts.is_empty() || available < 5 * inset || r.bottom - r.top < 5 * inset {
            return self.dismiss();
        }
        let pill = Pill {
            items: parts,
            colors,
            dpi,
            anchor: lock(&state.layout).hud,
            left: r.left + inset,
            available_height: r.bottom - r.top - 2 * inset,
            top: r.top + inset,
            available,
        };
        if self.last.as_ref() == Some(&pill) || (self.hwnd.is_null() && !self.create(app)) {
            return;
        }
        let Some(bitmap) = Surface::paint(&pill) else {
            return self.dismiss();
        };
        if !bitmap.present(self.hwnd, &pill) {
            return self.dismiss();
        }
        unsafe {
            if self.last.is_none() {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            // Position, theme and region are event-driven. Only an expiring
            // "saved" message needs a clock when the replay buffer is full.
            if self.tick == 0 && status.highlight.is_some_and(|t| t.elapsed().as_secs() < 3) {
                self.tick = SetTimer(null_mut(), 0, 1000, None);
            } else if self.tick != 0 && !pill.items.iter().any(|(id, _)| *id == SAVED) {
                KillTimer(null_mut(), self.tick);
                self.tick = 0;
            }
        }
        self.last = Some(pill);
    }
}
impl Drop for Hud {
    fn drop(&mut self) {
        self.dismiss();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dismiss_releases_the_native_window() {
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            assert!(!hwnd.is_null());
            let mut hud = Hud {
                hwnd,
                tick: 0,
                last: None,
            };
            hud.dismiss();
            assert!(hud.hwnd.is_null());
            assert_eq!(IsWindow(hwnd), 0);
        }
    }
    #[test]
    fn no_button_or_placeholder_when_idle() {
        let mut status = Status::default();
        assert!(items(&status, None).is_empty());
        assert!(items(&status, Some("  ")).is_empty());
        status.replay = true;
        status.seconds = 30;
        assert!(
            items(&status, None).is_empty(),
            "background buffering needs no HUD"
        );
        status.highlight = Some(std::time::Instant::now());
        assert_eq!(items(&status, None), vec![(SAVED, "回放已保存".into())]);
        status.highlight = None;
        status.recording = true;
        assert_eq!(items(&status, None).len(), 1);
        status.monitor = true;
        assert_eq!(items(&status, Some("新加坡")).len(), 3);
    }
}
