//! Paint one small top-down BGRA bitmap and present it atomically. GDI handles
//! text shaping/measurement; only the two circular edges need alpha coverage.
use super::{Pill, RECORD};
use std::ptr::null_mut;
use windows_sys::{
    core::w,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};

#[derive(PartialEq, Eq)]
pub(super) struct Palette {
    surface: u32,
    text: u32,
    accent: u32,
    on_accent: u32,
    error: u32,
    on_error: u32,
    divider: u32,
}
impl Palette {
    pub fn from_theme(theme: &serde_json::Value) -> Self {
        let color = |role: &str, fallback| {
            theme["hud"][role]
                .as_str()
                .and_then(|s| s.strip_prefix('#'))
                .filter(|s| s.len() == 6)
                .and_then(|s| u32::from_str_radix(s, 16).ok())
                .unwrap_or(fallback)
        };
        Self {
            surface: color("surface-container-high", 0x242b2e),
            text: color("on-surface", 0xe0e3e5),
            accent: color("primary", 0x5cd5ee),
            on_accent: color("on-primary", 0x003640),
            error: color("error", 0xffb4ab),
            on_error: color("on-error", 0x690005),
            divider: color("outline-variant", 0x3f484b),
        }
    }
}

pub(super) struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    font: HFONT,
    symbols: HFONT,
    size: SIZE,
    pixels: *mut u32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            for obj in [self.bitmap, self.font, self.symbols] {
                if !obj.is_null() {
                    DeleteObject(obj);
                }
            }
        }
    }
}

// DIBs use 0xAARRGGBB whereas GDI text colors are 0x00BBGGRR.
fn colorref(rgb: u32) -> COLORREF {
    rgb.swap_bytes() >> 8
}
fn blend(a: u32, b: u32, weight: f32) -> u32 {
    let t = (weight.clamp(0., 1.) * 255.).round() as u32;
    let channel = |shift: u32| {
        ((((a >> shift) & 255) * (255 - t) + ((b >> shift) & 255) * t + 127) / 255) << shift
    };
    channel(0) | channel(8) | channel(16) | channel(24)
}

impl Surface {
    pub fn paint(pill: &Pill) -> Option<Self> {
        let scale = |v: i32| (v * pill.dpi as i32 + 48) / 96;
        let c = &pill.colors;
        let height = scale(40);
        let (fill, glyph) = if pill.items.first()?.0 == RECORD {
            (c.error, c.on_error)
        } else {
            (c.accent, c.on_accent)
        };
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let font = |sz, weight, name| {
                CreateFontW(
                    -scale(sz),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    ANTIALIASED_QUALITY as _,
                    0,
                    name,
                )
            };
            let mut surface = Self {
                dc,
                bitmap: null_mut(),
                pixels: null_mut(),
                size: SIZE::default(),
                font: font(14, 600, w!("Microsoft YaHei UI")),
                symbols: font(16, 400, w!("Segoe MDL2 Assets")),
            };
            if surface.font.is_null() || surface.symbols.is_null() {
                return None;
            }
            SelectObject(dc, surface.font);
            let mut layout = Vec::new();
            let mut x = 0;
            for &(icon, ref label) in &pill.items {
                let wide: Vec<_> = label.encode_utf16().collect();
                let mut size = SIZE::default();
                if GetTextExtentPoint32W(dc, wide.as_ptr(), wide.len() as _, &mut size) == 0 {
                    return None;
                }
                let icon_x = if x == 0 { 0 } else { x + scale(22) };
                let left = if x == 0 {
                    scale(44)
                } else {
                    icon_x + scale(24)
                };
                let right = (left + size.cx + 1).min(pill.available - scale(15));
                if right - left < scale(12) {
                    break;
                }
                layout.push((icon, icon_x, wide, left, right));
                x = right;
            }
            if layout.is_empty() {
                return None;
            }
            let width = x + scale(15);
            surface.size = SIZE {
                cx: width,
                cy: height,
            };
            let bitmap = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            surface.bitmap =
                CreateDIBSection(dc, &bitmap, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if surface.bitmap.is_null() || bits.is_null() {
                return None;
            }
            surface.pixels = bits.cast();
            SelectObject(dc, surface.bitmap);
            let radius = height as f32 / 2.;
            let circle = |x: i32, y: i32| (x as f32 + 0.5 - radius).hypot(y as f32 + 0.5 - radius);
            let pixels = std::slice::from_raw_parts_mut(surface.pixels, (width * height) as usize);
            pixels.fill(c.surface);
            for (y, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
                for (x, pixel) in row[..height as usize].iter_mut().enumerate() {
                    *pixel = blend(
                        c.surface,
                        fill,
                        scale(15) as f32 + 0.5 - circle(x as i32, y as i32),
                    );
                }
                if (scale(12)..scale(28)).contains(&(y as i32)) {
                    for (_, icon_x, ..) in layout.iter().skip(1) {
                        row[(icon_x - scale(11)) as usize] = c.divider;
                    }
                }
            }
            SetBkMode(dc, TRANSPARENT as _);
            for (icon, icon_x, label, left, right) in layout {
                let first = icon_x == 0;
                let mut rect = RECT {
                    left: icon_x,
                    top: 0,
                    right: if first { height } else { icon_x + scale(16) },
                    bottom: height,
                };
                SelectObject(dc, surface.symbols);
                SetTextColor(dc, colorref(if first { glyph } else { c.accent }));
                let flags = DT_NOPREFIX | DT_VCENTER | DT_SINGLELINE;
                DrawTextW(dc, &icon, 1, &mut rect, flags | DT_CENTER | DT_NOCLIP);
                SelectObject(dc, surface.font);
                SetTextColor(dc, colorref(c.text));
                rect.left = left;
                rect.right = right;
                DrawTextW(
                    dc,
                    label.as_ptr(),
                    label.len() as _,
                    &mut rect,
                    flags | DT_END_ELLIPSIS,
                );
            }
            GdiFlush();
            // GDI leaves the high byte undefined. Supply premultiplied alpha
            // for UpdateLayeredWindow without a color key or jagged window region.
            let pixels = std::slice::from_raw_parts_mut(surface.pixels, (width * height) as usize);
            for (y, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
                for (x, pixel) in row.iter_mut().enumerate() {
                    *pixel |= 0xff000000;
                    let x = (x as i32).min(width - 1 - x as i32);
                    if x < height / 2 {
                        *pixel = blend(0, *pixel, radius + 0.5 - circle(x, y as i32));
                    }
                }
            }
            Some(surface)
        }
    }

    pub fn present(&self, hwnd: HWND, pill: &Pill) -> bool {
        let (x, y) = pill.anchor.offset(
            pill.available - self.size.cx,
            pill.available_height - self.size.cy,
        );
        let dst = POINT {
            x: pill.left + x,
            y: pill.top + y,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &dst,
                &self.size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::hud::{REPLAY, SAVED, SCREEN, WORLD};
    #[test]
    fn renders_measured_native_pills() {
        let dark = serde_json::json!({"hud":{"surface-container-high":"#00232E", "on-surface":"#C7EBFC", "primary":"#C5F3FF", "on-primary":"#00606F", "error":"#FF716C", "on-error":"#490006", "outline-variant":"#294C5A"}});
        let light = serde_json::json!({"hud":{"surface-container-high":"#f2e7ff", "on-surface":"#342348", "primary":"#755799", "on-primary":"#ffffff", "outline-variant":"#d5c6df"}});
        for (name, theme, dpi, items) in [
            ("region", &dark, 96, vec![(WORLD, "新加坡")]),
            (
                "record",
                &dark,
                96,
                vec![
                    (RECORD, "录制中"),
                    (REPLAY, "回放 30 秒"),
                    (WORLD, "Singapore"),
                ],
            ),
            (
                "replay",
                &light,
                144,
                vec![(REPLAY, "回放 16 秒"), (SCREEN, "屏幕"), (WORLD, "东京")],
            ),
            ("saved", &light, 120, vec![(SAVED, "回放已保存")]),
        ] {
            let pill = Pill {
                items: items.into_iter().map(|(i, s)| (i, s.into())).collect(),
                colors: Palette::from_theme(theme),
                dpi,
                available: 720,
                left: 80,
                anchor: crate::overlay::layout::Layout::default().hud,
                available_height: 500,
                top: 16,
            };
            let bitmap = Surface::paint(&pill).unwrap();
            let SIZE { cx, cy } = bitmap.size;
            let pixels = unsafe { std::slice::from_raw_parts(bitmap.pixels, (cx * cy) as usize) };
            assert!(cx > cy && cx <= pill.available);
            assert_eq!(pixels[0], 0);
            assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
            if let Some(dir) = std::env::var_os("FLOWSTRAP_TEST_VIDEO") {
                let raw: Vec<_> = pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("hud-{name}-{cx}x{cy}.bgra")),
                    raw,
                )
                .unwrap();
            }
        }
    }
}
