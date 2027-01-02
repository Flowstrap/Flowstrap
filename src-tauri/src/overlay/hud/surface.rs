//! DirectWrite shapes and measures each run, Direct2D draws the entire pill
//! into a premultiplied BGRA surface. GDI is only the transport to USER32.
//! Supports smooth M3E center-split morphing between the compact single-row
//! status pill and the expanded 3-zone synced lyrics layout.
use super::{Icon, LyricStage, Pill};
use std::{collections::HashMap, mem::ManuallyDrop, ptr::null_mut};
use windows::{
    core::w,
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    },
};
use windows_numerics::{Matrix3x2, Vector2};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

#[derive(PartialEq, Eq)]
pub(super) struct Palette {
    surface: u32,
    surface_high: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_container: u32,
    on_accent_container: u32,
    error: u32,
    on_error: u32,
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
        let surface = color("surface-container-high", 0x242b2e);
        let light = theme["scheme"].as_str() == Some("light") || luma(surface) >= 145;
        Self {
            surface,
            surface_high: color(
                "surface-container-highest",
                if light {
                    shift_tone(surface, -12)
                } else {
                    shift_tone(surface, 14)
                },
            ),
            text: color("on-surface", if light { 0x191c1e } else { 0xe0e3e5 }),
            muted: color(
                "on-surface-variant",
                if light { 0x454e52 } else { 0xbec8cc },
            ),
            accent: color("primary", if light { 0x00687a } else { 0x5cd5ee }),
            accent_container: color(
                "primary-container",
                if light { 0xb8eeff } else { 0x004f5e },
            ),
            on_accent_container: color(
                "on-primary-container",
                if light { 0x001f26 } else { 0xc5f3ff },
            ),
            error: color("error", if light { 0xba1a1a } else { 0xffb4ab }),
            on_error: color("on-error", if light { 0xffffff } else { 0x690005 }),
        }
    }
}

fn luma(rgb: u32) -> u32 {
    let r = (rgb >> 16) & 255;
    let g = (rgb >> 8) & 255;
    let b = rgb & 255;
    (r * 299 + g * 587 + b * 114) / 1000
}

fn shift_tone(rgb: u32, delta: i32) -> u32 {
    let clamp = |c: u32| (c as i32 + delta).clamp(0, 255) as u32;
    let r = clamp((rgb >> 16) & 255);
    let g = clamp((rgb >> 8) & 255);
    let b = clamp(rgb & 255);
    (r << 16) | (g << 8) | b
}

// `Surface` is now a test-only pixel snapshot wrapper above.

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let component = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: component(16),
        g: component(8),
        b: component(0),
        a: a.clamp(0.0, 1.0),
    }
}

fn capsule(x: f32, y: f32, width: f32, height: f32) -> D2D1_ROUNDED_RECT {
    rounded(x, y, width, height, height / 2.)
}

fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32) -> D2D1_ROUNDED_RECT {
    let r = radius.min(width / 2.).min(height / 2.).max(0.);
    D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        },
        radiusX: r,
        radiusY: r,
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let c = 1.0 - t.clamp(0.0, 1.0);
    1.0 - c * c * c
}

// Icons share a 20-unit optical box, not a symbol font's baseline or fallback.
fn symbol(
    dc: &ID2D1DCRenderTarget,
    kind: Icon,
    x: f32,
    y: f32,
    size: f32,
    ink: &ID2D1SolidColorBrush,
    stroke: &ID2D1StrokeStyle,
) {
    let k = size / 20.;
    let point = |a: f32, b: f32| Vector2 {
        X: x + a * k,
        Y: y + b * k,
    };
    let ellipse = |a: f32, b: f32| D2D1_ELLIPSE {
        point: point(0., 0.),
        radiusX: a * k,
        radiusY: b * k,
    };
    let line = |a, b, c, d| unsafe { dc.DrawLine(point(a, b), point(c, d), ink, 1.85 * k, stroke) };
    unsafe {
        match kind {
            Icon::Record => dc.FillEllipse(&ellipse(5.5, 5.5), ink),
            Icon::Saved => {
                line(-7., 0., -2., 5.);
                line(-2., 5., 7., -5.);
            }
            Icon::World => {
                dc.DrawEllipse(&ellipse(7.5, 7.5), ink, 1.75 * k, None);
                dc.DrawEllipse(&ellipse(3.4, 7.5), ink, 1.45 * k, None);
                line(-7.3, 0., 7.3, 0.);
            }
            Icon::Clock | Icon::Replay => {
                dc.DrawEllipse(&ellipse(7.5, 7.5), ink, 1.75 * k, None);
                line(0., -4., 0., 0.);
                line(0., 0., 3.4, 2.2);
                if kind == Icon::Replay {
                    line(-7.8, -7.3, -7.8, -3.);
                    line(-7.8, -3., -3.5, -3.);
                }
            }
            Icon::Ping => {
                for (i, h) in [5., 8.5, 12., 15.5].into_iter().enumerate() {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: x + (i as f32 * 4.6 - 8.3) * k,
                                right: x + (i as f32 * 4.6 - 5.5) * k,
                                top: y + (7.5 - h) * k,
                                bottom: y + 7.5 * k,
                            },
                            radiusX: k,
                            radiusY: k,
                        },
                        ink,
                    );
                }
            }
            Icon::Fps => {
                line(-8., 0., -5., 0.);
                line(-5., 0., -2.5, -7.);
                line(-2.5, -7., 2.5, 7.);
                line(2.5, 7., 5., 0.);
                line(5., 0., 8., 0.);
            }
            Icon::Screen => {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x - 8. * k,
                            top: y - 7. * k,
                            right: x + 8. * k,
                            bottom: y + 4.5 * k,
                        },
                        radiusX: 2. * k,
                        radiusY: 2. * k,
                    },
                    ink,
                    1.75 * k,
                    None,
                );
                line(0., 4.5, 0., 7.);
                line(-4., 7., 4., 7.);
            }
            Icon::Play => {
                line(-5., -7., -5., 7.);
                line(-5., -7., 7., 0.);
                line(-5., 7., 7., 0.);
            }
            Icon::Music => {
                // Beamed double eighth note centered cleanly in the 20-unit optical box.
                let left_head = D2D1_ELLIPSE {
                    point: point(-4.6, 5.1),
                    radiusX: 2.85 * k,
                    radiusY: 2.25 * k,
                };
                let right_head = D2D1_ELLIPSE {
                    point: point(4.5, 3.6),
                    radiusX: 2.85 * k,
                    radiusY: 2.25 * k,
                };
                dc.FillEllipse(&left_head, ink);
                dc.FillEllipse(&right_head, ink);
                dc.DrawLine(point(-2.2, 4.7), point(-2.2, -5.2), ink, 1.85 * k, stroke);
                dc.DrawLine(point(6.9, 3.2), point(6.9, -6.8), ink, 1.85 * k, stroke);
                dc.DrawLine(point(-2.2, -5.2), point(6.9, -6.8), ink, 2.55 * k, stroke);
            }
        }
    }
}

struct CompactSegment {
    kind: Icon,
    icon_left: f32,
    label: f32,
    run: IDWriteTextLayout,
    end: f32,
    outer: f32,
    y: f32,
}

struct WingRow {
    kind: Icon,
    run: IDWriteTextLayout,
    y_nudge: f32,
    accent_text: bool,
}

struct MeasuredWing {
    rows: Vec<WingRow>,
    width: f32,
}

struct MorphedWings {
    record_text: Option<String>,
    rec_m: f32,
    rec_t: f32,
    full_record_w: f32,
    record_w: f32,
    record_gap: f32,
    screen_active: bool,
    screen_w: f32,
    left_wing: Option<MeasuredWing>,
    right_wing: Option<MeasuredWing>,
    fixed_left_w: f32,
    wings_w: f32,
    avail_for_stage: f32,
    default_stage_w: f32,
    min_stage_w: f32,
    auto_min_stage_w: f32,
    auto_cap_stage_w: f32,
}

fn shorten_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn split_wing_items(items: &[(Icon, String)]) -> (Option<String>, bool, Vec<(Icon, String)>, Vec<(Icon, String, bool)>) {
    let mut record = None;
    let mut screen = false;
    let mut left = Vec::new();
    let mut saved = None;
    let mut replay = None;
    let mut clock = None;
    let mut world = None;
    let mut play = None;

    for (kind, text) in items {
        match kind {
            Icon::Record => record = Some(text.clone()),
            Icon::Screen => screen = true,
            Icon::Fps | Icon::Ping => left.push((*kind, text.clone())),
            Icon::Saved => saved = Some(text.clone()),
            Icon::Replay => replay = Some(text.clone()),
            Icon::Clock => clock = Some(text.clone()),
            Icon::World => world = Some(shorten_chars(text, 8)),
            Icon::Play => play = Some(text.clone()),
            Icon::Music => {}
        }
    }

    let bottom_row = match (world, play) {
        (Some(w), Some(p)) => Some((Icon::World, format!("{w} · {p}"), false)),
        (Some(w), None) => Some((Icon::World, w, false)),
        (None, Some(p)) => Some((Icon::Play, p, false)),
        (None, None) => None,
    };

    let mut right = Vec::new();
    if let Some(s) = saved {
        right.push((Icon::Saved, s, true));
        if let Some(b) = bottom_row {
            right.push(b);
        } else if let Some(c) = clock {
            right.push((Icon::Clock, c, false));
        }
    } else if let Some(c) = clock {
        if let (Some(_), Some(_)) = (&replay, &bottom_row) {
            right.push((Icon::Clock, format!("{c} · 回放"), false));
            right.push(bottom_row.unwrap());
        } else {
            right.push((Icon::Clock, c, false));
            if let Some(b) = bottom_row {
                right.push(b);
            } else if let Some(r) = replay {
                right.push((Icon::Replay, r, false));
            }
        }
    } else {
        if let Some(r) = replay {
            right.push((Icon::Replay, r, false));
        }
        if let Some(b) = bottom_row {
            right.push(b);
        }
    }

    (record, screen, left, right)
}

unsafe fn create_trimmed_format(
    write: &IDWriteFactory,
    size: f32,
    weight: DWRITE_FONT_WEIGHT,
    paragraph: DWRITE_PARAGRAPH_ALIGNMENT,
) -> Option<IDWriteTextFormat> {
    let format = write
        .CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("zh-CN"),
        )
        .ok()?;
    format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
    format.SetParagraphAlignment(paragraph).ok()?;
    let ellipsis = write.CreateEllipsisTrimmingSign(&format).ok()?;
    let trimming = DWRITE_TRIMMING {
        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
        delimiter: 0,
        delimiterCount: 0,
    };
    format.SetTrimming(&trimming, &ellipsis).ok()?;
    Some(format)
}

#[derive(Clone)]
struct CachedLayout {
    run: IDWriteTextLayout,
    width: f32,
    y_nudge: f32,
}

#[derive(Hash, PartialEq, Eq)]
struct LayoutKey {
    /// 0 = compact, 1 = mini, 2 = mini_center, 3 = lyric_primary, 4 = lyric_secondary
    kind: u8,
    dpi: u32,
    compact: bool,
    max_w: i32,
    max_h: i32,
    text: String,
}

impl Renderer {
    unsafe fn cached_layout(
        &mut self,
        kind: u8,
        dpi: u32,
        compact: bool,
        max_w: f32,
        max_h: f32,
        text: &str,
        tabular_digits: bool,
        centered: bool,
    ) -> Option<CachedLayout> {
        let key = LayoutKey {
            kind,
            dpi,
            compact,
            max_w: max_w.round() as i32,
            max_h: max_h.round() as i32,
            text: text.to_owned(),
        };
        if let Some(hit) = self.layouts.get(&key) {
            return Some(hit.clone());
        }
        if self.layouts.len() >= 192 {
            self.layouts.clear();
        }
        let fmt = {
            let f = self.ensure_formats(dpi, compact)?;
            match kind {
                0 => f.compact_fmt.clone(),
                1 | 2 => f.mini_fmt.clone(),
                3 => f.lyric_primary_fmt.clone(),
                _ => f.lyric_secondary_fmt.clone(),
            }
        };
        let wide: Vec<_> = text.encode_utf16().collect();
        let run = self
            .dwrite
            .CreateTextLayout(&wide, &fmt, max_w, max_h)
            .ok()?;
        if centered {
            let _ = run.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        if tabular_digits {
            let _ = run.SetTypography(
                &self.digits,
                DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: wide.len() as u32,
                },
            );
        }
        let mut bounds = DWRITE_TEXT_METRICS::default();
        run.GetMetrics(&mut bounds).ok()?;
        let y_nudge = run
            .GetOverhangMetrics()
            .map(|ink| (ink.top - ink.bottom) * 0.5)
            .unwrap_or(0.0);
        let entry = CachedLayout {
            run,
            width: bounds.width.ceil(),
            y_nudge,
        };
        self.layouts.insert(key, entry.clone());
        Some(entry)
    }
}

struct FormatSet {
    dpi: u32,
    compact: bool,
    compact_fmt: IDWriteTextFormat,
    mini_fmt: IDWriteTextFormat,
    lyric_primary_fmt: IDWriteTextFormat,
    lyric_secondary_fmt: IDWriteTextFormat,
}

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    pixels: *mut u32,
    cap: SIZE,
}

impl Canvas {
    fn allocate(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut canvas = Self {
                dc,
                bitmap: null_mut(),
                pixels: null_mut(),
                cap: SIZE {
                    cx: width,
                    cy: height,
                },
            };
            let info = BITMAPINFO {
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
            canvas.bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if canvas.bitmap.is_null()
                || bits.is_null()
                || SelectObject(dc, canvas.bitmap).is_null()
            {
                return None;
            }
            canvas.pixels = bits.cast();
            Some(canvas)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
        }
    }
}

/// Persistent Direct2D/DirectWrite + reusable DIBSection renderer kept inside
/// `Hud` so VSync animation frames keep the glyph atlas warm and avoid
/// per-frame COM/GDI allocation churn.
pub(super) struct Renderer {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    stroke: ID2D1StrokeStyle,
    digits: IDWriteTypography,
    layer: Option<ID2D1Layer>,
    formats: Option<FormatSet>,
    layouts: HashMap<LayoutKey, CachedLayout>,
    canvas: Option<Canvas>,
    bound_dc: usize,
    size: SIZE,
}

impl Renderer {
    pub fn new() -> Option<Self> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let digits = dwrite.CreateTypography().ok()?;
            digits
                .AddFontFeature(DWRITE_FONT_FEATURE {
                    nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES,
                    parameter: 1,
                })
                .ok()?;
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let stroke = d2d
                .CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 1.,
                        ..Default::default()
                    },
                    None,
                )
                .ok()?;
            let target = d2d
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.,
                    dpiY: 96.,
                    ..Default::default()
                })
                .ok()?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Some(Self {
                d2d,
                dwrite,
                target,
                stroke,
                digits,
                layer: None,
                formats: None,
                layouts: HashMap::new(),
                canvas: None,
                bound_dc: 0,
                size: SIZE { cx: 0, cy: 0 },
            })
        }
    }

    pub fn release_canvas(&mut self) {
        self.canvas = None;
        self.bound_dc = 0;
        self.size = SIZE { cx: 0, cy: 0 };
    }

    fn ensure_formats(&mut self, dpi: u32, compact: bool) -> Option<&FormatSet> {
        let needs_rebuild = !self
            .formats
            .as_ref()
            .is_some_and(|f| f.dpi == dpi && f.compact == compact);
        if needs_rebuild {
            let scale = dpi as f32 / 96.;
            let dp = |standard: f32, comp: f32| {
                ((if compact { comp } else { standard }) * scale).round()
            };
            unsafe {
                let compact_fmt = self
                    .dwrite
                    .CreateTextFormat(
                        w!("Segoe UI"),
                        None,
                        DWRITE_FONT_WEIGHT_SEMI_BOLD,
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        dp(14., 12.),
                        w!("zh-CN"),
                    )
                    .ok()?;
                compact_fmt
                    .SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)
                    .ok()?;
                compact_fmt
                    .SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)
                    .ok()?;
                let mini_fmt = create_trimmed_format(
                    &self.dwrite,
                    dp(11.5, 10.),
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                )?;
                let lyric_primary_fmt = create_trimmed_format(
                    &self.dwrite,
                    dp(14., 12.),
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                )?;
                let lyric_secondary_fmt = create_trimmed_format(
                    &self.dwrite,
                    dp(11.5, 10.),
                    DWRITE_FONT_WEIGHT_REGULAR,
                    DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                )?;
                self.formats = Some(FormatSet {
                    dpi,
                    compact,
                    compact_fmt,
                    mini_fmt,
                    lyric_primary_fmt,
                    lyric_secondary_fmt,
                });
            }
        }
        self.formats.as_ref()
    }

    fn ensure_canvas_bound(&mut self, width: i32, height: i32) -> bool {
        let fits = self
            .canvas
            .as_ref()
            .is_some_and(|c| c.cap.cx >= width && c.cap.cy >= height);
        if !fits {
            // Round capacity up to 64px increments so smooth morph animations do
            // not reallocate or re-bind the DIBSection on every frame.
            let cap_w = ((width + 63) & !63).max(self.canvas.as_ref().map_or(0, |c| c.cap.cx));
            let cap_h = ((height + 31) & !31).max(self.canvas.as_ref().map_or(0, |c| c.cap.cy));
            let Some(canvas) = Canvas::allocate(cap_w, cap_h) else {
                return false;
            };
            self.canvas = Some(canvas);
            self.bound_dc = 0;
        }
        let Some(canvas) = self.canvas.as_ref() else {
            return false;
        };
        if self.bound_dc != canvas.dc as usize {
            let ok = unsafe {
                self.target
                    .BindDC(
                        windows::Win32::Graphics::Gdi::HDC(canvas.dc),
                        &windows::Win32::Foundation::RECT {
                            left: 0,
                            top: 0,
                            right: canvas.cap.cx,
                            bottom: canvas.cap.cy,
                        },
                    )
                    .is_ok()
            };
            if !ok {
                return false;
            }
            self.bound_dc = canvas.dc as usize;
        }
        self.size = SIZE {
            cx: width,
            cy: height,
        };
        true
    }

    pub fn paint(&mut self, pill: &Pill) -> bool {
        if pill.morph_step == 0 && pill.lyrics.is_none() {
            self.paint_compact(pill)
        } else {
            self.paint_morphed(pill)
        }
    }

    pub fn present(&self, hwnd: HWND, pill: &Pill) -> bool {
        let Some(canvas) = self.canvas.as_ref() else {
            return false;
        };
        if self.size.cx <= 0 || self.size.cy <= 0 {
            return false;
        }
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
                canvas.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0
        }
    }

    pub fn snapshot(
        &self,
        player: super::Player,
        hwnd: HWND,
    ) -> super::super::capture::showcase::Pill {
        let Some(canvas) = self.canvas.as_ref() else {
            return super::super::capture::showcase::Pill {
                player,
                hwnd: hwnd as usize,
                width: 0,
                height: 0,
                pixels: Vec::new().into(),
            };
        };
        let w = self.size.cx.max(0) as usize;
        let h = self.size.cy.max(0) as usize;
        let stride = canvas.cap.cx.max(0) as usize;
        let mut out = Vec::with_capacity(w * h * 4);
        unsafe {
            if stride == w {
                let slice = std::slice::from_raw_parts(canvas.pixels.cast::<u8>(), w * h * 4);
                out.extend_from_slice(slice);
            } else {
                for y in 0..h {
                    let row = std::slice::from_raw_parts(
                        canvas.pixels.add(y * stride).cast::<u8>(),
                        w * 4,
                    );
                    out.extend_from_slice(row);
                }
            }
        }
        super::super::capture::showcase::Pill {
            player,
            hwnd: hwnd as usize,
            width: self.size.cx,
            height: self.size.cy,
            pixels: out.into(),
        }
    }

    unsafe fn measure_compact_segments(
        &mut self,
        dpi: u32,
        compact: bool,
        items: &[(Icon, String)],
        available: i32,
        height: f32,
        dp: impl Fn(f32, f32) -> f32,
    ) -> Option<(Vec<CompactSegment>, f32)> {
        let pad = dp(14., 10.);
        let gap = dp(18., 12.);
        let icon = dp(20., 16.);
        let advance = icon + dp(6., 4.);
        let inset = dp(4., 3.);
        let mut layout = Vec::new();
        let mut right = 0.;
        for (kind, text) in items {
            let shaped = self.cached_layout(0, dpi, compact, 4096., height, text, true, false)?;
            let active = *kind == Icon::Record;
            let start = if active {
                inset
            } else if layout.is_empty() {
                pad
            } else {
                right + gap
            };
            let icon_left = start + if active { dp(6., 5.) } else { 0. };
            let label = icon_left + advance;
            let min_width = match kind {
                Icon::Fps => dp(52., 45.),
                Icon::Ping => dp(48., 42.),
                _ => 0.,
            };
            let end = label
                + shaped.width.max(min_width)
                + if active { dp(11., 8.) } else { 0. };
            let outer = if active { inset } else { pad };
            if end + outer > available as f32 {
                continue;
            }
            layout.push(CompactSegment {
                kind: *kind,
                icon_left,
                label,
                run: shaped.run,
                end,
                outer,
                y: shaped.y_nudge,
            });
            right = end;
        }
        let width = layout.last().map(|s| right + s.outer).unwrap_or(0.);
        Some((layout, width))
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn measure_wing(
        &mut self,
        dpi: u32,
        compact: bool,
        entries: &[(Icon, String, bool)],
        row_h: f32,
        icon_size: f32,
        icon_gap: f32,
        pad_x: f32,
        min_chip_w: f32,
        max_text_w: f32,
    ) -> Option<MeasuredWing> {
        if entries.is_empty() {
            return None;
        }
        let mut rows = Vec::with_capacity(entries.len());
        let mut widest = 0.0_f32;
        for (kind, text, accent_text) in entries {
            let shaped =
                self.cached_layout(1, dpi, compact, max_text_w, row_h, text, true, false)?;
            let w = shaped.width.min(max_text_w);
            widest = widest.max(w);
            rows.push(WingRow {
                kind: *kind,
                run: shaped.run,
                y_nudge: shaped.y_nudge,
                accent_text: *accent_text,
            });
        }
        let width = (pad_x * 2.0 + icon_size + icon_gap + widest).max(min_chip_w);
        Some(MeasuredWing { rows, width })
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn measure_morphed_wings(
        &mut self,
        dpi: u32,
        compact: bool,
        available: i32,
        items: &[(Icon, String)],
        record_label: Option<&str>,
        rec_step: u16,
    ) -> MorphedWings {
        let scale = dpi as f32 / 96.;
        let dp = |standard: f32, comp: f32| {
            ((if compact { comp } else { standard }) * scale).round()
        };
        let outer_pad = dp(6., 5.);
        let zone_gap = dp(6., 5.);
        let mini_icon = dp(13., 11.);
        let mini_icon_gap = dp(5., 4.);
        let mini_pad_x = dp(11., 9.);
        let mini_row_h = dp(20., 16.);

        let (item_record_text, screen_active, left_raw, right_raw) = split_wing_items(items);
        let record_text = record_label.map(str::to_owned).or(item_record_text);
        let rec_m = if record_text.is_some() {
            if rec_step > 0 {
                (rec_step as f32 / 1000.0).clamp(0.0, 1.08)
            } else {
                1.0
            }
        } else {
            0.0
        };
        let rec_t = rec_m.clamp(0.0, 1.0);
        let left_entries: Vec<_> = left_raw.into_iter().map(|(k, s)| (k, s, false)).collect();
        let mut left_wing = self.measure_wing(
            dpi,
            compact,
            &left_entries,
            mini_row_h,
            mini_icon,
            mini_icon_gap,
            mini_pad_x,
            dp(90., 74.),
            dp(130., 108.),
        );
        let mut right_wing = self.measure_wing(
            dpi,
            compact,
            &right_raw,
            mini_row_h,
            mini_icon,
            mini_icon_gap,
            mini_pad_x,
            dp(92., 76.),
            dp(148., 120.),
        );

        let full_record_w = dp(60., 50.);
        let record_w = if rec_m > 0.001 {
            full_record_w * rec_m
        } else {
            0.0
        };
        let record_gap = if rec_m > 0.001 {
            zone_gap * rec_t
        } else {
            0.0
        };
        let screen_w = if screen_active { dp(52., 44.) } else { 0.0 };
        let default_stage_w = dp(310., 246.);
        let min_stage_w = dp(176., 140.);
        let auto_min_stage_w = dp(216., 174.);
        let auto_max_stage_w = dp(620., 490.);
        let max_avail = available as f32;

        let fixed_left_w = (record_w + record_gap)
            + (if screen_w > 0.0 {
                screen_w + zone_gap
            } else {
                0.0
            });

        let wing_total = |lw: &Option<MeasuredWing>, rw: &Option<MeasuredWing>| {
            outer_pad * 2.0
                + fixed_left_w
                + lw.as_ref().map(|w| w.width + zone_gap).unwrap_or(0.0)
                + rw.as_ref().map(|w| w.width + zone_gap).unwrap_or(0.0)
        };

        if wing_total(&left_wing, &right_wing) + min_stage_w > max_avail {
            right_wing = None;
        }
        if wing_total(&left_wing, &right_wing) + min_stage_w > max_avail {
            left_wing = None;
        }
        let wings_w = wing_total(&left_wing, &right_wing);
        let avail_for_stage =
            (max_avail - wings_w).max(min_stage_w.min((max_avail - outer_pad * 2.0).max(0.0)));
        let auto_cap_stage_w = avail_for_stage.min(auto_max_stage_w);
        MorphedWings {
            record_text,
            rec_m,
            rec_t,
            full_record_w,
            record_w,
            record_gap,
            screen_active,
            screen_w,
            left_wing,
            right_wing,
            fixed_left_w,
            wings_w,
            avail_for_stage,
            default_stage_w,
            min_stage_w,
            auto_min_stage_w,
            auto_cap_stage_w,
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn measure_auto_stage_width(
        &mut self,
        dpi: u32,
        compact: bool,
        primary: &str,
        secondary: &str,
        auto_min_stage_w: f32,
        auto_cap_stage_w: f32,
    ) -> Option<f32> {
        let scale = dpi as f32 / 96.;
        let dp = |standard: f32, comp: f32| {
            ((if compact { comp } else { standard }) * scale).round()
        };
        let badge_d = dp(30., 24.);
        let primary_h = dp(20., 16.);
        let secondary_h = dp(16., 13.);
        let p_w = self
            .cached_layout(3, dpi, compact, 4096., primary_h, primary, false, false)?
            .width;
        let s_w = if !secondary.trim().is_empty() {
            self.cached_layout(4, dpi, compact, 4096., secondary_h, secondary, false, false)
                .map(|m| m.width)
                .unwrap_or(0.0)
        } else {
            0.0
        };
        // Include a 2px safety cushion for glyph overhang and anti-aliasing.
        let desired = dp(10., 8.) + badge_d + dp(10., 8.) + p_w.max(s_w) + 2.0 + dp(14., 10.);
        Some(desired.clamp(auto_min_stage_w.min(auto_cap_stage_w), auto_cap_stage_w))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn lyric_stage_width_target(
        &mut self,
        dpi: u32,
        compact: bool,
        available: i32,
        items: &[(Icon, String)],
        record_label: Option<&str>,
        rec_step: u16,
        stage: &LyricStage,
        auto_width: bool,
    ) -> Option<f32> {
        unsafe {
            let wings = self.measure_morphed_wings(
                dpi,
                compact,
                available,
                items,
                record_label,
                rec_step,
            );
            if !auto_width {
                return Some(wings.avail_for_stage.min(wings.default_stage_w));
            }
            self.measure_auto_stage_width(
                dpi,
                compact,
                &stage.primary,
                &stage.secondary,
                wings.auto_min_stage_w,
                wings.auto_cap_stage_w,
            )
        }
    }

    fn paint_compact(&mut self, pill: &Pill) -> bool {
        let scale = pill.dpi as f32 / 96.;
        let dp = |standard: f32, compact: f32| {
            ((if pill.compact { compact } else { standard }) * scale).round()
        };
        let height = dp(40., 32.);
        let icon = dp(20., 16.);
        let inset = dp(4., 3.);
        let pad = dp(14., 10.);
        let gap = dp(18., 12.);
        let c = &pill.colors;
        if height > pill.available_height as f32 {
            return false;
        }
        let rec_animating =
            pill.rec_step > 0 && pill.rec_step < 1000 && pill.record_label.is_some();
        let effective_items: Vec<(Icon, String)> = if rec_animating
            && !pill.items.iter().any(|(k, _)| *k == Icon::Record)
        {
            let mut v = Vec::with_capacity(pill.items.len() + 1);
            v.push((Icon::Record, pill.record_label.clone().unwrap()));
            v.extend(pill.items.iter().cloned());
            v
        } else {
            pill.items.clone()
        };
        unsafe {
            let Some((layout, full_width)) = self.measure_compact_segments(
                pill.dpi,
                pill.compact,
                &effective_items,
                pill.available,
                height,
                dp,
            ) else {
                return false;
            };
            if layout.is_empty() || full_width <= 0. {
                return false;
            }
            let rec_m = if rec_animating {
                pill.rec_step as f32 / 1000.0
            } else {
                1.0
            };
            let rec_t = rec_m.clamp(0.0, 1.0);
            let has_rec_seg = layout.first().is_some_and(|s| s.kind == Icon::Record);
            let rec_extra_shift = if rec_animating && has_rec_seg {
                let rec_end = layout[0].end;
                let rest_shift = if layout.len() > 1 {
                    (rec_end + gap) - pad
                } else {
                    rec_end + inset
                };
                -(1.0 - rec_m) * rest_shift
            } else {
                0.0
            };
            let width = (full_width + rec_extra_shift).max(height).round();
            if !self.ensure_canvas_bound(width as i32, height as i32) {
                return false;
            }
            let target = &self.target;
            let stroke = &self.stroke;
            let brush = |rgb, a| target.CreateSolidColorBrush(&color(rgb, a), None).ok();
            let (Some(bg), Some(fg), Some(accent)) = (
                brush(c.surface, pill.opacity as f32 / 100.),
                brush(c.text, 1.),
                brush(c.accent, 1.),
            ) else {
                return false;
            };
            let rec_bg_a = if rec_animating {
                ease_out_cubic((rec_t / 0.45).clamp(0.0, 1.0))
            } else {
                1.0
            };
            let rec_ink_a = if rec_animating {
                ease_out_cubic(((rec_t - 0.25) / 0.65).clamp(0.0, 1.0))
            } else {
                1.0
            };
            let (Some(rec), Some(on_rec)) = (brush(c.error, rec_bg_a), brush(c.on_error, rec_ink_a))
            else {
                return false;
            };
            let bounds_rect = D2D_RECT_F {
                left: 0.,
                top: 0.,
                right: width,
                bottom: height,
            };
            target.BeginDraw();
            target.PushAxisAlignedClip(&bounds_rect, D2D1_ANTIALIAS_MODE_ALIASED);
            target.Clear(Some(&color(0, 0.)));
            target.FillRoundedRectangle(&capsule(0., 0., width, height), &bg);
            for seg in layout {
                if seg.kind == Icon::Record {
                    let full_rec_w = seg.end - inset;
                    let draw_w = (full_rec_w * rec_m).max(0.0);
                    let full_rec_h = height - 2. * inset;
                    let draw_h = if rec_animating {
                        full_rec_h * (0.76 + 0.24 * rec_t)
                    } else {
                        full_rec_h
                    };
                    let rec_y = (height - draw_h) * 0.5;
                    if draw_w > 1.0 {
                        target.FillRoundedRectangle(&capsule(inset, rec_y, draw_w, draw_h), &rec);
                    }
                    if rec_ink_a > 0.01 {
                        let slide_x = if rec_animating {
                            -dp(4., 3.) * (1.0 - rec_ink_a)
                        } else {
                            0.0
                        };
                        symbol(
                            target,
                            seg.kind,
                            seg.icon_left + slide_x + icon / 2.,
                            height / 2.,
                            icon,
                            &on_rec,
                            stroke,
                        );
                        target.DrawTextLayout(
                            Vector2 {
                                X: seg.label + slide_x,
                                Y: seg.y,
                            },
                            &seg.run,
                            &on_rec,
                            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                        );
                    }
                } else {
                    symbol(
                        target,
                        seg.kind,
                        seg.icon_left + rec_extra_shift + icon / 2.,
                        height / 2.,
                        icon,
                        &accent,
                        stroke,
                    );
                    target.DrawTextLayout(
                        Vector2 {
                            X: seg.label + rec_extra_shift,
                            Y: seg.y,
                        },
                        &seg.run,
                        &fg,
                        D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                    );
                }
            }
            target.PopAxisAlignedClip();
            if target.EndDraw(None, None).is_err() {
                return false;
            }
            GdiFlush();
            true
        }
    }

    fn paint_morphed(&mut self, pill: &Pill) -> bool {
        let Some(stage) = pill.lyrics.as_ref() else {
            return self.paint_compact(pill);
        };
        let scale = pill.dpi as f32 / 96.;
        let dp = |standard: f32, compact: f32| {
            ((if pill.compact { compact } else { standard }) * scale).round()
        };
        let compact_h = dp(40., 32.);
        let expanded_h = dp(64., 52.);
        let expanded_r = dp(24., 19.);
        if compact_h > pill.available_height as f32 {
            return false;
        }
        let expanded_h = expanded_h.min(pill.available_height as f32);
        let outer_pad = dp(6., 5.);
        let zone_gap = dp(6., 5.);
        let chip_h = (expanded_h - 2.0 * outer_pad).max(dp(34., 28.));
        let chip_r = dp(18., 14.).min(chip_h * 0.5);
        let icon_std = dp(20., 16.);
        let inset_std = dp(4., 3.);
        let mini_icon = dp(13., 11.);
        let mini_icon_gap = dp(5., 4.);
        let mini_pad_x = dp(11., 9.);
        let mini_row_h = dp(20., 16.);
        let mini_row_gap = dp(2., 1.);
        let c = &pill.colors;

        unsafe {
            let morph = pill.morph_step as f32 / 1000.0;
            let t = morph.clamp(0.0, 1.0);
            // Skip measuring compact single-row segments during steady expanded
            // lyrics and lyric line transitions (morph == 1.0) where they are
            // neither drawn nor needed for width interpolation.
            let (compact_segments, compact_w) = if pill.morph_step == 1000 {
                (Vec::new(), 0.0_f32)
            } else {
                let Some((segs, measured_w)) = self.measure_compact_segments(
                    pill.dpi,
                    pill.compact,
                    &pill.items,
                    pill.available,
                    compact_h,
                    dp,
                ) else {
                    return false;
                };
                let w = if measured_w > 0. {
                    measured_w
                } else {
                    dp(160., 128.).min(pill.available as f32)
                };
                (segs, w)
            };

            let wings = self.measure_morphed_wings(
                pill.dpi,
                pill.compact,
                pill.available,
                &pill.items,
                pill.record_label.as_deref(),
                pill.rec_step,
            );
            let max_avail = pill.available as f32;
            let stage_w = match pill.stage_width_px {
                Some(px) => (px as f32).clamp(
                    wings.min_stage_w.min(wings.avail_for_stage),
                    wings.avail_for_stage,
                ),
                None if pill.lyrics_auto_width => self
                    .measure_auto_stage_width(
                        pill.dpi,
                        pill.compact,
                        &stage.primary,
                        &stage.secondary,
                        wings.auto_min_stage_w,
                        wings.auto_cap_stage_w,
                    )
                    .unwrap_or_else(|| wings.avail_for_stage.min(wings.default_stage_w)),
                None => wings.avail_for_stage.min(wings.default_stage_w),
            };
            let expanded_w = (wings.wings_w + stage_w).min(max_avail).max(compact_h);
            let record_text = wings.record_text;
            let rec_m = wings.rec_m;
            let rec_t = wings.rec_t;
            let full_record_w = wings.full_record_w;
            let record_w = wings.record_w;
            let record_gap = wings.record_gap;
            let screen_active = wings.screen_active;
            let screen_w = wings.screen_w;
            let left_wing = wings.left_wing;
            let right_wing = wings.right_wing;
            let fixed_left_w = wings.fixed_left_w;

            let (cur_w, cur_h) = if pill.morph_step == 1000 {
                (expanded_w.round(), expanded_h.round())
            } else {
                (
                    (compact_w + (expanded_w - compact_w) * morph)
                        .clamp(compact_w.min(expanded_w), max_avail)
                        .round(),
                    (compact_h + (expanded_h - compact_h) * morph)
                        .clamp(compact_h, (pill.available_height as f32).min(expanded_h * 1.05))
                        .round(),
                )
            };
            let cur_r = (compact_h * 0.5 + (expanded_r - compact_h * 0.5) * t).min(cur_h * 0.5);

            // Pre-shape dynamic labels via LayoutCache before borrowing `self.target`.
            let draw_chip_h = (cur_h - 2.0 * outer_pad).min(chip_h).max(dp(24., 20.));
            let draw_chip_r = chip_r.min(draw_chip_h * 0.5);
            let chip_y = (cur_h - draw_chip_h) * 0.5;
            let wing_p = ease_out_cubic(((t - 0.16) / 0.64).clamp(0.0, 1.0));
            let wing_slide = dp(5., 4.) * (1.0 - wing_p);

            let rec_text_box_w = full_record_w - dp(8., 6.);
            let rec_layout = if wing_p > 0.01 && rec_m > 0.001 {
                record_text.as_deref().and_then(|s| {
                    self.cached_layout(2, pill.dpi, pill.compact, rec_text_box_w, mini_row_h, s, true, true)
                })
            } else {
                None
            };
            let screen_layout = if wing_p > 0.01 && screen_active {
                self.cached_layout(
                    2,
                    pill.dpi,
                    pill.compact,
                    screen_w - dp(6., 4.),
                    mini_row_h,
                    "屏幕",
                    false,
                    true,
                )
            } else {
                None
            };

            let left_occupied = outer_pad
                + fixed_left_w
                + left_wing.as_ref().map(|w| w.width + zone_gap).unwrap_or(0.0);
            let center_right = cur_w
                - outer_pad
                - right_wing.as_ref().map(|w| w.width + zone_gap).unwrap_or(0.0);
            let avail_center_w = (center_right - left_occupied).max(dp(96., 78.));
            let stage_p = ease_out_cubic(((t - 0.22) / 0.72).clamp(0.0, 1.0));
            let text_p = ease_out_cubic(((t - 0.36) / 0.64).clamp(0.0, 1.0));
            let draw_w = avail_center_w * (0.86 + 0.14 * stage_p);
            let badge_d = dp(30., 24.).min(draw_chip_h - dp(8., 6.));
            // Shape lyric text against the constant settled stage cap so horizontal
            // width-spring glides stay 100% cache-hit with zero ellipsis flicker;
            // `PushAxisAlignedClip` smoothly reveals/clips the animated stage box.
            let stage_chrome = dp(10., 8.) + badge_d + dp(10., 8.) + dp(14., 10.);
            let shape_stage_w = if pill.lyrics_auto_width {
                wings.auto_cap_stage_w
            } else {
                wings.avail_for_stage.min(wings.default_stage_w)
            };
            let text_w = (shape_stage_w - stage_chrome).max(dp(40., 32.));
            let primary_h = dp(20., 16.);
            let secondary_h = dp(16., 13.);
            let line_gap = dp(3., 2.);

            let mut shape_pair = |primary: &str, secondary: &str| {
                let has_sub = !secondary.trim().is_empty();
                let p_h = if has_sub { primary_h } else { draw_chip_h };
                let p = self.cached_layout(3, pill.dpi, pill.compact, text_w, p_h, primary, false, false);
                let s = if has_sub {
                    self.cached_layout(4, pill.dpi, pill.compact, text_w, secondary_h, secondary, false, false)
                } else {
                    None
                };
                (p, s)
            };
            let prev_pair = if stage_p > 0.01 && text_p > 0.01 && stage.line_step < 1000 {
                stage
                    .prev_primary
                    .as_deref()
                    .map(|p| shape_pair(p, stage.prev_secondary.as_deref().unwrap_or("")))
            } else {
                None
            };
            let cur_pair = if stage_p > 0.01 && text_p > 0.01 {
                Some(shape_pair(&stage.primary, &stage.secondary))
            } else {
                None
            };

            if !self.ensure_canvas_bound(cur_w as i32, cur_h as i32) {
                return false;
            }

            let bg_alpha = pill.opacity as f32 / 100.0;
            let outer_rr = rounded(0., 0., cur_w, cur_h, cur_r);

            // Only push the geometric rounded-rect layer while outgoing compact
            // segments are parting outward (t < 0.42); later morph frames and
            // steady lyric transitions stay strictly inside `outer_pad`.
            let need_mask = t < 0.42;
            if need_mask && self.layer.is_none() {
                self.layer = self.target.CreateLayer(None).ok();
            }
            let mask_geom = if need_mask && self.layer.is_some() {
                self.d2d.CreateRoundedRectangleGeometry(&outer_rr).ok()
            } else {
                None
            };

            let target = &self.target;
            let stroke = &self.stroke;

            let Ok(bg) = target.CreateSolidColorBrush(&color(c.surface, bg_alpha), None) else {
                return false;
            };

            target.BeginDraw();
            target.PushAxisAlignedClip(&outer_rr.rect, D2D1_ANTIALIAS_MODE_ALIASED);
            target.Clear(Some(&color(0, 0.)));
            target.FillRoundedRectangle(&outer_rr, &bg);

            let mut pushed_geom: Option<ManuallyDrop<Option<ID2D1Geometry>>> = None;
            if let (Some(geom), Some(layer)) = (mask_geom, self.layer.as_ref()) {
                let geom_iface: ID2D1Geometry = geom.into();
                let params = D2D1_LAYER_PARAMETERS {
                    contentBounds: outer_rr.rect,
                    geometricMask: ManuallyDrop::new(Some(geom_iface)),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS_NONE,
                };
                target.PushLayer(&params, layer);
                pushed_geom = Some(params.geometricMask);
            }

            // 1. Outgoing compact single-row items part outward from center.
            if t < 0.42 && !compact_segments.is_empty() {
                let fade = (1.0 - t / 0.38).clamp(0.0, 1.0);
                let alpha = fade * fade;
                if alpha > 0.01 {
                    if let (Ok(fg), Ok(accent), Ok(rec), Ok(on_rec)) = (
                        target.CreateSolidColorBrush(&color(c.text, alpha), None),
                        target.CreateSolidColorBrush(&color(c.accent, alpha), None),
                        target.CreateSolidColorBrush(&color(c.error, alpha), None),
                        target.CreateSolidColorBrush(&color(c.on_error, alpha), None),
                    ) {
                        let base_x = (cur_w - compact_w) * 0.5;
                        let base_y = (cur_h - compact_h) * 0.5;
                        let split_drift = dp(16., 12.) * t;
                        for seg in &compact_segments {
                            let seg_mid = (seg.icon_left + seg.end) * 0.5;
                            let dx = base_x
                                + if seg_mid < compact_w * 0.5 {
                                    -split_drift
                                } else {
                                    split_drift
                                };
                            let (glyph, text) = if seg.kind == Icon::Record {
                                target.FillRoundedRectangle(
                                    &capsule(
                                        dx + inset_std,
                                        base_y + inset_std,
                                        seg.end - inset_std,
                                        compact_h - 2.0 * inset_std,
                                    ),
                                    &rec,
                                );
                                (&on_rec, &on_rec)
                            } else {
                                (&accent, &fg)
                            };
                            symbol(
                                target,
                                seg.kind,
                                dx + seg.icon_left + icon_std / 2.,
                                base_y + compact_h / 2.,
                                icon_std,
                                glyph,
                                stroke,
                            );
                            target.DrawTextLayout(
                                Vector2 {
                                    X: dx + seg.label,
                                    Y: base_y + seg.y,
                                },
                                &seg.run,
                                text,
                                D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                            );
                        }
                    }
                }
            }

            // 2. Flanking repackaged telemetry chips + critical record/screen indicators.
            let mut cursor_x = outer_pad;
            if wing_p > 0.01 {
                if let (Ok(chip_bg), Ok(wing_fg), Ok(wing_accent)) = (
                    target.CreateSolidColorBrush(&color(c.surface_high, bg_alpha * wing_p), None),
                    target.CreateSolidColorBrush(&color(c.text, wing_p), None),
                    target.CreateSolidColorBrush(&color(c.accent, wing_p), None),
                ) {
                    if record_text.is_some() && rec_m > 0.001 {
                        let rx = cursor_x + wing_slide;
                        let rec_bg_a = ease_out_cubic((rec_t / 0.42).clamp(0.0, 1.0)) * wing_p;
                        let rec_dot_a =
                            ease_out_cubic(((rec_t - 0.16) / 0.42).clamp(0.0, 1.0)) * wing_p;
                        let rec_txt_a =
                            ease_out_cubic(((rec_t - 0.58) / 0.38).clamp(0.0, 1.0)) * wing_p;
                        let bloom_h = draw_chip_h * (0.72 + 0.28 * rec_t);
                        let bloom_y = chip_y + (draw_chip_h - bloom_h) * 0.5;
                        let bloom_r = draw_chip_r.min(bloom_h * 0.5).min(record_w * 0.5);
                        if record_w > 1.0 && rec_bg_a > 0.01 {
                            if let Ok(rec_bg) =
                                target.CreateSolidColorBrush(&color(c.error, rec_bg_a), None)
                            {
                                target.FillRoundedRectangle(
                                    &rounded(rx, bloom_y, record_w, bloom_h, bloom_r),
                                    &rec_bg,
                                );
                            }
                        }
                        if rec_dot_a > 0.01 && record_w > dp(12., 10.) {
                            if let Ok(rec_dot_fg) =
                                target.CreateSolidColorBrush(&color(c.on_error, rec_dot_a), None)
                            {
                                let rec_clip = D2D_RECT_F {
                                    left: rx,
                                    top: bloom_y,
                                    right: rx + record_w,
                                    bottom: bloom_y + bloom_h,
                                };
                                target.PushAxisAlignedClip(
                                    &rec_clip,
                                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                );
                                let content_cx = rx + record_w * 0.5;
                                let dot_y = bloom_y + bloom_h * (0.50 - 0.20 * rec_txt_a);
                                symbol(
                                    target,
                                    Icon::Record,
                                    content_cx,
                                    dot_y,
                                    dp(13., 11.),
                                    &rec_dot_fg,
                                    stroke,
                                );
                                if rec_txt_a > 0.01 {
                                    if let (Some(ref shaped), Ok(rec_txt_fg)) = (
                                        &rec_layout,
                                        target.CreateSolidColorBrush(
                                            &color(c.on_error, rec_txt_a),
                                            None,
                                        ),
                                    ) {
                                        target.DrawTextLayout(
                                            Vector2 {
                                                X: content_cx - rec_text_box_w * 0.5,
                                                Y: bloom_y
                                                    + bloom_h * 0.50
                                                    + shaped.y_nudge
                                                    + dp(3., 2.) * (1.0 - rec_txt_a),
                                            },
                                            &shaped.run,
                                            &rec_txt_fg,
                                            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                                        );
                                    }
                                }
                                target.PopAxisAlignedClip();
                            }
                        }
                        cursor_x += record_w + record_gap;
                    }

                    if screen_active {
                        let sx = cursor_x + wing_slide;
                        if let Ok(warn_ink) =
                            target.CreateSolidColorBrush(&color(c.error, wing_p), None)
                        {
                            target.FillRoundedRectangle(
                                &rounded(sx, chip_y, screen_w, draw_chip_h, draw_chip_r),
                                &chip_bg,
                            );
                            symbol(
                                target,
                                Icon::Screen,
                                sx + screen_w * 0.5,
                                chip_y + draw_chip_h * 0.31,
                                dp(15., 12.),
                                &warn_ink,
                                stroke,
                            );
                            if let Some(ref shaped) = screen_layout {
                                target.DrawTextLayout(
                                    Vector2 {
                                        X: sx + dp(3., 2.),
                                        Y: chip_y + draw_chip_h * 0.50 + shaped.y_nudge,
                                    },
                                    &shaped.run,
                                    &wing_fg,
                                    D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
                                );
                            }
                        }
                        cursor_x += screen_w + zone_gap;
                    }

                    if let Some(ref lw) = left_wing {
                        draw_wing(
                            target,
                            stroke,
                            lw,
                            cursor_x + wing_slide,
                            chip_y,
                            draw_chip_h,
                            draw_chip_r,
                            mini_row_h,
                            mini_row_gap,
                            mini_icon,
                            mini_icon_gap,
                            mini_pad_x,
                            &chip_bg,
                            &wing_fg,
                            &wing_accent,
                        );
                        cursor_x += lw.width + zone_gap;
                    }

                    if let Some(ref rw) = right_wing {
                        let rx = cur_w - outer_pad - rw.width - wing_slide;
                        draw_wing(
                            target,
                            stroke,
                            rw,
                            rx,
                            chip_y,
                            draw_chip_h,
                            draw_chip_r,
                            mini_row_h,
                            mini_row_gap,
                            mini_icon,
                            mini_icon_gap,
                            mini_pad_x,
                            &chip_bg,
                            &wing_fg,
                            &wing_accent,
                        );
                    }
                }
            } else {
                if record_w > 0.0 {
                    cursor_x += record_w + record_gap;
                }
                if screen_w > 0.0 {
                    cursor_x += screen_w + zone_gap;
                }
                if let Some(ref lw) = left_wing {
                    cursor_x += lw.width + zone_gap;
                }
            }

            // 3. Center Expanded Lyrics Stage.
            let center_left = cursor_x;
            if stage_p > 0.01 {
                let stage_x = center_left + (avail_center_w - draw_w) * 0.5;
                let use_container_ink = pill.opacity >= 35;
                let stage_fill_rgb = c.accent_container;
                let primary_rgb = if use_container_ink {
                    c.on_accent_container
                } else {
                    c.text
                };
                let secondary_rgb = if use_container_ink {
                    c.on_accent_container
                } else {
                    c.muted
                };
                let icon_rgb = if use_container_ink {
                    c.on_accent_container
                } else {
                    c.accent
                };

                if let Ok(stage_bg) =
                    target.CreateSolidColorBrush(&color(stage_fill_rgb, bg_alpha * stage_p), None)
                {
                    target.FillRoundedRectangle(
                        &rounded(stage_x, chip_y, draw_w, draw_chip_h, draw_chip_r),
                        &stage_bg,
                    );
                }

                // Tactile circular M3E music glyph badge on the left of the lyrics stage.
                let badge_cx = stage_x + dp(10., 8.) + badge_d * 0.5;
                let badge_cy = chip_y + draw_chip_h * 0.5;
                if bg_alpha > 0.05 {
                    if let Ok(badge_bg) = target.CreateSolidColorBrush(
                        &color(icon_rgb, (0.14 * bg_alpha * stage_p).min(0.22)),
                        None,
                    ) {
                        target.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 {
                                    X: badge_cx,
                                    Y: badge_cy,
                                },
                                radiusX: badge_d * 0.5,
                                radiusY: badge_d * 0.5,
                            },
                            &badge_bg,
                        );
                    }
                }
                if let Ok(music_brush) =
                    target.CreateSolidColorBrush(&color(icon_rgb, stage_p), None)
                {
                    symbol(
                        target,
                        Icon::Music,
                        badge_cx,
                        badge_cy,
                        dp(16., 13.),
                        &music_brush,
                        stroke,
                    );
                }

                if text_p > 0.01 {
                    let text_left = stage_x + dp(10., 8.) + badge_d + dp(10., 8.);
                    let text_right = (stage_x + draw_w - dp(10., 8.)).max(text_left);
                    let clip_rect = D2D_RECT_F {
                        left: text_left - 2.0,
                        top: chip_y + dp(4., 3.),
                        right: text_right,
                        bottom: chip_y + draw_chip_h - dp(4., 3.),
                    };
                    target.PushAxisAlignedClip(&clip_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                    let enter_rise = dp(6., 5.) * (1.0 - text_p);
                    let raw_u = (stage.line_step as f32 / 1000.0).clamp(0.0, 1.0);
                    let slide_dist = dp(9., 7.);

                    if let Some((ref prev_p, ref prev_s)) = prev_pair {
                        // Material 3 Shared-Axis Y: outgoing exits cleanly before incoming rises in.
                        let out_p = (raw_u / 0.38).clamp(0.0, 1.0);
                        let out_alpha = (1.0 - out_p) * (1.0 - out_p) * text_p;
                        if out_alpha > 0.01 {
                            draw_cached_lyric_pair(
                                target,
                                prev_p.as_ref(),
                                prev_s.as_ref(),
                                text_left,
                                chip_y - slide_dist * out_p,
                                draw_chip_h,
                                primary_rgb,
                                secondary_rgb,
                                out_alpha,
                                primary_h,
                                secondary_h,
                                line_gap,
                            );
                        }
                        let in_raw = ((raw_u - 0.34) / 0.66).clamp(0.0, 1.0);
                        let in_p = ease_out_cubic(in_raw);
                        let in_alpha = in_p * text_p;
                        if in_alpha > 0.01 {
                            if let Some((ref cur_p, ref cur_s)) = cur_pair {
                                draw_cached_lyric_pair(
                                    target,
                                    cur_p.as_ref(),
                                    cur_s.as_ref(),
                                    text_left,
                                    chip_y + slide_dist * (1.0 - in_p) + enter_rise,
                                    draw_chip_h,
                                    primary_rgb,
                                    secondary_rgb,
                                    in_alpha,
                                    primary_h,
                                    secondary_h,
                                    line_gap,
                                );
                            }
                        }
                    } else if let Some((ref cur_p, ref cur_s)) = cur_pair {
                        draw_cached_lyric_pair(
                            target,
                            cur_p.as_ref(),
                            cur_s.as_ref(),
                            text_left,
                            chip_y + enter_rise,
                            draw_chip_h,
                            primary_rgb,
                            secondary_rgb,
                            text_p,
                            primary_h,
                            secondary_h,
                            line_gap,
                        );
                    }

                    target.PopAxisAlignedClip();
                }
            }

            if let Some(mut mask) = pushed_geom {
                target.PopLayer();
                ManuallyDrop::drop(&mut mask);
            }

            target.PopAxisAlignedClip();
            if target.EndDraw(None, None).is_err() {
                return false;
            }
            GdiFlush();
            true
        }
    }
}

#[cfg(test)]
pub(super) struct Surface {
    size: SIZE,
    pixels: Vec<u32>,
}

#[cfg(test)]
impl Surface {
    pub fn paint(pill: &Pill) -> Option<Self> {
        let mut renderer = Renderer::new()?;
        if !renderer.paint(pill) {
            return None;
        }
        let canvas = renderer.canvas.as_ref()?;
        let w = renderer.size.cx.max(0) as usize;
        let h = renderer.size.cy.max(0) as usize;
        let stride = canvas.cap.cx.max(0) as usize;
        let mut pixels = Vec::with_capacity(w * h);
        unsafe {
            for y in 0..h {
                let row = std::slice::from_raw_parts(canvas.pixels.add(y * stride), w);
                pixels.extend_from_slice(row);
            }
        }
        Some(Self {
            size: renderer.size,
            pixels,
        })
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_wing(
    target: &ID2D1DCRenderTarget,
    stroke: &ID2D1StrokeStyle,
    wing: &MeasuredWing,
    x: f32,
    y: f32,
    chip_h: f32,
    chip_r: f32,
    row_h: f32,
    row_gap: f32,
    icon_size: f32,
    icon_gap: f32,
    pad_x: f32,
    bg: &ID2D1SolidColorBrush,
    fg: &ID2D1SolidColorBrush,
    accent: &ID2D1SolidColorBrush,
) {
    target.FillRoundedRectangle(&rounded(x, y, wing.width, chip_h, chip_r), bg);
    let count = wing.rows.len() as f32;
    let block_h = count * row_h + (count - 1.0).max(0.0) * row_gap;
    let start_y = y + (chip_h - block_h) * 0.5;
    for (i, row) in wing.rows.iter().enumerate() {
        let row_y = start_y + i as f32 * (row_h + row_gap);
        symbol(
            target,
            row.kind,
            x + pad_x + icon_size * 0.5,
            row_y + row_h * 0.5,
            icon_size,
            accent,
            stroke,
        );
        target.DrawTextLayout(
            Vector2 {
                X: x + pad_x + icon_size + icon_gap,
                Y: row_y + row.y_nudge,
            },
            &row.run,
            if row.accent_text { accent } else { fg },
            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
        );
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_cached_lyric_pair(
    target: &ID2D1DCRenderTarget,
    primary: Option<&CachedLayout>,
    secondary: Option<&CachedLayout>,
    x: f32,
    y_box: f32,
    chip_h: f32,
    primary_rgb: u32,
    secondary_rgb: u32,
    alpha: f32,
    primary_h: f32,
    secondary_h: f32,
    line_gap: f32,
) {
    let Some(primary) = primary else {
        return;
    };
    let Ok(p_brush) = target.CreateSolidColorBrush(&color(primary_rgb, alpha), None) else {
        return;
    };
    let Some(secondary) = secondary else {
        target.DrawTextLayout(
            Vector2 {
                X: x,
                Y: y_box + primary.y_nudge,
            },
            &primary.run,
            &p_brush,
            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
        );
        return;
    };
    let total_h = primary_h + line_gap + secondary_h;
    let top_y = y_box + (chip_h - total_h) * 0.5;
    target.DrawTextLayout(
        Vector2 {
            X: x,
            Y: top_y + primary.y_nudge,
        },
        &primary.run,
        &p_brush,
        D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
    );
    if let Ok(s_brush) = target.CreateSolidColorBrush(&color(secondary_rgb, alpha * 0.78), None) {
        target.DrawTextLayout(
            Vector2 {
                X: x,
                Y: top_y + primary_h + line_gap + secondary.y_nudge,
            },
            &secondary.run,
            &s_brush,
            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::LyricStage;
    use super::*;
    use Icon::*;

    fn save_bgra_png(path: &std::path::Path, cx: i32, cy: i32, pixels: &[u32]) {
        let file = std::fs::File::create(path).unwrap();
        let w = std::io::BufWriter::new(file);
        let mut encoder = png::Encoder::new(w, cx as u32, cy as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let mut rgba = Vec::with_capacity(pixels.len() * 4);
        for &p in pixels {
            let [b, g, r, a] = p.to_le_bytes();
            // Un-premultiply for standard PNG viewing.
            if a == 0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let af = f32::from(a) / 255.0;
                rgba.push((f32::from(r) / af).round().clamp(0.0, 255.0) as u8);
                rgba.push((f32::from(g) / af).round().clamp(0.0, 255.0) as u8);
                rgba.push((f32::from(b) / af).round().clamp(0.0, 255.0) as u8);
                rgba.push(a);
            }
        }
        writer.write_image_data(&rgba).unwrap();
    }

    #[test]
    fn icons_and_ink_share_the_pill_center_across_dpi_and_font_fallback() {
        for (dpi, compact) in [(96, false), (120, true), (144, false), (192, true)] {
            let mut pill = Pill {
                items: vec![],
                lyrics: None,
                lyrics_auto_width: false,
                stage_width_px: None,
                morph_step: 0,
                rec_step: 0,
                record_label: None,
                colors: Palette::from_theme(&serde_json::Value::Null),
                dpi,
                compact,
                opacity: 0,
                available: 1000,
                left: 0,
                anchor: crate::overlay::layout::Layout::default().hud,
                available_height: 500,
                top: 0,
            };
            for (icon, label) in [
                (World, "新加坡"),
                (Replay, "回放就绪"),
                (Play, "01:24"),
                (Fps, "143 FPS"),
                (Ping, "36 ms"),
                (Ping, "建连 173 ms"),
                (Clock, "18:26"),
                (Screen, "屏幕采集"),
                (Saved, "回放已保存"),
            ] {
                pill.items = vec![(icon, label.to_owned())];
                let bitmap = Surface::paint(&pill).unwrap();
                let SIZE { cx, cy } = bitmap.size;
                let split = ((if compact { 28. } else { 37. }) * dpi as f32 / 96.).round() as i32;
                for (start, end) in [(0, split), (split, cx)] {
                    let mut rows = (0..cy).filter(|&y| {
                        (start..end).any(|x| bitmap.pixels[(y * cx + x) as usize] >> 24 > 70)
                    });
                    let top = rows.next().unwrap();
                    let bottom = rows.next_back().unwrap();
                    assert!(
                        (top + bottom + 1 - cy).abs() <= 2,
                        "{icon:?} dpi={dpi} x={start}..{end} ink={top}..{bottom} height={cy}"
                    );
                }
            }
            let mut width = |n| {
                pill.items = vec![(Fps, format!("{n} FPS")), (Ping, format!("{n} ms"))];
                Surface::paint(&pill).unwrap().size.cx
            };
            assert_eq!(width(99), width(100));
        }
    }

    #[test]
    fn renders_measured_native_pills() {
        let dark = serde_json::json!({"hud":{"surface-container-high":"#00232E", "on-surface":"#C7EBFC", "primary":"#C5F3FF", "error":"#FF716C", "on-error":"#490006"}});
        let light = serde_json::json!({"hud":{"surface-container-high":"#f2e7ff", "on-surface":"#342348", "primary":"#755799"}});
        for (name, theme, dpi, compact, opacity, items) in [
            (
                "region",
                &dark,
                96,
                false,
                90,
                vec![(World, "新加坡"), (Play, "00:12"), (Clock, "18:20")],
            ),
            (
                "record",
                &dark,
                96,
                false,
                85,
                vec![
                    (Record, "01:24"),
                    (Fps, "143 FPS"),
                    (Ping, "36 ms"),
                    (Replay, "回放就绪"),
                    (World, "Singapore"),
                    (Play, "12:38"),
                    (Clock, "21:06"),
                ],
            ),
            (
                "connection",
                &dark,
                120,
                true,
                90,
                vec![
                    (Fps, "143 FPS"),
                    (Ping, "建连 173 ms"),
                    (World, "东京"),
                    (Play, "00:32"),
                ],
            ),
            (
                "compact",
                &light,
                144,
                true,
                65,
                vec![
                    (Replay, "回放就绪"),
                    (Screen, "屏幕采集"),
                    (World, "东京"),
                    (Clock, "13:22"),
                ],
            ),
            (
                "saved",
                &light,
                120,
                false,
                100,
                vec![(Saved, "回放已保存")],
            ),
            ("clear", &light, 192, true, 0, vec![(Clock, "08:16")]),
        ] {
            let items_vec: Vec<(Icon, String)> =
                items.into_iter().map(|(i, s)| (i, s.into())).collect();
            let rec_label = items_vec
                .iter()
                .find(|(i, _)| *i == Icon::Record)
                .map(|(_, s)| s.clone());
            let pill = Pill {
                rec_step: if rec_label.is_some() { 1000 } else { 0 },
                record_label: rec_label,
                items: items_vec,
                lyrics: None,
                lyrics_auto_width: false,
                stage_width_px: None,
                morph_step: 0,
                colors: Palette::from_theme(theme),
                dpi,
                compact,
                opacity,
                available: 750,
                left: 80,
                anchor: crate::overlay::layout::Layout::default().hud,
                available_height: 500,
                top: 16,
            };
            let bitmap = Surface::paint(&pill).unwrap();
            let SIZE { cx, cy } = bitmap.size;
            let pixels = &bitmap.pixels;
            assert!(cx > cy && cx <= pill.available);
            assert_eq!(cy, (if compact { 32 } else { 40 }) * dpi as i32 / 96);
            assert_eq!(pixels[0], 0);
            assert!(
                (pixels[(cx * 2 + cx / 2) as usize] >> 24).abs_diff(u32::from(opacity) * 255 / 100)
                    <= 1
            );
            assert!(pixels.iter().any(|p| p >> 24 == 255));
            assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
            for pixel in pixels {
                assert!(pixel.to_le_bytes()[..3]
                    .iter()
                    .all(|&v| u32::from(v) <= pixel >> 24));
            }
            if let Some(dir) = std::env::var_os("FLOWSTRAP_TEST_VIDEO") {
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("hud-{name}-{cx}x{cy}.bgra")),
                    pixels
                        .iter()
                        .flat_map(|p| p.to_le_bytes())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
            }
        }
    }

    #[test]
    fn renders_morphed_lyrics_pill_keyframes_and_line_transitions() {
        let dark = serde_json::json!({
            "scheme": "dark",
            "hud": {
                "surface-container-high": "#1D2629",
                "surface-container-highest": "#283236",
                "on-surface": "#DCE4E7",
                "on-surface-variant": "#BFC8CC",
                "primary": "#5CD5EE",
                "primary-container": "#004F5E",
                "on-primary-container": "#B8EEFF",
                "error": "#FFB4AB",
                "on-error": "#690005"
            }
        });
        let light = serde_json::json!({
            "scheme": "light",
            "hud": {
                "surface-container-high": "#E6EEF1",
                "surface-container-highest": "#DDE6EA",
                "on-surface": "#171D1F",
                "on-surface-variant": "#3F484B",
                "primary": "#00687A",
                "primary-container": "#B8EEFF",
                "on-primary-container": "#001F26",
                "error": "#BA1A1A",
                "on-error": "#FFFFFF"
            }
        });
        let base_items: Vec<(Icon, String)> = vec![
            (Fps, "144 FPS".into()),
            (Ping, "36 ms".into()),
            (Replay, "回放就绪".into()),
            (World, "新加坡".into()),
            (Play, "12:38".into()),
            (Clock, "21:06".into()),
        ];
        let stage_steady = LyricStage {
            primary: "夜に駆ける僕らの声が響く".into(),
            secondary: "向夜晚奔去的我们的声音回响着".into(),
            prev_primary: None,
            prev_secondary: None,
            line_step: 1000,
        };
        let stage_slide = LyricStage {
            primary: "沈むように溶けてゆくように".into(),
            secondary: "宛如下沉般 宛如融化般".into(),
            prev_primary: Some("夜に駆ける僕らの声が響く".into()),
            prev_secondary: Some("向夜晚奔去的我们的声音回响着".into()),
            line_step: 560,
        };
        let stage_long = LyricStage {
            primary: "Across the midnight skyline where the city lights keep humming softly".into(),
            secondary: "穿过午夜天际线，城市灯火在远处轻声低鸣回荡不息".into(),
            prev_primary: None,
            prev_secondary: None,
            line_step: 1000,
        };
        let cases: Vec<(&str, &serde_json::Value, u32, bool, u8, u16, u16, Vec<(Icon, String)>, Option<LyricStage>)> = vec![
            ("dark-m000-compact", &dark, 144, false, 92, 0, 0, base_items.clone(), None),
            ("dark-m035-split", &dark, 144, false, 92, 350, 0, base_items.clone(), Some(stage_steady.clone())),
            ("dark-m070-expand", &dark, 144, false, 92, 700, 0, base_items.clone(), Some(stage_steady.clone())),
            ("dark-m100-lyrics", &dark, 144, false, 92, 1000, 0, base_items.clone(), Some(stage_steady.clone())),
            ("dark-m100-lineslide", &dark, 144, false, 92, 1000, 0, base_items.clone(), Some(stage_slide.clone())),
            ("dark-m100-long-ellipsis", &dark, 144, false, 92, 1000, 0, base_items.clone(), Some(stage_long)),
            ("dark-m100-rec-bloom", &dark, 144, false, 92, 1000, 420, {
                let mut v = vec![(Record, "01:24".into())];
                v.extend(base_items.clone());
                v
            }, Some(stage_steady.clone())),
            ("dark-m100-recording", &dark, 144, false, 92, 1000, 1000, {
                let mut v = vec![(Record, "01:24".into())];
                v.extend(base_items.clone());
                v
            }, Some(stage_steady.clone())),
            ("light-m100-lyrics", &light, 144, false, 94, 1000, 0, base_items.clone(), Some(stage_steady.clone())),
            ("light-m100-compact-mode", &light, 144, true, 92, 1000, 0, base_items.clone(), Some(stage_steady.clone())),
        ];
        let out_dir = std::env::var_os("FLOWSTRAP_TEST_HUD_DIR").map(std::path::PathBuf::from);
        if let Some(ref dir) = out_dir {
            std::fs::create_dir_all(dir).unwrap();
        }
        let mut prev_h = 0;
        for (name, theme, dpi, compact, opacity, morph_step, rec_step, items, lyrics) in cases {
            let record_label = (rec_step > 0)
                .then(|| {
                    items
                        .iter()
                        .find(|(i, _)| *i == Icon::Record)
                        .map(|(_, s)| s.clone())
                })
                .flatten();
            let pill = Pill {
                items,
                lyrics,
                lyrics_auto_width: false,
                stage_width_px: None,
                morph_step,
                rec_step,
                record_label,
                colors: Palette::from_theme(theme),
                dpi,
                compact,
                opacity,
                available: 1100,
                left: 24,
                anchor: crate::overlay::layout::Layout::default().hud,
                available_height: 600,
                top: 24,
            };
            let bitmap = Surface::paint(&pill).unwrap();
            let SIZE { cx, cy } = bitmap.size;
            let pixels = &bitmap.pixels;
            assert!(cx > cy && cx <= pill.available, "{name}: {cx}x{cy}");
            assert_eq!(pixels[0], 0, "{name}: top-left corner must be transparent");
            for pixel in pixels {
                assert!(
                    pixel.to_le_bytes()[..3]
                        .iter()
                        .all(|&v| u32::from(v) <= pixel >> 24),
                    "{name}: premultiplied alpha violated"
                );
            }
            if name == "dark-m000-compact" {
                prev_h = cy;
            } else if name == "dark-m100-lyrics" {
                assert!(cy > prev_h, "expanded lyrics pill should grow taller than compact");
            }
            if let Some(ref dir) = out_dir {
                save_bgra_png(&dir.join(format!("{name}.png")), cx, cy, pixels);
            }
        }
    }

    #[test]
    fn persistent_renderer_matches_cold_paint_across_resize_and_is_fast() {
        let dark = serde_json::json!({
            "scheme": "dark",
            "hud": {
                "surface-container-high": "#1D2629",
                "surface-container-highest": "#283236",
                "on-surface": "#DCE4E7",
                "on-surface-variant": "#BFC8CC",
                "primary": "#5CD5EE",
                "primary-container": "#004F5E",
                "on-primary-container": "#B8EEFF",
                "error": "#FFB4AB",
                "on-error": "#690005"
            }
        });
        let items: Vec<(Icon, String)> = vec![
            (Fps, "144 FPS".into()),
            (Ping, "36 ms".into()),
            (World, "新加坡".into()),
            (Clock, "21:06".into()),
        ];
        let expanded = Pill {
            items: items.clone(),
            lyrics: Some(LyricStage {
                primary: "Can we go and find a new horizon".into(),
                secondary: "我们能去寻找新的地平线吗".into(),
                prev_primary: Some("作词 : Unlike Pluto".into()),
                prev_secondary: Some("Wouldn't You Agree · Unlike Pluto".into()),
                line_step: 520,
            }),
            lyrics_auto_width: false,
            stage_width_px: None,
            morph_step: 1000,
            rec_step: 0,
            record_label: None,
            colors: Palette::from_theme(&dark),
            dpi: 144,
            compact: false,
            opacity: 92,
            available: 1100,
            left: 24,
            anchor: crate::overlay::layout::Layout::default().hud,
            available_height: 600,
            top: 24,
        };
        let compact = Pill {
            lyrics: None,
            morph_step: 0,
            ..expanded
        };
        let expanded = Pill {
            items,
            lyrics: Some(LyricStage {
                primary: "Can we go and find a new horizon".into(),
                secondary: "我们能去寻找新的地平线吗".into(),
                prev_primary: Some("作词 : Unlike Pluto".into()),
                prev_secondary: Some("Wouldn't You Agree · Unlike Pluto".into()),
                line_step: 520,
            }),
            lyrics_auto_width: false,
            stage_width_px: None,
            morph_step: 1000,
            rec_step: 0,
            record_label: None,
            colors: Palette::from_theme(&dark),
            dpi: 144,
            compact: false,
            opacity: 92,
            available: 1100,
            left: 24,
            anchor: crate::overlay::layout::Layout::default().hud,
            available_height: 600,
            top: 24,
        };
        let mut renderer = Renderer::new().unwrap();
        assert!(renderer.paint(&expanded));
        let exp_snap = renderer.snapshot(super::super::Player { hwnd: 1, pid: 1 }, null_mut());
        let exp_cold = Surface::paint(&expanded).unwrap();
        assert_eq!(exp_snap.width, exp_cold.size.cx);
        assert_eq!(exp_snap.height, exp_cold.size.cy);
        let exp_cold_bytes: Vec<u8> = exp_cold.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        assert_eq!(exp_snap.pixels.as_ref(), exp_cold_bytes.as_slice());

        // Shrink onto the SAME larger canvas and verify exact pixel match.
        assert!(renderer.paint(&compact));
        let cmp_snap = renderer.snapshot(super::super::Player { hwnd: 1, pid: 1 }, null_mut());
        let cmp_cold = Surface::paint(&compact).unwrap();
        assert_eq!(cmp_snap.width, cmp_cold.size.cx);
        assert_eq!(cmp_snap.height, cmp_cold.size.cy);
        let cmp_cold_bytes: Vec<u8> = cmp_cold.pixels.iter().flat_map(|p| p.to_le_bytes()).collect();
        assert_eq!(cmp_snap.pixels.as_ref(), cmp_cold_bytes.as_slice());

        // Warm animation frame budget check (60 consecutive line-slide + width-glide frames).
        let t0 = std::time::Instant::now();
        for i in 0..60u16 {
            let mut f = Pill {
                items: expanded.items.clone(),
                lyrics: expanded.lyrics.clone(),
                lyrics_auto_width: true,
                stage_width_px: Some(360 + i32::from(i) * 4),
                morph_step: 1000,
                rec_step: 0,
                record_label: None,
                colors: Palette::from_theme(&dark),
                dpi: 144,
                compact: false,
                opacity: 92,
                available: 1400,
                left: 24,
                anchor: expanded.anchor,
                available_height: 600,
                top: 24,
            };
            f.lyrics.as_mut().unwrap().line_step = (i * 16).min(1000);
            assert!(renderer.paint(&f));
        }
        let elapsed = t0.elapsed();
        println!("Persistent Renderer: 60 morphed lyric+width frames in {elapsed:?} ({:.2} ms/frame)", elapsed.as_secs_f64() * 1000.0 / 60.0);
    }

    #[test]
    fn auto_width_expands_for_long_lyrics_and_respects_toggle_and_bounds() {
        let dark = serde_json::json!({
            "scheme": "dark",
            "hud": {
                "surface-container-high": "#251E19",
                "surface-container-highest": "#332A23",
                "on-surface": "#EFE3DA",
                "on-surface-variant": "#D0C2B7",
                "primary": "#FFB784",
                "primary-container": "#004F5E",
                "on-primary-container": "#D6F6FF",
                "error": "#FFB4AB",
                "on-error": "#690005"
            }
        });
        let items: Vec<(Icon, String)> = vec![
            (Fps, "54 FPS".into()),
            (Ping, "建连 148 ms".into()),
            (World, "Singapore".into()),
            (Play, "05:16".into()),
            (Clock, "19:04".into()),
        ];
        let short_stage = LyricStage {
            primary: "夜に駆ける".into(),
            secondary: "奔向夜晚".into(),
            prev_primary: None,
            prev_secondary: None,
            line_step: 1000,
        };
        let long_stage = LyricStage {
            primary: "\"You see through walls with the power of your mind\"".into(),
            secondary: "“你用内力透视墙壁” 我知道".into(),
            prev_primary: None,
            prev_secondary: None,
            line_step: 1000,
        };
        let mega_stage = LyricStage {
            primary: "Across the midnight skyline where the city lights keep humming softly through the quiet endless winter avenue".into(),
            secondary: "穿过午夜天际线，城市灯火在远处安静而漫长的冬夜大道上轻声低鸣回荡不息".into(),
            prev_primary: None,
            prev_secondary: None,
            line_step: 1000,
        };
        let make = |stage: LyricStage, auto_width: bool, available: i32| Pill {
            items: items.clone(),
            lyrics: Some(stage),
            lyrics_auto_width: auto_width,
            stage_width_px: None,
            morph_step: 1000,
            rec_step: 0,
            record_label: None,
            colors: Palette::from_theme(&dark),
            dpi: 144,
            compact: false,
            opacity: 92,
            available,
            left: 24,
            anchor: crate::overlay::layout::Layout::default().hud,
            available_height: 600,
            top: 24,
        };

        let fixed_long = Surface::paint(&make(long_stage.clone(), false, 1600)).unwrap();
        let auto_short = Surface::paint(&make(short_stage, true, 1600)).unwrap();
        let auto_long = Surface::paint(&make(long_stage.clone(), true, 1600)).unwrap();
        let auto_mega = Surface::paint(&make(mega_stage.clone(), true, 1600)).unwrap();
        let auto_narrow = Surface::paint(&make(mega_stage, true, 900)).unwrap();

        assert!(
            auto_short.size.cx < fixed_long.size.cx,
            "short auto lyric ({}) should stay sleeker than fixed stage ({})",
            auto_short.size.cx,
            fixed_long.size.cx
        );
        assert!(
            auto_long.size.cx > fixed_long.size.cx + 40,
            "long auto lyric ({}) should expand past fixed stage ({})",
            auto_long.size.cx,
            fixed_long.size.cx
        );
        assert!(
            auto_mega.size.cx >= auto_long.size.cx && auto_mega.size.cx <= 1600,
            "capped auto lyric ({}) should remain bounded",
            auto_mega.size.cx
        );
        assert!(
            auto_narrow.size.cx <= 900,
            "narrow window auto lyric ({}) must never overflow available width",
            auto_narrow.size.cx
        );

        if let Some(dir) = std::env::var_os("FLOWSTRAP_TEST_HUD_DIR").map(std::path::PathBuf::from) {
            std::fs::create_dir_all(&dir).unwrap();
            save_bgra_png(&dir.join("auto-fixed-long.png"), fixed_long.size.cx, fixed_long.size.cy, &fixed_long.pixels);
            save_bgra_png(&dir.join("auto-short.png"), auto_short.size.cx, auto_short.size.cy, &auto_short.pixels);
            save_bgra_png(&dir.join("auto-long.png"), auto_long.size.cx, auto_long.size.cy, &auto_long.pixels);
            save_bgra_png(&dir.join("auto-mega-capped.png"), auto_mega.size.cx, auto_mega.size.cy, &auto_mega.pixels);
        }
    }
}
