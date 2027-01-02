//! A content-sized native status pill. It has no input surface, WebView or
//! hotkey affordance. FPS sampling can run before the first visible reading.
//! When system media playback is active and lyrics are enabled, the pill
//! smoothly splits and expands via an M3E spring to show synced lyrics in the
//! center while repackaging telemetry into compact flanking badges.
mod dxgi;
mod frames;
pub(crate) use dxgi::stop_trace;
mod surface;
use super::{
    capture::Status,
    layout::Position,
    lock,
    lyrics::LyricView,
    native::{self, Player},
    AppHandle, Manager, Overlay, Preferences, Room,
};
use chrono::Local;
use std::{
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use surface::{Palette, Renderer};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Dwm::DwmFlush,
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
};

const ANIM_FRAME_MS: u32 = 16;
const LINE_TRANSITION_MS: f32 = 260.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Icon {
    Record,
    Replay,
    Saved,
    Screen,
    World,
    Fps,
    Ping,
    Clock,
    Play,
    Music,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LyricStage {
    pub primary: String,
    pub secondary: String,
    pub prev_primary: Option<String>,
    pub prev_secondary: Option<String>,
    /// 0..=1000 quantized progress of lyric line vertical cross-slide.
    pub line_step: u16,
}

#[derive(PartialEq, Eq)]
struct Pill {
    items: Vec<(Icon, String)>,
    lyrics: Option<LyricStage>,
    lyrics_auto_width: bool,
    /// Animated physical pixel width for the center lyrics stage when expanded
    /// (`None` resolves directly to the settled target width).
    stage_width_px: Option<i32>,
    /// 0..=1100 quantized M3E morph value (0 = compact single-row, 1000 = expanded
    /// lyrics mode, >1000 = gentle expressive spring overshoot).
    morph_step: u16,
    /// 0..=1100 quantized recording capsule bloom progress (0 = hidden, 1000 = visible).
    rec_step: u16,
    /// Active or folding-out recording timer label while `rec_step > 0`.
    record_label: Option<String>,
    colors: Palette,
    opacity: u8,
    compact: bool,
    dpi: u32,
    anchor: Position,
    left: i32,
    available_height: i32,
    top: i32,
    available: i32,
}

#[derive(Clone, Debug, Default)]
struct Spring {
    value: f32,
    velocity: f32,
    target: f32,
    last: Option<Instant>,
}

impl Spring {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn step_tuned(
        &mut self,
        target: f32,
        now: Instant,
        animated: bool,
        stiffness: f32,
        damping: f32,
    ) -> (f32, bool) {
        if !animated {
            self.value = target;
            self.velocity = 0.0;
            self.target = target;
            self.last = None;
            return (target, false);
        }
        self.target = target;
        if (self.target - self.value).abs() < 0.002 && self.velocity.abs() < 0.005 {
            self.value = self.target;
            self.velocity = 0.0;
            self.last = None;
            return (self.value, false);
        }
        let dt = self
            .last
            .map(|l| now.saturating_duration_since(l).as_secs_f32().min(0.05))
            .unwrap_or(1.0 / 60.0);
        let mut remaining = dt.max(0.001);
        while remaining > 0.0 {
            let h = remaining.min(0.008);
            let accel = stiffness * (self.target - self.value) - damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            if self.value < 0.0 {
                self.value = 0.0;
                if self.velocity < 0.0 {
                    self.velocity = 0.0;
                }
            }
            remaining -= h;
        }
        if (self.target - self.value).abs() < 0.002 && self.velocity.abs() < 0.005 {
            self.value = self.target;
            self.velocity = 0.0;
            self.last = None;
            (self.value, false)
        } else {
            self.last = Some(now);
            (self.value, true)
        }
    }

    fn step(&mut self, target: f32, now: Instant, animated: bool, expressive: bool) -> (f32, bool) {
        let (stiffness, damping) = match (target > 0.5, expressive) {
            (true, true) => (270.0_f32, 23.5_f32),
            (false, true) => (330.0_f32, 29.5_f32),
            (_, false) => (360.0_f32, 38.0_f32),
        };
        self.step_tuned(target, now, animated, stiffness, damping)
    }

    fn step_badge(&mut self, target: f32, now: Instant, animated: bool, expressive: bool) -> (f32, bool) {
        let (stiffness, damping) = match (target > 0.5, expressive) {
            (true, true) => (310.0_f32, 25.5_f32),
            (false, true) => (360.0_f32, 32.0_f32),
            (_, false) => (380.0_f32, 39.0_f32),
        };
        self.step_tuned(target, now, animated, stiffness, damping)
    }

    fn step_width(&mut self, target: f32, now: Instant, animated: bool, expressive: bool) -> (f32, bool) {
        if !animated || self.value <= 0.0 {
            self.value = target;
            self.velocity = 0.0;
            self.target = target;
            self.last = None;
            return (target, false);
        }
        self.target = target;
        if (self.target - self.value).abs() < 0.35 && self.velocity.abs() < 1.5 {
            self.value = self.target;
            self.velocity = 0.0;
            self.last = None;
            return (self.value, false);
        }
        let (stiffness, damping) = if expressive {
            (220.0_f32, 26.5_f32)
        } else {
            (320.0_f32, 36.0_f32)
        };
        let dt = self
            .last
            .map(|l| now.saturating_duration_since(l).as_secs_f32().min(0.05))
            .unwrap_or(1.0 / 60.0);
        let mut remaining = dt.max(0.001);
        while remaining > 0.0 {
            let h = remaining.min(0.008);
            let accel = stiffness * (self.target - self.value) - damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
            if self.value < 1.0 {
                self.value = 1.0;
                if self.velocity < 0.0 {
                    self.velocity = 0.0;
                }
            }
            remaining -= h;
        }
        if (self.target - self.value).abs() < 0.35 && self.velocity.abs() < 1.5 {
            self.value = self.target;
            self.velocity = 0.0;
            self.last = None;
            (self.value, false)
        } else {
            self.last = Some(now);
            (self.value, true)
        }
    }
}

#[derive(Default)]
struct LyricMotion {
    morph: Spring,
    rec: Spring,
    stage_w: Spring,
    stage_scale: Option<(u32, bool)>,
    last_record_label: Option<String>,
    shown: Option<LyricView>,
    prev_primary: Option<String>,
    prev_secondary: Option<String>,
    line_started: Option<Instant>,
}

struct MotionFrame {
    lyrics: Option<LyricStage>,
    morph_step: u16,
    rec_step: u16,
    record_label: Option<String>,
    animating: bool,
    next_wake: Option<u64>,
}

impl LyricMotion {
    fn reset(&mut self) {
        self.morph.reset();
        self.rec.reset();
        self.stage_w.reset();
        self.stage_scale = None;
        self.last_record_label = None;
        self.shown = None;
        self.prev_primary = None;
        self.prev_secondary = None;
        self.line_started = None;
    }

    fn advance_stage_width(
        &mut self,
        target_px: Option<f32>,
        scale_key: (u32, bool),
        now: Instant,
        animated: bool,
        expressive: bool,
    ) -> (Option<i32>, bool) {
        let Some(target) = target_px else {
            self.stage_w.reset();
            self.stage_scale = None;
            return (None, false);
        };
        if self.stage_scale != Some(scale_key) {
            self.stage_w.reset();
            self.stage_scale = Some(scale_key);
        }
        let (val, moving) = self.stage_w.step_width(target, now, animated, expressive);
        (Some(val.round() as i32), moving)
    }

    fn advance(
        &mut self,
        incoming: Option<LyricView>,
        incoming_record: Option<String>,
        now: Instant,
        animated: bool,
        expressive: bool,
    ) -> MotionFrame {
        let target = if incoming.is_some() { 1.0 } else { 0.0 };
        let next_wake = incoming.as_ref().and_then(|v| v.next_change_ms);
        if let Some(view) = incoming {
            let changed_line = self.shown.as_ref().is_some_and(|old| {
                old.line_id != view.line_id
                    && (old.primary != view.primary || old.secondary != view.secondary)
            });
            if changed_line && animated && self.morph.value > 0.35 {
                if let Some(old) = self.shown.as_ref() {
                    self.prev_primary = Some(old.primary.clone());
                    self.prev_secondary = Some(old.secondary.clone());
                    self.line_started = Some(now);
                }
            } else if !animated {
                self.prev_primary = None;
                self.prev_secondary = None;
                self.line_started = None;
            }
            self.shown = Some(view);
        }

        let rec_target = if incoming_record.is_some() { 1.0 } else { 0.0 };
        if let Some(label) = incoming_record {
            self.last_record_label = Some(label);
        }
        let (rec_val, rec_moving) = self.rec.step_badge(rec_target, now, animated, expressive);
        let rec_step = (rec_val.clamp(0.0, 1.08) * 1000.0).round() as u16;
        if rec_step == 0 && rec_target == 0.0 {
            self.last_record_label = None;
        }
        let record_label = (rec_step > 0)
            .then(|| self.last_record_label.clone())
            .flatten();

        let (morph_val, morph_moving) = self.morph.step(target, now, animated, expressive);
        let morph_step = (morph_val.clamp(0.0, 1.1) * 1000.0).round() as u16;
        if morph_step == 0 && target == 0.0 {
            self.shown = None;
            self.prev_primary = None;
            self.prev_secondary = None;
            self.line_started = None;
            return MotionFrame {
                lyrics: None,
                morph_step: 0,
                rec_step,
                record_label,
                animating: rec_moving,
                next_wake: None,
            };
        }

        let (line_step, line_moving) = if let Some(started) = self.line_started {
            let elapsed_ms = now.saturating_duration_since(started).as_secs_f32() * 1000.0;
            if elapsed_ms >= LINE_TRANSITION_MS {
                self.prev_primary = None;
                self.prev_secondary = None;
                self.line_started = None;
                (1000u16, false)
            } else {
                let p = (elapsed_ms / LINE_TRANSITION_MS).clamp(0.0, 1.0);
                ((p * 1000.0).round() as u16, true)
            }
        } else {
            (1000u16, false)
        };

        let lyrics = self.shown.as_ref().map(|v| LyricStage {
            primary: v.primary.clone(),
            secondary: v.secondary.clone(),
            prev_primary: self.prev_primary.clone(),
            prev_secondary: self.prev_secondary.clone(),
            line_step,
        });
        MotionFrame {
            lyrics,
            morph_step,
            rec_step,
            record_label,
            animating: morph_moving || line_moving || rec_moving,
            next_wake,
        }
    }
}

fn duration(seconds: u64) -> String {
    let (m, s) = (seconds / 60, seconds % 60);
    if m >= 60 {
        format!("{}:{:02}:{s:02}", m / 60, m % 60)
    } else {
        format!("{m:02}:{s:02}")
    }
}

fn items(
    status: &Status,
    room: Option<&Room>,
    prefs: &Preferences,
    now: chrono::DateTime<Local>,
    presented_fps: Option<u16>,
) -> Vec<(Icon, String)> {
    use Icon::*;
    let mut items = Vec::new();
    let capture = prefs.hud && prefs.hud_capture;
    if capture && status.recording {
        items.push((
            Record,
            status
                .started
                .map(|t| duration(t.elapsed().as_secs()))
                .unwrap_or_else(|| "准备录制".into()),
        ));
    }
    // The explicit display-capture privacy warning is not a cosmetic HUD setting.
    if status.monitor && (status.recording || status.replay) {
        items.push((Screen, "屏幕采集".into()));
    }
    if !prefs.hud {
        return items;
    }
    // Reserve room for live readings before optional labels on narrow windows.
    if prefs.hud_performance {
        let (fps, ping) = room
            .map(|r| r.metrics.values(now.timestamp_millis()))
            .unwrap_or_default();
        if let Some(fps) = presented_fps.or(fps) {
            items.push((Fps, format!("{fps} FPS")));
        }
        if let Some(ping) = ping {
            items.push((Ping, format!("{ping} ms")));
        } else if let Some(ms) = room.and_then(|r| r.metrics.connect_ms) {
            // A relay may drop ICMP entirely. Label this one-off value so
            // it cannot be mistaken for a frozen real-time Ping reading.
            items.push((Ping, format!("建连 {ms} ms")));
        }
    }
    if capture {
        if status.highlight.is_some_and(|t| t.elapsed().as_secs() < 3) {
            items.push((Saved, "回放已保存".into()));
        } else if status.replay && !status.pending && status.seconds > 0 {
            items.push((
                Replay,
                if status.saving {
                    "保存中"
                } else {
                    "回放就绪"
                }
                .into(),
            ));
        }
    }
    if let Some(room) = room {
        if prefs.hud_region {
            let region = room.region.trim();
            if !region.is_empty() {
                let mut short: String = region
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(22)
                    .collect();
                if region.chars().count() > 22 {
                    short.push('…');
                }
                items.push((World, short));
            }
            if room.started > 0 && room.started <= now.timestamp() {
                items.push((Play, duration((now.timestamp() - room.started) as u64)));
            }
        }
    }
    if prefs.hud_clock {
        items.push((Clock, now.format("%H:%M").to_string()));
    }
    items
}

#[derive(Default)]
pub(super) struct Hud {
    hwnd: HWND,
    tick: usize,
    anim_tick: usize,
    lyric_wake: usize,
    lyric_wake_due: Option<Instant>,
    vsync: Option<Arc<AtomicBool>>,
    vsync_gen: usize,
    vsync_pending: Arc<AtomicBool>,
    capture_share: Option<bool>,
    renderer: Option<Renderer>,
    last: Option<Pill>,
    frames: frames::Frames,
    motion: LyricMotion,
}

impl Hud {
    pub fn bounds(&self) -> Option<RECT> {
        let mut r = RECT::default();
        (!self.hwnd.is_null() && unsafe { GetWindowRect(self.hwnd, &mut r) } != 0).then_some(r)
    }
    pub fn timer(&self, id: usize) -> bool {
        id != 0 && (id == self.tick || id == self.anim_tick || id == self.lyric_wake)
    }
    pub fn vsync_matches(&self, gen: usize) -> bool {
        self.vsync.is_some() && gen == self.vsync_gen
    }
    fn stop_vsync(&mut self) {
        if let Some(active) = self.vsync.take() {
            active.store(false, Ordering::Release);
        }
        self.vsync_pending.store(false, Ordering::Release);
    }
    fn start_vsync(&mut self, app: &AppHandle) -> bool {
        if self.vsync.is_some() {
            return true;
        }
        let thread = app.state::<Overlay>().thread.load(Ordering::Acquire);
        if thread == 0 {
            return false;
        }
        self.vsync_gen = self.vsync_gen.wrapping_add(1);
        let gen = self.vsync_gen;
        let active = Arc::new(AtomicBool::new(true));
        let pending = Arc::clone(&self.vsync_pending);
        pending.store(false, Ordering::Release);
        self.vsync = Some(Arc::clone(&active));
        std::thread::spawn(move || unsafe {
            while active.load(Ordering::Acquire) {
                let start = Instant::now();
                let hr = DwmFlush();
                if hr < 0 || start.elapsed() < Duration::from_millis(1) {
                    std::thread::sleep(Duration::from_millis(4));
                }
                if !active.load(Ordering::Acquire) {
                    break;
                }
                if pending.swap(true, Ordering::AcqRel) {
                    continue;
                }
                if PostThreadMessageW(thread, native::HUD_TICK, gen, 0) == 0 {
                    pending.store(false, Ordering::Release);
                    break;
                }
            }
        });
        true
    }
    fn dismiss(&mut self) {
        self.schedule(false);
        self.schedule_anim_timer(false);
        self.stop_vsync();
        self.clear_lyric_wake();
        self.motion.reset();
        self.hide();
        self.frames = frames::Frames::default();
    }
    fn schedule(&mut self, timed: bool) {
        unsafe {
            if timed && self.tick == 0 {
                self.tick = SetTimer(null_mut(), 0, 1000, None);
            } else if !timed && self.tick != 0 {
                KillTimer(null_mut(), self.tick);
                self.tick = 0;
            }
        }
    }
    fn schedule_anim_timer(&mut self, active: bool) {
        unsafe {
            if active && self.anim_tick == 0 {
                self.anim_tick = SetTimer(null_mut(), 0, ANIM_FRAME_MS, None);
            } else if !active && self.anim_tick != 0 {
                KillTimer(null_mut(), self.anim_tick);
                self.anim_tick = 0;
            }
        }
    }
    fn schedule_anim(&mut self, app: &AppHandle, active: bool) {
        if active {
            if self.start_vsync(app) {
                self.schedule_anim_timer(false);
            } else {
                self.schedule_anim_timer(true);
            }
        } else {
            self.stop_vsync();
            self.schedule_anim_timer(false);
        }
    }
    fn clear_lyric_wake(&mut self) {
        unsafe {
            if self.lyric_wake != 0 {
                KillTimer(null_mut(), self.lyric_wake);
                self.lyric_wake = 0;
            }
        }
        self.lyric_wake_due = None;
    }
    fn schedule_lyric_wake(&mut self, now: Instant, wait_ms: Option<u64>) {
        let Some(ms) = wait_ms else {
            self.clear_lyric_wake();
            return;
        };
        let clamped = ms.clamp(24, 980);
        let desired_due = now + Duration::from_millis(clamped);
        if let Some(existing) = self.lyric_wake_due {
            let diff = if existing > desired_due {
                existing.duration_since(desired_due)
            } else {
                desired_due.duration_since(existing)
            };
            if self.lyric_wake != 0 && existing > now && diff < Duration::from_millis(35) {
                return;
            }
        }
        self.clear_lyric_wake();
        unsafe {
            self.lyric_wake = SetTimer(null_mut(), 0, clamped as u32, None);
        }
        if self.lyric_wake != 0 {
            self.lyric_wake_due = Some(desired_due);
        }
    }
    fn hide(&mut self) {
        unsafe {
            self.last = None;
            self.capture_share = None;
            if let Some(r) = self.renderer.as_mut() {
                r.release_canvas();
            }
            if !self.hwnd.is_null() {
                DestroyWindow(std::mem::replace(&mut self.hwnd, null_mut()));
            }
        }
    }
    fn create(&mut self) -> bool {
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
            self.capture_share = None;
            true
        }
    }
    pub fn update(&mut self, app: &AppHandle, player: Option<Player>) {
        self.paint(app, player, false);
        if self.last.is_none() {
            lock(&app.state::<Overlay>().capture.pill).take();
        }
    }
    pub fn update_anim(&mut self, app: &AppHandle, player: Option<Player>) {
        self.vsync_pending.store(false, Ordering::Release);
        self.paint(app, player, true);
        if self.last.is_none() {
            lock(&app.state::<Overlay>().capture.pill).take();
        }
    }
    fn paint(&mut self, app: &AppHandle, player: Option<Player>, fast_anim: bool) {
        let in_game = |p: &Player| {
            let fg = unsafe { GetForegroundWindow() };
            p.window() == fg || native::chat::is_reply(app, *p, fg)
        };
        let Some(p) = player.filter(in_game) else {
            return self.dismiss();
        };
        let Some(r) = p.client_rect() else {
            return self.dismiss();
        };
        let state = app.state::<Overlay>();
        let status = state.capture.status_for(Some(p));
        let settings = lock(&state.settings).clone();
        let still_valid = if fast_anim {
            unsafe { IsWindow(p.window()) != 0 }
        } else {
            p.valid()
        };
        if !settings.prefs.enabled || !still_valid {
            return self.dismiss();
        }
        let colors = Palette::from_theme(&settings.theme);
        let performance = settings.prefs.hud && settings.prefs.hud_performance;
        let fps = if performance {
            self.frames.sample(p)
        } else {
            self.frames = frames::Frames::default();
            None
        };
        let parts = {
            let room = lock(&state.room);
            items(
                &status,
                room.as_ref()
                    .filter(|r| settings.tracking && r.pid == p.pid),
                &settings.prefs,
                Local::now(),
                fps,
            )
        };
        let now = Instant::now();
        let incoming_lyric = if settings.prefs.hud && settings.prefs.hud_lyrics {
            state.lyrics.snapshot(
                now,
                settings.prefs.hud_lyrics_translation,
                settings.prefs.hud_lyrics_offset_ms,
            )
        } else {
            None
        };
        let incoming_record = parts
            .iter()
            .find(|(icon, _)| *icon == Icon::Record)
            .map(|(_, label)| label.clone());
        let animated = native::slide::enabled();
        let expressive = settings.theme["expressiveMotion"].as_bool().unwrap_or(true);
        let motion = self.motion.advance(
            incoming_lyric,
            incoming_record,
            now,
            animated,
            expressive,
        );

        let dpi = unsafe { GetDpiForWindow(p.window()) }.max(96);
        let inset = dpi as i32 / 6;
        let available = r.right - r.left - 2 * inset;
        if available < 5 * inset || r.bottom - r.top < 5 * inset {
            return self.dismiss();
        }
        let target_stage_w = if let Some(ref stage) = motion.lyrics {
            if self.renderer.is_none() {
                self.renderer = Renderer::new();
            }
            self.renderer.as_mut().and_then(|renderer| {
                renderer.lyric_stage_width_target(
                    dpi,
                    settings.prefs.hud_compact,
                    available,
                    &parts,
                    motion.record_label.as_deref(),
                    motion.rec_step,
                    stage,
                    settings.prefs.hud_lyrics_auto_width,
                )
            })
        } else {
            None
        };
        let (stage_width_px, width_moving) = self.motion.advance_stage_width(
            target_stage_w,
            (dpi, settings.prefs.hud_compact),
            now,
            animated,
            expressive,
        );
        let animating = motion.animating || width_moving;
        self.schedule(
            performance
                || motion.lyrics.is_some()
                || parts.iter().any(|(icon, _)| {
                    matches!(icon, Icon::Clock | Icon::Record | Icon::Saved | Icon::Play)
                }),
        );
        self.schedule_anim(app, animating);
        if !animating {
            self.schedule_lyric_wake(now, motion.next_wake);
        } else {
            self.clear_lyric_wake();
        }
        if parts.is_empty() && motion.lyrics.is_none() && motion.record_label.is_none() {
            return self.hide();
        }
        let pill = Pill {
            opacity: settings.prefs.hud_opacity,
            compact: settings.prefs.hud_compact,
            items: parts,
            lyrics: motion.lyrics,
            lyrics_auto_width: settings.prefs.hud_lyrics_auto_width,
            stage_width_px,
            morph_step: motion.morph_step,
            rec_step: motion.rec_step,
            record_label: motion.record_label,
            colors,
            dpi,
            anchor: lock(&state.layout).hud,
            left: r.left + inset,
            available_height: r.bottom - r.top - 2 * inset,
            top: r.top + inset,
            available,
        };
        if self.hwnd.is_null() && !self.create() {
            return;
        }
        let want_share = settings.prefs.third_party_overlay && !status.monitor;
        if self.capture_share != Some(want_share) {
            if native::public_capture(self.hwnd, want_share) {
                self.capture_share = Some(want_share);
            } else if self.last.is_none() {
                crate::toast(app, "无法设置状态胶囊的录制权限");
            }
        }
        let showcase = settings.prefs.showcase && status.showcase;
        if self.last.as_ref() == Some(&pill) {
            let mut cached = lock(&state.capture.pill);
            if !showcase {
                *cached = None;
                return;
            }
            if cached.as_ref().is_some_and(|c| c.player == p) {
                return;
            }
        }
        if self.renderer.is_none() {
            self.renderer = Renderer::new();
        }
        let painted = self
            .renderer
            .as_mut()
            .is_some_and(|renderer| renderer.paint(&pill));
        let painted = if painted {
            true
        } else {
            // Recreate D2D target once if display mode / device state reset.
            self.renderer = Renderer::new();
            self.renderer
                .as_mut()
                .is_some_and(|renderer| renderer.paint(&pill))
        };
        if !painted {
            return self.dismiss();
        }
        let still_present_valid = if fast_anim {
            unsafe { IsWindow(p.window()) != 0 }
        } else {
            p.valid()
        };
        let Some(renderer) = self.renderer.as_ref() else {
            return self.dismiss();
        };
        // Check foreground again immediately before presenting pixels.
        if !in_game(&p) || !still_present_valid || !renderer.present(self.hwnd, &pill) {
            return self.dismiss();
        }
        unsafe {
            if self.last.is_none() {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        *lock(&state.capture.pill) = showcase.then(|| renderer.snapshot(p, self.hwnd));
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
            let mut hud = Hud::default();
            hud.hwnd = hwnd;
            hud.dismiss();
            assert!(hud.hwnd.is_null());
            assert_eq!(IsWindow(hwnd), 0);
        }
    }

    #[test]
    fn spring_expands_with_expressive_overshoot_and_settles_cleanly() {
        let mut spring = Spring::default();
        let mut now = Instant::now();
        let mut max_val = 0.0_f32;
        let mut settled = false;
        for _ in 0..80 {
            now += Duration::from_millis(16);
            let (v, moving) = spring.step(1.0, now, true, true);
            max_val = max_val.max(v);
            if !moving {
                settled = true;
                break;
            }
        }
        assert!(settled, "expressive spring should settle well under 1.3s");
        assert!(
            max_val > 1.005 && max_val < 1.08,
            "expressive spring should have gentle overshoot: {max_val}"
        );
        assert!((spring.value - 1.0).abs() < 0.001);

        // Collapse back to 0 without going negative.
        let mut collapsed = false;
        for _ in 0..80 {
            now += Duration::from_millis(16);
            let (v, moving) = spring.step(0.0, now, true, true);
            assert!(v >= 0.0);
            if !moving {
                collapsed = true;
                break;
            }
        }
        assert!(collapsed);
        assert_eq!(spring.value, 0.0);
    }

    #[test]
    fn lyric_motion_triggers_line_cross_slide_and_holds_stage_while_collapsing() {
        let mut motion = LyricMotion::default();
        let mut now = Instant::now();
        let view_a = LyricView {
            track_key: "t|a|60".into(),
            line_id: 1,
            primary: "First line".into(),
            secondary: "第一句".into(),
            next_change_ms: Some(3000),
            synced: true,
        };
        // Snap immediately when animations are disabled.
        let frame = motion.advance(Some(view_a.clone()), None, now, false, true);
        assert_eq!(frame.morph_step, 1000);
        assert_eq!(frame.rec_step, 0);
        assert!(!frame.animating);
        assert_eq!(frame.next_wake, Some(3000));
        assert_eq!(frame.lyrics.unwrap().primary, "First line");

        // Starting recording while lyrics are expanded smoothly blooms rec_step.
        now += Duration::from_millis(16);
        let frame = motion.advance(Some(view_a.clone()), Some("00:01".into()), now, true, true);
        assert!(frame.animating);
        assert!(frame.rec_step > 0 && frame.rec_step < 1000);
        assert_eq!(frame.record_label.as_deref(), Some("00:01"));
        for _ in 0..40 {
            now += Duration::from_millis(16);
            motion.advance(Some(view_a.clone()), Some("00:02".into()), now, true, true);
        }
        // Stopping recording holds the last timer label while folding smoothly back to 0.
        now += Duration::from_millis(16);
        let frame = motion.advance(Some(view_a.clone()), None, now, true, true);
        assert!(frame.animating);
        assert!(frame.rec_step > 0 && frame.rec_step < 1000);
        assert_eq!(frame.record_label.as_deref(), Some("00:02"));
        for _ in 0..40 {
            now += Duration::from_millis(16);
            motion.advance(Some(view_a.clone()), None, now, true, true);
        }

        // Switch line with animations enabled -> captures prev_primary and runs transition.
        now += Duration::from_millis(100);
        let view_b = LyricView {
            line_id: 2,
            primary: "Second line".into(),
            secondary: "第二句".into(),
            ..view_a
        };
        let frame = motion.advance(Some(view_b.clone()), None, now, true, true);
        let stage = frame.lyrics.unwrap();
        assert!(frame.animating);
        assert_eq!(stage.prev_primary.as_deref(), Some("First line"));
        assert_eq!(stage.primary, "Second line");
        assert!(stage.line_step < 1000);

        // After transition completes, prev_primary clears.
        now += Duration::from_millis(300);
        let frame = motion.advance(Some(view_b), None, now, true, true);
        let stage = frame.lyrics.unwrap();
        assert!(!frame.animating);
        assert!(stage.prev_primary.is_none());
        assert_eq!(stage.line_step, 1000);

        // Stopping music holds `stage` visible while morphing down to 0.
        now += Duration::from_millis(16);
        let frame = motion.advance(None, None, now, true, true);
        assert!(frame.lyrics.is_some());
        assert!(frame.morph_step > 0 && frame.morph_step < 1000);
        assert!(frame.animating);
    }

    #[test]
    fn stage_width_spring_snaps_initial_and_glides_between_lyric_lengths() {
        let mut motion = LyricMotion::default();
        let mut now = Instant::now();
        // First expanded frame snaps straight to target width so the morph
        // expands cleanly in one motion instead of double-jumping.
        let (w0, moving0) = motion.advance_stage_width(Some(320.0), (144, false), now, true, true);
        assert_eq!(w0, Some(320));
        assert!(!moving0);

        // Switching to a wider lyric smoothly glides toward 540px.
        now += Duration::from_millis(16);
        let (w1, moving1) = motion.advance_stage_width(Some(540.0), (144, false), now, true, true);
        assert!(moving1);
        assert!(w1.unwrap() > 320 && w1.unwrap() < 540);
        let mut settled = false;
        for _ in 0..80 {
            now += Duration::from_millis(16);
            let (w, moving) = motion.advance_stage_width(Some(540.0), (144, false), now, true, true);
            if !moving {
                assert_eq!(w, Some(540));
                settled = true;
                break;
            }
        }
        assert!(settled, "stage width spring should settle smoothly");

        // Changing DPI / compact mode snaps cleanly without springing across scales.
        now += Duration::from_millis(16);
        let (w_dpi, moving_dpi) = motion.advance_stage_width(Some(360.0), (96, false), now, true, true);
        assert_eq!(w_dpi, Some(360));
        assert!(!moving_dpi);
    }

    #[test]
    fn combinations_are_live_and_never_invent_measurements() {
        use std::time::{Duration, Instant};
        use Icon::*;
        let mut prefs = Preferences {
            hud_clock: false,
            ..Default::default()
        };
        let now = Local::now();
        let mut status = Status::default();
        assert!(items(&status, None, &prefs, now, None).is_empty());
        assert_eq!(
            items(&status, None, &prefs, now, Some(144)),
            vec![(Fps, "144 FPS".into())]
        );
        let mut room = Room {
            pid: 5,
            title: "Game".into(),
            region: "东京".into(),
            place_id: "123".into(),
            job_id: String::new(),
            link: None,
            started: now.timestamp() - 84,
            metrics: Default::default(),
        };
        assert_eq!(
            items(&status, Some(&room), &prefs, now, None),
            vec![(World, "东京".into()), (Play, "01:24".into())]
        );
        room.metrics.connect_ms = Some(173);
        prefs.hud_region = false;
        assert_eq!(
            items(&status, Some(&room), &prefs, now, Some(144)),
            vec![(Fps, "144 FPS".into()), (Ping, "建连 173 ms".into())]
        );
        let stamp = now.to_rfc3339();
        assert!(room.metrics.observe(
            &format!("{stamp},0,6 [FLog::Stats] FPS: 119.9, Ping: 33 ms"),
            room.started,
            now.timestamp_millis()
        ));
        assert_eq!(
            items(&status, Some(&room), &prefs, now, None),
            vec![(Fps, "120 FPS".into()), (Ping, "33 ms".into())]
        );
        assert_eq!(
            items(
                &status,
                Some(&room),
                &prefs,
                now + chrono::Duration::seconds(6),
                None
            ),
            vec![(Ping, "建连 173 ms".into())]
        );
        prefs.hud_performance = false;
        assert!(items(&status, Some(&room), &prefs, now, None).is_empty());
        status.replay = true;
        status.seconds = 15;
        assert_eq!(
            items(&status, None, &prefs, now, None),
            vec![(Replay, "回放就绪".into())]
        );
        status.highlight = Some(Instant::now());
        assert_eq!(
            items(&status, None, &prefs, now, None),
            vec![(Saved, "回放已保存".into())]
        );
        status.highlight = Some(Instant::now() - Duration::from_secs(4));
        status.recording = true;
        status.started = Some(Instant::now() - Duration::from_secs(15));
        assert_eq!(
            items(&status, None, &prefs, now, None)[0],
            (Record, "00:15".into())
        );
        assert_eq!(duration(3603), "1:00:03");
        prefs.hud_capture = false;
        prefs.hud_region = false;
        prefs.hud_clock = true;
        assert_eq!(
            items(&status, Some(&room), &prefs, now, None),
            vec![(Clock, now.format("%H:%M").to_string())]
        );
        prefs.hud = false;
        assert!(items(&status, None, &prefs, now, None).is_empty());
        status.monitor = true;
        assert_eq!(items(&status, None, &prefs, now, None)[0].0, Screen);
    }
}
