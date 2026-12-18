//! Keep the WebView and its layout at the original size. Reallocating its
//! backing surface on each handoff can present the previous frame at (0, 0).
//! A window region limits both painting and hit testing to the launch card.
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct LaunchRect {
    left: u16,
    top: u16,
    right: u16,
    bottom: u16,
    radius: u16,
}

#[tauri::command]
pub(crate) fn set_launch_region(
    window: tauri::Window,
    rect: Option<LaunchRect>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::ptr::null_mut;
        use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn};

        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        let region = if let Some(rect) = rect {
            if rect.left >= rect.right || rect.top >= rect.bottom {
                return Err("Invalid launch window region".into());
            }
            // The DOM reports client pixels. Windows expects offsets from the
            // outer window, which can differ on maximized borderless windows.
            let inner = window.inner_position().map_err(|e| e.to_string())?;
            let outer = window.outer_position().map_err(|e| e.to_string())?;
            let (x, y) = (inner.x - outer.x, inner.y - outer.y);
            let diameter = 2 * i32::from(rect.radius);
            // Leave the antialiased edge to CSS, not the binary GDI mask.
            // SAFETY: the bounds are validated, with no borrowed GDI objects.
            let region = unsafe {
                CreateRoundRectRgn(
                    x + i32::from(rect.left) - 1,
                    y + i32::from(rect.top) - 1,
                    x + i32::from(rect.right) + 2,
                    y + i32::from(rect.bottom) + 2,
                    diameter,
                    diameter,
                )
            };
            if region.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            region
        } else {
            null_mut()
        };
        // SAFETY: only the caller's HWND is targeted. Windows takes ownership
        // on success. A null region restores the entire original window.
        if unsafe { SetWindowRgn(hwnd.0, region, 1) } == 0 {
            let error = std::io::Error::last_os_error();
            if !region.is_null() {
                unsafe { DeleteObject(region) };
            }
            return Err(error.to_string());
        }
    }
    #[cfg(not(windows))]
    let _ = (window, rect);
    Ok(())
}
