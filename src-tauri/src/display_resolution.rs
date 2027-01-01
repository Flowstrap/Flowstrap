use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MIN_WIDTH: u32 = 640;
pub const MAX_WIDTH: u32 = 7680;
pub const MIN_HEIGHT: u32 = 480;
pub const MAX_HEIGHT: u32 = 4320;
pub const DEFAULT_WIDTH: u32 = 1920;
pub const DEFAULT_HEIGHT: u32 = 1080;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayModeEntry {
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
    pub dpi_scale_percent: u32,
    pub supported_modes: Vec<DisplayModeEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionMode {
    Default,
    Window,
    Display,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolutionSpec {
    pub mode: ResolutionMode,
    pub width: u32,
    pub height: u32,
}

pub fn parse_engine_resolution(engine: &Value) -> Result<ResolutionSpec, String> {
    let mode_raw = engine
        .get("resolutionMode")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let mode = match mode_raw {
        "default" => ResolutionMode::Default,
        "window" => ResolutionMode::Window,
        "display" => ResolutionMode::Display,
        _ => return Err("分辨率模式必须是 default、window 或 display".into()),
    };

    let width = engine
        .get("resolutionWidth")
        .and_then(Value::as_u64)
        .map(|v| u32::try_from(v).unwrap_or(0))
        .unwrap_or(DEFAULT_WIDTH);
    let height = engine
        .get("resolutionHeight")
        .and_then(Value::as_u64)
        .map(|v| u32::try_from(v).unwrap_or(0))
        .unwrap_or(DEFAULT_HEIGHT);

    if !(MIN_WIDTH..=MAX_WIDTH).contains(&width) || !(MIN_HEIGHT..=MAX_HEIGHT).contains(&height) {
        return Err(format!(
            "分辨率宽高必须在 {MIN_WIDTH}–{MAX_WIDTH} × {MIN_HEIGHT}–{MAX_HEIGHT} 之间"
        ));
    }

    Ok(ResolutionSpec {
        mode,
        width,
        height,
    })
}

pub fn center_rect_in_work_area(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    outer_w: i32,
    outer_h: i32,
) -> (i32, i32, i32, i32) {
    let work_w = (work_right - work_left).max(1);
    let work_h = (work_bottom - work_top).max(1);
    let w = outer_w.max(1);
    let h = outer_h.max(1);
    let x = work_left + ((work_w - w) / 2).max(0);
    let y = work_top + ((work_h - h) / 2).max(0);
    (x, y, w, h)
}

#[tauri::command]
pub fn get_display_info() -> DisplayInfo {
    platform::query_display_info()
}

pub(crate) fn apply_for_launch(
    spec: ResolutionSpec,
    target_exe: &'static str,
    launched_pid: u32,
    warnings: &mut Vec<String>,
) {
    match spec.mode {
        ResolutionMode::Default => {}
        ResolutionMode::Window => {
            platform::schedule_window_resize(target_exe, launched_pid, spec.width, spec.height);
        }
        ResolutionMode::Display => {
            if let Err(err) = platform::apply_temporary_display_mode(target_exe, spec.width, spec.height) {
                warnings.push(err);
            }
        }
    }
}

pub(crate) fn restore_display_if_needed() {
    platform::restore_display_if_needed();
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::collections::BTreeMap;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        ChangeDisplaySettingsW, EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow,
        CDS_FULLSCREEN, DEVMODEW, DISP_CHANGE_SUCCESSFUL, DM_PELSWIDTH, DM_PELSHEIGHT,
        DM_DISPLAYFREQUENCY, ENUM_CURRENT_SETTINGS, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongPtrW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
        SWP_NOZORDER, SW_RESTORE,
    };

    static DISPLAY_OVERRIDE_ACTIVE: AtomicBool = AtomicBool::new(false);
    static DISPLAY_WATCH_GEN: AtomicU64 = AtomicU64::new(0);

    pub(super) fn query_display_info() -> DisplayInfo {
        let mut current: DEVMODEW = unsafe { std::mem::zeroed() };
        current.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        let has_current = unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut current) } != 0;

        let width = if has_current && current.dmPelsWidth > 0 {
            current.dmPelsWidth
        } else {
            DEFAULT_WIDTH
        };
        let height = if has_current && current.dmPelsHeight > 0 {
            current.dmPelsHeight
        } else {
            DEFAULT_HEIGHT
        };
        let refresh_rate = if has_current && current.dmDisplayFrequency > 0 {
            current.dmDisplayFrequency
        } else {
            60
        };
        let current_bpp = if has_current && current.dmBitsPerPel > 0 {
            current.dmBitsPerPel
        } else {
            32
        };

        let dpi = unsafe { GetDpiForSystem() };
        let dpi_scale_percent = if dpi >= 96 {
            ((dpi as f64 / 96.0) * 100.0).round() as u32
        } else {
            100
        };

        let mut best_by_size: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut idx = 0u32;
        loop {
            let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
            mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if unsafe { EnumDisplaySettingsW(null(), idx, &mut mode) } == 0 {
                break;
            }
            idx += 1;
            if mode.dmBitsPerPel != current_bpp {
                continue;
            }
            let w = mode.dmPelsWidth;
            let h = mode.dmPelsHeight;
            if w < MIN_WIDTH || h < MIN_HEIGHT || w > MAX_WIDTH || h > MAX_HEIGHT {
                continue;
            }
            let hz = mode.dmDisplayFrequency;
            best_by_size
                .entry((w, h))
                .and_modify(|prev| {
                    if hz > *prev {
                        *prev = hz;
                    }
                })
                .or_insert(hz);
        }

        let mut supported_modes: Vec<DisplayModeEntry> = best_by_size
            .into_iter()
            .map(|((w, h), hz)| DisplayModeEntry {
                width: w,
                height: h,
                refresh_rate: hz,
            })
            .collect();
        supported_modes.sort_by(|a, b| {
            let area_a = u64::from(a.width) * u64::from(a.height);
            let area_b = u64::from(b.width) * u64::from(b.height);
            area_b.cmp(&area_a).then_with(|| b.width.cmp(&a.width))
        });

        DisplayInfo {
            width,
            height,
            refresh_rate,
            dpi_scale_percent,
            supported_modes,
        }
    }

    pub(super) fn schedule_window_resize(
        target_exe: &'static str,
        launched_pid: u32,
        client_w: u32,
        client_h: u32,
    ) {
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(22);
            while Instant::now() < deadline {
                let mut candidate_pids = vec![launched_pid];
                if let Ok(running) = crate::activity::running(target_exe) {
                    for pid in running {
                        if !candidate_pids.contains(&pid) {
                            candidate_pids.push(pid);
                        }
                    }
                }
                if let Some(hwnd) = find_main_window_for_pids(&candidate_pids) {
                    if resize_window_client(hwnd, client_w, client_h) {
                        // Roblox may re-apply its initial saved window placement once after splash.
                        thread::sleep(Duration::from_millis(1400));
                        let _ = resize_window_client(hwnd, client_w, client_h);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(250));
            }
        });
    }

    struct EnumSearch {
        pids: Vec<u32>,
        found: HWND,
    }

    unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam as *mut EnumSearch);
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || !state.pids.contains(&pid) {
            return 1;
        }
        let mut rect = RECT::default();
        if windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut rect) == 0 {
            return 1;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        // Skip tiny helper / splash windows.
        if w < 300 || h < 200 {
            return 1;
        }
        state.found = hwnd;
        0
    }

    fn find_main_window_for_pids(pids: &[u32]) -> Option<HWND> {
        let mut search = EnumSearch {
            pids: pids.to_vec(),
            found: null_mut(),
        };
        unsafe {
            EnumWindows(Some(enum_window_proc), (&mut search as *mut EnumSearch) as LPARAM);
        }
        if search.found.is_null() {
            None
        } else {
            Some(search.found)
        }
    }

    fn resize_window_client(hwnd: HWND, client_w: u32, client_h: u32) -> bool {
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let dpi = GetDpiForWindow(hwnd).max(96);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: client_w as i32,
                bottom: client_h as i32,
            };
            if AdjustWindowRectExForDpi(&mut rect, style, 0, ex_style, dpi) == 0 {
                return false;
            }
            let outer_w = rect.right - rect.left;
            let outer_h = rect.bottom - rect.top;

            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let (x, y, w, h) = if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
                center_rect_in_work_area(
                    info.rcWork.left,
                    info.rcWork.top,
                    info.rcWork.right,
                    info.rcWork.bottom,
                    outer_w,
                    outer_h,
                )
            } else {
                (0, 0, outer_w, outer_h)
            };

            SetWindowPos(
                hwnd,
                null_mut(),
                x,
                y,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            ) != 0
        }
    }

    pub(super) fn apply_temporary_display_mode(
        target_exe: &'static str,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let mut current: DEVMODEW = unsafe { std::mem::zeroed() };
        current.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut current) } == 0 {
            return Err("无法读取当前显示器模式，已跳过分辨率切换".into());
        }
        if current.dmPelsWidth == width && current.dmPelsHeight == height {
            return Ok(());
        }

        let mut best: Option<DEVMODEW> = None;
        let mut idx = 0u32;
        loop {
            let mut candidate: DEVMODEW = unsafe { std::mem::zeroed() };
            candidate.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            if unsafe { EnumDisplaySettingsW(null(), idx, &mut candidate) } == 0 {
                break;
            }
            idx += 1;
            if candidate.dmPelsWidth == width
                && candidate.dmPelsHeight == height
                && candidate.dmBitsPerPel == current.dmBitsPerPel
            {
                let replace = best
                    .as_ref()
                    .map(|b| candidate.dmDisplayFrequency > b.dmDisplayFrequency)
                    .unwrap_or(true);
                if replace {
                    best = Some(candidate);
                }
            }
        }

        let mut chosen = best.ok_or_else(|| {
            format!("当前显示器不支持 {width}×{height} 独占分辨率，已跳过切换")
        })?;
        chosen.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;

        let res = unsafe { ChangeDisplaySettingsW(&mut chosen, CDS_FULLSCREEN) };
        if res != DISP_CHANGE_SUCCESSFUL {
            return Err(format!("切换显示器分辨率 {width}×{height} 失败（错误码 {res}）"));
        }

        DISPLAY_OVERRIDE_ACTIVE.store(true, Ordering::Release);
        let gen = DISPLAY_WATCH_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        thread::spawn(move || {
            // Give the freshly launched client a moment to settle before checking exit.
            thread::sleep(Duration::from_secs(4));
            loop {
                if DISPLAY_WATCH_GEN.load(Ordering::Acquire) != gen
                    || !DISPLAY_OVERRIDE_ACTIVE.load(Ordering::Acquire)
                {
                    break;
                }
                let alive = crate::activity::running(target_exe)
                    .map(|pids| !pids.is_empty())
                    .unwrap_or(false);
                if !alive {
                    restore_display_if_needed();
                    break;
                }
                thread::sleep(Duration::from_secs(2));
            }
        });
        Ok(())
    }

    pub(super) fn restore_display_if_needed() {
        if DISPLAY_OVERRIDE_ACTIVE.swap(false, Ordering::AcqRel) {
            unsafe {
                let _ = ChangeDisplaySettingsW(null_mut(), 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub(super) fn query_display_info() -> DisplayInfo {
        DisplayInfo {
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            refresh_rate: 60,
            dpi_scale_percent: 100,
            supported_modes: Vec::new(),
        }
    }

    pub(super) fn schedule_window_resize(_: &'static str, _: u32, _: u32, _: u32) {}

    pub(super) fn apply_temporary_display_mode(_: &'static str, _: u32, _: u32) -> Result<(), String> {
        Err("仅支持 Windows 显示器分辨率切换".into())
    }

    pub(super) fn restore_display_if_needed() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_engine_resolution_validates_modes_and_bounds() {
        let def = parse_engine_resolution(&json!({})).unwrap();
        assert_eq!(def.mode, ResolutionMode::Default);
        assert_eq!(def.width, DEFAULT_WIDTH);
        assert_eq!(def.height, DEFAULT_HEIGHT);

        let win = parse_engine_resolution(&json!({
            "resolutionMode": "window",
            "resolutionWidth": 1440,
            "resolutionHeight": 1080
        }))
        .unwrap();
        assert_eq!(win.mode, ResolutionMode::Window);
        assert_eq!((win.width, win.height), (1440, 1080));

        let disp = parse_engine_resolution(&json!({
            "resolutionMode": "display",
            "resolutionWidth": 2560,
            "resolutionHeight": 1440
        }))
        .unwrap();
        assert_eq!(disp.mode, ResolutionMode::Display);

        assert!(parse_engine_resolution(&json!({ "resolutionMode": "invalid" })).is_err());
        assert!(parse_engine_resolution(&json!({
            "resolutionMode": "window",
            "resolutionWidth": 320,
            "resolutionHeight": 1080
        }))
        .is_err());
        assert!(parse_engine_resolution(&json!({
            "resolutionMode": "window",
            "resolutionWidth": 1920,
            "resolutionHeight": 9999
        }))
        .is_err());
    }

    #[test]
    fn center_rect_positions_and_clamps_top_left() {
        assert_eq!(
            center_rect_in_work_area(0, 0, 2560, 1400, 1920, 1080),
            (320, 160, 1920, 1080)
        );
        assert_eq!(
            center_rect_in_work_area(100, 40, 1380, 760, 1920, 1080),
            (100, 40, 1920, 1080)
        );
    }

    #[test]
    fn query_display_info_returns_sane_values() {
        let info = get_display_info();
        assert!(info.width >= MIN_WIDTH);
        assert!(info.height >= MIN_HEIGHT);
        assert!(info.dpi_scale_percent >= 100);
    }
}
