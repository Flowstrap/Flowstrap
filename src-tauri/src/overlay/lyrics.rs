//! Zero-injection Windows SMTC lyrics engine: reads system media sessions via
//! WinRT, interpolates playback position locally between updates, fetches
//! synced & bilingual lyrics from public APIs (LRCLIB + NetEase fallback), and
//! caches results atomically on disk.
use super::{lock, native};
use chrono::Utc;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

const FILETIME_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
const PAUSE_GRACE_MS: u64 = 1_500;
const POLL_ACTIVE_MS: u64 = 200;
const POLL_BACKGROUND_MS: u64 = 500;
const CACHE_VERSION: u8 = 2;
const MAX_HTTP_BYTES: u64 = 256 * 1024;
const MAX_CACHE_FILE_BYTES: u64 = 256 * 1024;
const MAX_CACHE_ENTRIES: usize = 400;
const HIT_TTL_SECS: i64 = 90 * 24 * 3600;
const MISS_TTL_SECS: i64 = 15 * 60;
const MAX_OFFSET_MS: i32 = 5_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LyricLine {
    pub time_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct CachedLyrics {
    version: u8,
    fetched_at: i64,
    source: String,
    instrumental: bool,
    #[serde(default)]
    duration_ms: u64,
    lines: Vec<LyricLine>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LyricView {
    pub track_key: String,
    pub line_id: u64,
    pub primary: String,
    pub secondary: String,
    pub next_change_ms: Option<u64>,
    pub synced: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct MediaTrack {
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    app_id: String,
    browser_like: bool,
}

impl MediaTrack {
    fn key(&self) -> String {
        let (title, artist) = normalize_track_query(&self.title, &self.artist);
        let bucket = (self.duration_ms + 1_500) / 3_000;
        format!("{}|{}|{}", title.to_lowercase(), artist.to_lowercase(), bucket)
    }
    fn display_meta(&self) -> String {
        let title = self.title.trim();
        let artist = self.artist.trim();
        match (title.is_empty(), artist.is_empty()) {
            (false, false) => format!("{title} · {artist}"),
            (false, true) => title.to_owned(),
            (true, false) => artist.to_owned(),
            (true, true) => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LyricsLoad {
    Loading,
    Ready(CachedLyrics),
}

#[derive(Clone, Debug)]
struct PlaybackSnapshot {
    track: MediaTrack,
    track_key: String,
    track_hash: u64,
    playing: bool,
    paused_since: Option<Instant>,
    /// True when SMTC supplies real timeline coordinates; false for window-title
    /// fallback or players whose SMTC omits Position/LastUpdatedTime.
    has_timeline: bool,
    // Monotonic timeline anchor so steady playback never jitters on wall-clock drift.
    anchor_pos_ms: u64,
    anchor_at: Instant,
    // Raw SMTC markers used to detect genuine seeks / updates.
    last_raw_pos_ms: u64,
    last_updated_ticks: i64,
}

impl PlaybackSnapshot {
    fn position_ms(&self, now: Instant, offset_ms: i32) -> u64 {
        let base = if self.playing {
            let elapsed = now.saturating_duration_since(self.anchor_at).as_millis() as u64;
            let advanced = self.anchor_pos_ms.saturating_add(elapsed);
            if self.track.duration_ms > 0 {
                if !self.has_timeline
                    && self.track.duration_ms > 15_000
                    && advanced >= self.track.duration_ms.saturating_add(1_200)
                {
                    // Single-track repeat on a timeline-less player keeps the
                    // same window title past track duration; wrap cleanly.
                    advanced % self.track.duration_ms
                } else {
                    advanced.min(self.track.duration_ms.saturating_add(2_000))
                }
            } else {
                advanced
            }
        } else {
            self.anchor_pos_ms
        };
        let clamped_offset = offset_ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS) as i64;
        (base as i64 + clamped_offset).max(0) as u64
    }

    fn is_live(&self, now: Instant) -> bool {
        if self.playing {
            return true;
        }
        self.paused_since
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(PAUSE_GRACE_MS))
    }

    fn grace_remaining_ms(&self, now: Instant) -> Option<u64> {
        if self.playing {
            return None;
        }
        let paused = self.paused_since?;
        let elapsed = now.saturating_duration_since(paused).as_millis() as u64;
        (elapsed < PAUSE_GRACE_MS).then_some(PAUSE_GRACE_MS - elapsed)
    }
}

#[derive(Clone, Debug)]
struct RawSmtcSample {
    track: MediaTrack,
    playing: bool,
    paused: bool,
    raw_pos_ms: u64,
    last_updated_ticks: i64,
    now_filetime_ticks: i64,
}

fn update_playback_state(
    current: &mut Option<PlaybackSnapshot>,
    sample: Option<RawSmtcSample>,
    now: Instant,
    poll_compensation_ms: u64,
) -> (bool, Option<MediaTrack>) {
    let Some(sample) = sample else {
        let changed = current.take().is_some();
        return (changed, None);
    };
    if sample.track.title.trim().is_empty() {
        let changed = current.take().is_some();
        return (changed, None);
    }
    if !sample.playing && !sample.paused {
        let changed = current.take().is_some();
        return (changed, None);
    }
    let key = sample.track.key();
    let hash = stable_hash(&key);
    let smtc_pos = compute_smtc_position_ms(
        sample.raw_pos_ms,
        sample.last_updated_ticks,
        sample.now_filetime_ticks,
        sample.playing,
    );
    let has_timeline = smtc_pos.is_some();
    let same_track = current.as_ref().is_some_and(|c| c.track_key == key);
    if !same_track {
        if !sample.playing {
            // Do not pop open the overlay for a track that was already paused.
            let changed = current.take().is_some();
            return (changed, None);
        }
        // Some SMTC players update MediaProperties slightly before resetting
        // TimelineProperties for the new track. Ignore an unchanged timestamp
        // carried over from the previous song so we don't jump to its end.
        let prev_ticks = current.as_ref().map(|c| c.last_updated_ticks).unwrap_or(0);
        let stale_prev_timeline =
            sample.last_updated_ticks > 0 && sample.last_updated_ticks == prev_ticks;
        let anchor_pos_ms = if stale_prev_timeline {
            0
        } else {
            smtc_pos.unwrap_or(poll_compensation_ms)
        };
        *current = Some(PlaybackSnapshot {
            track: sample.track.clone(),
            track_key: key,
            track_hash: hash,
            playing: true,
            paused_since: None,
            has_timeline: has_timeline && !stale_prev_timeline,
            anchor_pos_ms,
            anchor_at: now,
            last_raw_pos_ms: sample.raw_pos_ms,
            last_updated_ticks: sample.last_updated_ticks,
        });
        return (true, Some(sample.track));
    }
    let snap = current.as_mut().unwrap();
    let mut changed = false;
    if snap.track.duration_ms == 0 && sample.track.duration_ms > 0 {
        snap.track.duration_ms = sample.track.duration_ms;
    }
    if has_timeline {
        snap.has_timeline = true;
    }
    if snap.playing != sample.playing {
        let current_pos = snap.position_ms(now, 0);
        snap.playing = sample.playing;
        snap.paused_since = (!sample.playing).then_some(now);
        snap.anchor_pos_ms = smtc_pos.unwrap_or(current_pos);
        snap.anchor_at = now;
        snap.last_raw_pos_ms = sample.raw_pos_ms;
        snap.last_updated_ticks = sample.last_updated_ticks;
        changed = true;
    } else if sample.raw_pos_ms != snap.last_raw_pos_ms
        || sample.last_updated_ticks != snap.last_updated_ticks
    {
        if let Some(new_pos) = smtc_pos {
            let projected = snap.position_ms(now, 0);
            let delta = new_pos.abs_diff(projected);
            snap.last_raw_pos_ms = sample.raw_pos_ms;
            snap.last_updated_ticks = sample.last_updated_ticks;
            if delta >= 220 {
                snap.anchor_pos_ms = new_pos;
                snap.anchor_at = now;
                changed = true;
            }
        }
    }
    (changed, None)
}

fn compute_smtc_position_ms(
    raw_pos_ms: u64,
    last_updated_ticks: i64,
    now_filetime_ticks: i64,
    playing: bool,
) -> Option<u64> {
    if last_updated_ticks <= 0 {
        return (raw_pos_ms > 0).then_some(raw_pos_ms);
    }
    let delta_ticks = now_filetime_ticks.saturating_sub(last_updated_ticks);
    // Reject absurd timestamps (> 6 hours stale or > 5s in the future).
    if delta_ticks < -50_000_000 || delta_ticks > 6 * 3600 * 10_000_000 {
        return (raw_pos_ms > 0).then_some(raw_pos_ms);
    }
    let elapsed_ms = if playing && delta_ticks > 0 {
        (delta_ticks / 10_000) as u64
    } else {
        0
    };
    Some(raw_pos_ms.saturating_add(elapsed_ms))
}

#[derive(Default)]
struct SharedState {
    playback: Option<PlaybackSnapshot>,
    lyrics: HashMap<String, LyricsLoad>,
}

#[derive(Default)]
struct WorkerCtrl {
    enabled: bool,
    hud_visible: bool,
    quit: bool,
    started: bool,
    cache_dir: Option<PathBuf>,
}

#[derive(Default)]
pub(crate) struct LyricsTracker {
    ctrl: Arc<(Mutex<WorkerCtrl>, Condvar)>,
    shared: Arc<Mutex<SharedState>>,
    fetch_gen: Arc<AtomicU64>,
}

impl LyricsTracker {
    /// `enabled`: HUD lyrics preference is turned on (tracks song start times
    /// lightly in the background even before Roblox launches so timeline-less
    /// players like NetEase Cloud Music stay aligned when entering the game).
    /// `hud_visible`: a Roblox Player window is active (enables fast 200ms
    /// polling, lyrics fetching, and HUD redraw notifications).
    pub(crate) fn set_state(&self, app: &AppHandle, enabled: bool, hud_visible: bool) {
        let mut ctrl = lock(&self.ctrl.0);
        if ctrl.quit {
            return;
        }
        if ctrl.cache_dir.is_none() {
            ctrl.cache_dir = app
                .path()
                .app_local_data_dir()
                .ok()
                .map(|dir| dir.join("lyrics-cache"));
        }
        let changed = ctrl.enabled != enabled || ctrl.hud_visible != hud_visible;
        ctrl.enabled = enabled;
        ctrl.hud_visible = enabled && hud_visible;
        if enabled && !ctrl.started {
            ctrl.started = true;
            let ctrl_arc = Arc::clone(&self.ctrl);
            let shared_arc = Arc::clone(&self.shared);
            let gen_arc = Arc::clone(&self.fetch_gen);
            let app_handle = app.clone();
            std::thread::spawn(move || {
                worker_loop(app_handle, ctrl_arc, shared_arc, gen_arc);
            });
        }
        if !enabled && changed {
            lock(&self.shared).playback = None;
        }
        if changed {
            self.ctrl.1.notify_all();
        }
    }

    pub(crate) fn shutdown(&self) {
        let mut ctrl = lock(&self.ctrl.0);
        ctrl.enabled = false;
        ctrl.hud_visible = false;
        ctrl.quit = true;
        self.ctrl.1.notify_all();
    }

    pub(super) fn snapshot(
        &self,
        now: Instant,
        show_translation: bool,
        offset_ms: i32,
    ) -> Option<LyricView> {
        let shared = lock(&self.shared);
        let playback = shared.playback.as_ref()?;
        build_lyric_view(
            playback,
            shared.lyrics.get(&playback.track_key),
            now,
            show_translation,
            offset_ms,
        )
    }
}

fn build_lyric_view(
    playback: &PlaybackSnapshot,
    load: Option<&LyricsLoad>,
    now: Instant,
    show_translation: bool,
    offset_ms: i32,
) -> Option<LyricView> {
    if !playback.is_live(now) {
        return None;
    }
    let grace_wake = playback.grace_remaining_ms(now);
    let doc = match load {
        Some(LyricsLoad::Ready(doc)) => Some(doc),
        _ => None,
    };
    let synced_lines = doc.map(|d| d.lines.as_slice()).unwrap_or(&[]);
    if playback.track.browser_like && synced_lines.is_empty() {
        return None;
    }
    let title = clean_display_text(&playback.track.title);
    let artist = clean_display_text(&playback.track.artist);
    if title.is_empty() {
        return None;
    }
    if synced_lines.is_empty() {
        let secondary = if doc.is_some_and(|d| d.instrumental) {
            if artist.is_empty() {
                "纯音乐".to_owned()
            } else {
                format!("{artist} · 纯音乐")
            }
        } else {
            artist
        };
        return Some(LyricView {
            track_key: playback.track_key.clone(),
            line_id: playback.track_hash ^ 0xFFFF_0001,
            primary: title,
            secondary,
            next_change_ms: grace_wake,
            synced: false,
        });
    }
    let pos_ms = playback.position_ms(now, offset_ms);
    let next_idx = synced_lines.partition_point(|line| line.time_ms <= pos_ms);
    let next_line_wait = if playback.playing {
        synced_lines
            .get(next_idx)
            .map(|line| line.time_ms.saturating_sub(pos_ms).max(16))
    } else {
        None
    };
    let next_change_ms = match (next_line_wait, grace_wake) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    if next_idx == 0 {
        return Some(LyricView {
            track_key: playback.track_key.clone(),
            line_id: playback.track_hash ^ 0xFFFF_0002,
            primary: title,
            secondary: artist,
            next_change_ms,
            synced: true,
        });
    }
    let idx = next_idx - 1;
    let line = &synced_lines[idx];
    let primary = clean_display_text(&line.text);
    if primary.is_empty() {
        return Some(LyricView {
            track_key: playback.track_key.clone(),
            line_id: playback.track_hash ^ 0xFFFF_0003,
            primary: title,
            secondary: artist,
            next_change_ms,
            synced: true,
        });
    }
    let secondary = if show_translation {
        line.translation
            .as_deref()
            .map(clean_display_text)
            .filter(|s| !s.is_empty() && s != &primary)
            .unwrap_or_else(|| clean_display_text(&playback.track.display_meta()))
    } else {
        clean_display_text(&playback.track.display_meta())
    };
    Some(LyricView {
        track_key: playback.track_key.clone(),
        line_id: playback.track_hash.wrapping_mul(31) ^ (idx as u64 + 1),
        primary,
        secondary,
        next_change_ms,
        synced: true,
    })
}

fn worker_loop(
    app: AppHandle,
    ctrl: Arc<(Mutex<WorkerCtrl>, Condvar)>,
    shared: Arc<Mutex<SharedState>>,
    fetch_gen: Arc<AtomicU64>,
) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut was_live = false;
    let mut warned_fallback = false;
    let mut polled_before = false;
    loop {
        let (hud_visible, cache_dir) = {
            let mut guard = lock(&ctrl.0);
            while !guard.quit && !guard.enabled {
                was_live = false;
                polled_before = false;
                guard = ctrl
                    .1
                    .wait(guard)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            if guard.quit {
                break;
            }
            (guard.hud_visible, guard.cache_dir.clone())
        };
        if manager.is_none() {
            manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.join().ok());
        }
        let poll_ms = if hud_visible {
            POLL_ACTIVE_MS
        } else {
            POLL_BACKGROUND_MS
        };
        let (sample, used_fallback) = poll_media_source(manager.as_ref());
        if hud_visible
            && used_fallback
            && sample.as_ref().is_some_and(|s| s.playing)
            && !warned_fallback
        {
            warned_fallback = true;
            crate::toast(
                &app,
                "当前播放器未输出 SMTC，完整同步请使用支持 SMTC 的音乐软件。",
            );
        }
        let now = Instant::now();
        // Compensate half a poll interval when a song switches while we are
        // actively tracking a timeline-less player (not on the very first poll).
        let compensation = if polled_before { poll_ms / 2 } else { 0 };
        polled_before = true;
        let (mut notify, fetch_track) = {
            let mut st = lock(&shared);
            let (changed, _) = update_playback_state(&mut st.playback, sample, now, compensation);
            let is_live = st.playback.as_ref().is_some_and(|p| p.is_live(now));
            let grace_expired = was_live && !is_live;
            was_live = is_live;
            let pb_candidate = if hud_visible {
                st.playback
                    .as_ref()
                    .filter(|pb| pb.is_live(now))
                    .map(|pb| (pb.track_key.clone(), pb.track.clone()))
            } else {
                None
            };
            let need_fetch = pb_candidate.and_then(|(key, track)| {
                if st.lyrics.contains_key(&key) {
                    None
                } else {
                    if st.lyrics.len() >= 64 {
                        st.lyrics.retain(|k, _| k == &key);
                    }
                    st.lyrics.insert(key.clone(), LyricsLoad::Loading);
                    Some((key, track))
                }
            });
            (hud_visible && (changed || grace_expired), need_fetch)
        };
        if let Some((key, track)) = fetch_track {
            notify = true;
            let ticket = fetch_gen.fetch_add(1, Ordering::AcqRel) + 1;
            let shared_c = Arc::clone(&shared);
            let gen_c = Arc::clone(&fetch_gen);
            let app_c = app.clone();
            std::thread::spawn(move || {
                let doc = resolve_lyrics(&track, &key, cache_dir.as_deref());
                let dur_ms = doc.duration_ms;
                {
                    let mut st = lock(&shared_c);
                    if dur_ms > 0 {
                        if let Some(pb) = st
                            .playback
                            .as_mut()
                            .filter(|p| p.track_key == key && p.track.duration_ms == 0)
                        {
                            pb.track.duration_ms = dur_ms;
                        }
                    }
                    st.lyrics.insert(key, LyricsLoad::Ready(doc));
                }
                if gen_c.load(Ordering::Acquire) == ticket {
                    native::notify(&app_c, native::UPDATE);
                }
            });
        }
        if notify {
            native::notify(&app, native::UPDATE);
        }
        let guard = lock(&ctrl.0);
        if guard.quit {
            break;
        }
        if guard.enabled {
            let sleep_ms = if guard.hud_visible {
                POLL_ACTIVE_MS
            } else {
                POLL_BACKGROUND_MS
            };
            let _ = ctrl.1.wait_timeout(guard, Duration::from_millis(sleep_ms));
        }
    }
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
}

fn current_filetime_ticks() -> i64 {
    let unix_100ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_nanos() / 100) as i64)
        .unwrap_or(0);
    unix_100ns.saturating_add(FILETIME_UNIX_EPOCH_TICKS)
}

fn session_aumid(session: &GlobalSystemMediaTransportControlsSession) -> String {
    session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default()
}

fn choose_best_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    // Exclude browsers and video/chat apps so web videos never hijack lyrics
    // or send unrelated video titles to lyrics APIs.
    let current = manager
        .GetCurrentSession()
        .ok()
        .filter(|s| !is_browser_or_video_app(&session_aumid(s)));
    if let Some(ref s) = current {
        if session_status(s) == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        {
            return current;
        }
    }
    if let Ok(list) = manager.GetSessions() {
        let mut paused_music = None;
        for session in list {
            if is_browser_or_video_app(&session_aumid(&session)) {
                continue;
            }
            match session_status(&session) {
                Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) => {
                    return Some(session);
                }
                Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused)
                    if paused_music.is_none() =>
                {
                    paused_music = Some(session);
                }
                _ => {}
            }
        }
        if current.is_some() {
            return current;
        }
        return paused_music;
    }
    current
}

fn session_status(
    session: &GlobalSystemMediaTransportControlsSession,
) -> Option<GlobalSystemMediaTransportControlsSessionPlaybackStatus> {
    session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()
}

fn poll_media_source(
    manager: Option<&GlobalSystemMediaTransportControlsSessionManager>,
) -> (Option<RawSmtcSample>, bool) {
    let smtc = manager.and_then(poll_smtc_session);
    match smtc {
        Some(s) if s.playing => (Some(s), false),
        paused_smtc => match poll_window_title_fallback() {
            Some(fb) if fb.playing => (Some(fb), true),
            fb => match paused_smtc {
                Some(s) => (Some(s), false),
                None => {
                    let is_fb = fb.is_some();
                    (fb, is_fb)
                }
            },
        },
    }
}

fn poll_smtc_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<RawSmtcSample> {
    let session = choose_best_session(manager)?;
    let status = session_status(&session)?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let paused = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused;
    if !playing && !paused {
        return None;
    }
    let app_id = session_aumid(&session);
    if is_browser_or_video_app(&app_id) {
        return None;
    }
    let media = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let raw_title = media.Title().map(|s| s.to_string_lossy()).unwrap_or_default();
    let raw_artist = media
        .Artist()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let raw_album = media
        .AlbumTitle()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let title = raw_title.trim().to_owned();
    if title.is_empty() {
        return None;
    }
    let timeline = session.GetTimelineProperties().ok();
    let (raw_pos_ms, duration_ms, last_updated_ticks) = if let Some(tl) = timeline {
        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
        let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
        let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
        let updated = tl.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
        (
            ((pos - start).max(0) / 10_000) as u64,
            ((end - start).max(0) / 10_000) as u64,
            updated,
        )
    } else {
        (0, 0, 0)
    };
    Some(RawSmtcSample {
        track: MediaTrack {
            title,
            artist: raw_artist.trim().to_owned(),
            album: raw_album.trim().to_owned(),
            duration_ms,
            browser_like: is_browser_or_video_app(&app_id),
            app_id,
        },
        playing,
        paused,
        raw_pos_ms,
        last_updated_ticks,
        now_filetime_ticks: current_filetime_ticks(),
    })
}

fn parse_window_title_track(exe: &str, raw_title: &str) -> Option<(String, String)> {
    let trimmed = clean_display_text(raw_title);
    if trimmed.is_empty() {
        return None;
    }
    let low_exe = exe.to_ascii_lowercase();
    let idle = match low_exe.as_str() {
        "cloudmusic.exe" => matches!(trimmed.as_str(), "网易云音乐" | "NetEase Cloud Music"),
        "qqmusic.exe" => matches!(trimmed.as_str(), "QQ音乐" | "QQMusic"),
        "kugou.exe" => matches!(trimmed.as_str(), "酷狗音乐" | "KuGou"),
        "spotify.exe" => matches!(
            trimmed.as_str(),
            "Spotify" | "Spotify Free" | "Spotify Premium"
        ),
        _ => return None,
    };
    if idle {
        return None;
    }
    // Spotify Desktop formats its window title as "Artist - Track", whereas
    // NetEase / QQ / KuGou use "Track - Artist".
    if low_exe == "spotify.exe" {
        let (raw_artist, title) = if let Some((a, t)) = trimmed.split_once(" - ") {
            (a.trim(), t.trim())
        } else if let Some((a, t)) = trimmed.split_once(" – ") {
            (a.trim(), t.trim())
        } else {
            return None;
        };
        if title.is_empty() {
            return None;
        }
        return Some((title.to_owned(), raw_artist.to_owned()));
    }
    let (title, raw_artist) = if let Some((t, a)) = trimmed.rsplit_once(" - ") {
        (t.trim(), a.trim())
    } else if let Some((t, a)) = trimmed.rsplit_once(" – ") {
        (t.trim(), a.trim())
    } else {
        return None;
    };
    if title.is_empty() {
        return None;
    }
    // NetEase separates multiple artists with "/" (e.g. "Why Mona/Unlike Pluto/Joanna Jones").
    let artist = raw_artist
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    Some((title.to_owned(), artist))
}

// Fallback for desktop players (notably NetEase Cloud Music and older QQ Music
// builds) that do not register a Windows SMTC media session by default. Reads
// only the top-level window title and process executable name — zero injection.
fn poll_window_title_fallback() -> Option<RawSmtcSample> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::core::BOOL;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId},
    };

    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let out = &mut *(lparam as *mut Option<(String, String, String)>);
        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if title_len <= 0 {
            return 1;
        }
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 {
            return 1;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return 1;
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        let mut name_buf = [0u16; 512];
        let mut name_len = name_buf.len() as u32;
        if QueryFullProcessImageNameW(
            handle.as_raw_handle(),
            0,
            name_buf.as_mut_ptr(),
            &mut name_len,
        ) == 0
        {
            return 1;
        }
        let full = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let exe = full.rsplit('\\').next().unwrap_or("");
        if !matches!(
            exe.to_ascii_lowercase().as_str(),
            "cloudmusic.exe" | "qqmusic.exe" | "kugou.exe" | "spotify.exe"
        ) {
            return 1;
        }
        let raw_title = String::from_utf16_lossy(&title_buf[..title_len as usize]);
        if let Some((title, artist)) = parse_window_title_track(exe, &raw_title) {
            *out = Some((exe.to_owned(), title, artist));
            return 0;
        }
        1
    }

    let mut found: Option<(String, String, String)> = None;
    unsafe {
        EnumWindows(Some(visit), (&mut found as *mut Option<(String, String, String)>) as LPARAM);
    }
    let (app_id, title, artist) = found?;
    // Chromium-based players (like NetEase Cloud Music 3.x) often render audio
    // from a child process sharing the same executable name, so match by exe.
    let audio_active = query_exe_audio_active(&app_id);
    let playing = audio_active.unwrap_or(true);
    Some(RawSmtcSample {
        track: MediaTrack {
            title,
            artist,
            album: String::new(),
            duration_ms: 0,
            browser_like: false,
            app_id,
        },
        playing,
        paused: !playing,
        raw_pos_ms: 0,
        last_updated_ticks: 0,
        now_filetime_ticks: current_filetime_ticks(),
    })
}

fn process_exe_name(pid: u32) -> Option<String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let handle = OwnedHandle::from_raw_handle(handle);
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(handle.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit('\\').next().map(|s| s.to_owned())
    }
}

/// Checks Windows WASAPI render audio sessions belonging to any process with
/// the given executable name. Returns:
/// - `Some(true)` if at least one session is actively playing audio,
/// - `Some(false)` if matching sessions exist and all are inactive (paused),
/// - `None` if no matching session is registered.
fn query_exe_audio_active(target_exe: &str) -> Option<bool> {
    use windows::{
        core::Interface,
        Win32::{
            Media::Audio::*,
            System::Com::{CoCreateInstance, CLSCTX_ALL},
        },
    };
    let mut saw_session = false;
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let collection = devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .ok()?;
        for i in 0..collection.GetCount().unwrap_or(0) {
            let Ok(manager) = collection
                .Item(i)
                .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
            else {
                continue;
            };
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                continue;
            };
            for j in 0..sessions.GetCount().unwrap_or(0) {
                let Ok(ctrl) = sessions
                    .GetSession(j)
                    .and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                let Ok(state) = ctrl.GetState() else {
                    continue;
                };
                if state == AudioSessionStateExpired {
                    continue;
                }
                let Ok(pid) = ctrl.GetProcessId() else {
                    continue;
                };
                let Some(exe) = process_exe_name(pid) else {
                    continue;
                };
                if !exe.eq_ignore_ascii_case(target_exe) {
                    continue;
                }
                saw_session = true;
                if state == AudioSessionStateActive {
                    return Some(true);
                }
            }
        }
    }
    saw_session.then_some(false)
}

pub(crate) fn is_browser_or_video_app(aumid: &str) -> bool {
    let low = aumid.to_ascii_lowercase();
    [
        "chrome",
        "chromium",
        "msedge",
        "firefox",
        "opera",
        "brave",
        "vivaldi",
        "arc",
        "360se",
        "360chrome",
        "qqbrowser",
        "sogouexplorer",
        "quark",
        "bilibili",
        "douyu",
        "huya",
        "potplayer",
        "vlc",
        "mpv",
        "zunevideo",
        "movies",
        "qqplayer",
        "iina",
        "kodi",
        "plex",
        "discord",
        "telegram",
        "wechat",
        "weixin",
        "qq.exe",
    ]
    .iter()
    .any(|needle| low.contains(needle))
}

fn clean_display_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn normalize_track_query(raw_title: &str, raw_artist: &str) -> (String, String) {
    let mut title = clean_display_text(raw_title);
    let mut artist = clean_display_text(raw_artist);
    for suffix in [" - Topic", " – Topic", " — Topic", " VEVO", "VEVO"] {
        if let Some(stripped) = artist.strip_suffix(suffix) {
            artist = stripped.trim().to_owned();
        }
    }
    if artist.is_empty() {
        for sep in [" - ", " – ", " — "] {
            if let Some((left, right)) = title.split_once(sep) {
                let left = left.trim();
                let right = right.trim();
                if !left.is_empty() && !right.is_empty() {
                    artist = left.to_owned();
                    title = right.to_owned();
                    break;
                }
            }
        }
    }
    title = strip_title_noise(&title);
    (title, artist)
}

fn strip_title_noise(input: &str) -> String {
    let mut out = input.to_owned();
    let patterns = [
        "(Official Video)",
        "(Official Music Video)",
        "(Official Audio)",
        "(Official Lyric Video)",
        "(Lyric Video)",
        "(Audio)",
        "(MV)",
        "[MV]",
        "[Official Video]",
        "[Official Music Video]",
        "[Official Audio]",
        "【MV】",
        "【官方MV】",
        "（官方MV）",
        "(Live)",
        "(HD)",
        "(4K)",
    ];
    for pat in patterns {
        let low_out = out.to_ascii_lowercase();
        let low_pat = pat.to_ascii_lowercase();
        if let Some(pos) = low_out.find(&low_pat) {
            out.replace_range(pos..pos + pat.len(), " ");
        }
    }
    clean_display_text(&out)
}

pub(crate) fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut offset_ms: i64 = 0;
    let mut raw_entries: Vec<(u64, String)> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(val) = trimmed
            .strip_prefix("[offset:")
            .and_then(|s| s.strip_suffix(']'))
        {
            if let Ok(parsed) = val.trim().parse::<i64>() {
                offset_ms = parsed.clamp(-60_000, 60_000);
            }
            continue;
        }
        let mut rest = trimmed;
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else {
                break;
            };
            let tag = &rest[1..close];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
                rest = &rest[close + 1..];
            } else {
                break;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        let text = clean_display_text(&strip_inline_word_stamps(rest));
        for ms in stamps {
            let adjusted = (ms as i64 - offset_ms).max(0) as u64;
            raw_entries.push((adjusted, text.clone()));
        }
    }
    raw_entries.sort_by_key(|(ms, _)| *ms);
    let mut merged: Vec<LyricLine> = Vec::with_capacity(raw_entries.len());
    for (time_ms, text) in raw_entries {
        if let Some(last) = merged.last_mut() {
            if time_ms.saturating_sub(last.time_ms) <= 120 {
                if last.text.is_empty() && !text.is_empty() {
                    last.text = text;
                    continue;
                }
                if !text.is_empty() && last.translation.is_none() && last.text != text {
                    last.translation = Some(text);
                    continue;
                }
                if text.is_empty() || last.text == text {
                    continue;
                }
            }
        }
        merged.push(LyricLine {
            time_ms,
            text,
            translation: None,
        });
    }
    merged
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let tag = tag.trim();
    let (min_str, rest) = tag.split_once(':')?;
    if min_str.is_empty() || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = min_str.parse().ok()?;
    let (sec_str, frac_str) = if let Some((s, f)) = rest.split_once('.') {
        (s, Some(f))
    } else if let Some((s, f)) = rest.split_once(':') {
        (s, Some(f))
    } else {
        (rest, None)
    };
    if sec_str.is_empty() || !sec_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec_str.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = match frac_str {
        None => 0,
        Some(f) if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) => return None,
        Some(f) => match f.len() {
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            3 => f.parse::<u64>().ok()?,
            _ => f[..3].parse::<u64>().ok()?,
        },
    };
    Some(minutes * 60_000 + seconds * 1_000 + millis)
}

fn strip_inline_word_stamps(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == '<' {
            if let Some(rel_end) = input[i + 1..].find('>') {
                let inner = &input[i + 1..i + 1 + rel_end];
                if parse_lrc_timestamp(inner).is_some() {
                    let skip_until = i + 1 + rel_end;
                    while let Some(&(next_i, _)) = chars.peek() {
                        chars.next();
                        if next_i >= skip_until {
                            break;
                        }
                    }
                    continue;
                }
            }
        }
        out.push(ch);
    }
    out
}

pub(crate) fn merge_translation_lrc(lines: &mut [LyricLine], tlyric_raw: &str) {
    let translated = parse_lrc(tlyric_raw);
    if translated.is_empty() {
        return;
    }
    let mut used = vec![false; translated.len()];
    for line in lines.iter_mut() {
        if line.text.is_empty() || line.translation.is_some() {
            continue;
        }
        let mut best: Option<(usize, u64)> = None;
        for (i, tr) in translated.iter().enumerate() {
            if used[i] || tr.text.is_empty() {
                continue;
            }
            let diff = tr.time_ms.abs_diff(line.time_ms);
            if diff <= 400 && best.is_none_or(|(_, d)| diff < d) {
                best = Some((i, diff));
            }
        }
        if let Some((idx, _)) = best {
            used[idx] = true;
            if translated[idx].text != line.text {
                line.translation = Some(translated[idx].text.clone());
            }
        }
    }
}

fn split_artist_tokens(raw: &str) -> Vec<String> {
    let mut normalized = raw.to_lowercase();
    for sep in [" feat. ", " ft. ", " feat ", " ft "] {
        normalized = normalized.replace(sep, ",");
    }
    normalized
        .split([',', '/', '&', '、', ';', '，'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn version_qualifier_penalty(query_low: &str, cand_low: &str) -> u64 {
    const QUALIFIERS: &[&str] = &[
        "remix",
        "live",
        "cover",
        "dj",
        "sped up",
        "speed up",
        "slowed",
        "nightcore",
        "acoustic",
        "instrumental",
        "karaoke",
        "off vocal",
        "伴奏",
        "纯音乐",
        "翻唱",
        "现场",
        "降调",
        "升调",
    ];
    let mut penalty = 0u64;
    for q in QUALIFIERS {
        if cand_low.contains(q) && !query_low.contains(q) {
            penalty += 45;
        }
    }
    penalty
}

/// Scores a lyrics search candidate across NetEase / KuGou.
/// Prefers exact title + artist + duration matches, penalizes unintended
/// remix/cover/live variants, and rescues cross-script exact-duration matches
/// (e.g. Spotify `"burnout"` by `"カササギ"` matching NetEase #0 `"バーンアウト"`
/// by `"柿崎ユウタ"` at the exact same duration `132s`).
fn score_song_candidate(
    rank: usize,
    query_title: &str,
    query_artist: &str,
    duration_sec: u64,
    cand_names: &[String],
    cand_artists: &[String],
    cand_dur_sec: u64,
) -> Option<u64> {
    let dur_diff = if duration_sec > 0 && cand_dur_sec > 0 {
        cand_dur_sec.abs_diff(duration_sec)
    } else {
        0
    };
    if duration_sec > 0 && cand_dur_sec > 0 && dur_diff > 12 {
        return None;
    }

    let q_title = clean_display_text(query_title).to_lowercase();
    let q_artists = split_artist_tokens(query_artist);

    let mut best_title_pen: Option<u64> = None;
    for raw_name in cand_names {
        let name = clean_display_text(raw_name).to_lowercase();
        if name.is_empty() {
            continue;
        }
        if name == q_title {
            best_title_pen = Some(0);
            break;
        }
        if name.contains(&q_title) || q_title.contains(&name) {
            let pen = 10 + version_qualifier_penalty(&q_title, &name);
            best_title_pen = Some(best_title_pen.map_or(pen, |old| old.min(pen)));
        }
    }

    let artist_pen = if q_artists.is_empty() {
        0
    } else {
        let matched = q_artists
            .iter()
            .filter(|qa| {
                cand_artists
                    .iter()
                    .any(|ca| !ca.is_empty() && (ca.contains(qa.as_str()) || qa.contains(ca.as_str())))
            })
            .count();
        if matched == q_artists.len() {
            0
        } else if matched > 0 {
            6
        } else {
            32
        }
    };

    if let Some(title_pen) = best_title_pen {
        return Some(title_pen + artist_pen + dur_diff * 2 + (rank as u64).min(8));
    }

    // Cross-script exact-duration rescue: when Spotify reports romanized or
    // English metadata while NetEase indexes Japanese/Chinese script, a top
    // search hit matching the exact track duration (<= 2s) is the same track.
    if duration_sec > 0 && cand_dur_sec > 0 {
        if dur_diff <= 2 && rank < 3 {
            return Some(24 + (rank as u64) * 5 + dur_diff * 3 + artist_pen.min(12));
        }
        if dur_diff <= 3 && artist_pen <= 6 && rank < 5 {
            return Some(28 + (rank as u64) * 4 + dur_diff * 3 + artist_pen);
        }
    }
    None
}

fn resolve_lyrics(track: &MediaTrack, cache_key: &str, cache_dir: Option<&Path>) -> CachedLyrics {
    if let Some(dir) = cache_dir {
        if let Some(cached) = read_cache(dir, cache_key) {
            return cached;
        }
    }
    let (title, artist) = normalize_track_query(&track.title, &track.artist);
    let duration_sec = (track.duration_ms + 500) / 1_000;
    let client = Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(4))
        .user_agent(format!(
            "Flowstrap/{} (https://flowstrap.app)",
            env!("CARGO_PKG_VERSION")
        ))
        .build();
    let mut doc = CachedLyrics {
        version: CACHE_VERSION,
        fetched_at: Utc::now().timestamp(),
        source: "none".into(),
        instrumental: false,
        duration_ms: 0,
        lines: Vec::new(),
    };
    if let Ok(client) = client {
        // Query NetEase first (~250ms, bilingual synced lyrics for EN/JP/KR/ZH),
        // then fall back to LRCLIB and KuGou so Spotify / NetEase / Apple Music
        // tracks resolve quickly without stalling 4-8s on slow upstream calls.
        if let Some(ne_doc) = fetch_netease(&client, &title, &artist, duration_sec) {
            doc = ne_doc;
        }
        if doc.lines.is_empty() && !doc.instrumental {
            if let Some(lrc_doc) =
                fetch_lrclib(&client, &title, &artist, &track.album, duration_sec)
            {
                doc = lrc_doc;
            }
        }
        if doc.lines.is_empty() && !doc.instrumental {
            if let Some(kg_doc) = fetch_kugou(&client, &title, &artist, track.duration_ms) {
                doc = kg_doc;
            }
        }
    }
    if let Some(dir) = cache_dir {
        let _ = write_cache(dir, cache_key, &doc);
    }
    doc
}

fn read_json_limited(resp: reqwest::blocking::Response) -> Option<serde_json::Value> {
    if !resp.status().is_success() {
        return None;
    }
    let mut buf = Vec::new();
    resp.take(MAX_HTTP_BYTES).read_to_end(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn fetch_lrclib(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_sec: u64,
) -> Option<CachedLyrics> {
    if title.is_empty() {
        return None;
    }
    if !artist.is_empty() {
        let mut params = vec![("track_name", title.to_owned()), ("artist_name", artist.to_owned())];
        if !album.is_empty() {
            params.push(("album_name", album.to_owned()));
        }
        if duration_sec > 0 {
            params.push(("duration", duration_sec.to_string()));
        }
        if let Ok(resp) = client
            .get("https://lrclib.net/api/get")
            .query(&params)
            .send()
        {
            if let Some(val) = read_json_limited(resp) {
                if let Some(doc) = lrclib_item_to_doc(&val) {
                    return Some(doc);
                }
            }
        }
    }
    let params = if !artist.is_empty() {
        vec![("track_name", title.to_owned()), ("artist_name", artist.to_owned())]
    } else {
        vec![("q", title.to_owned())]
    };
    let resp = client
        .get("https://lrclib.net/api/search")
        .query(&params)
        .send()
        .ok()?;
    let arr = read_json_limited(resp)?;
    let items = arr.as_array()?;
    let best = items
        .iter()
        .filter_map(|item| {
            let doc = lrclib_item_to_doc(item)?;
            let item_dur = item["duration"].as_f64().unwrap_or(0.0).round() as u64;
            let dur_penalty = if duration_sec > 0 && item_dur > 0 {
                item_dur.abs_diff(duration_sec)
            } else {
                0
            };
            if duration_sec > 0 && item_dur > 0 && dur_penalty > 12 {
                return None;
            }
            let synced_bonus = if !doc.lines.is_empty() { 0 } else { 1_000 };
            Some((synced_bonus + dur_penalty, doc))
        })
        .min_by_key(|(score, _)| *score)?;
    Some(best.1)
}

fn lrclib_item_to_doc(val: &serde_json::Value) -> Option<CachedLyrics> {
    let instrumental = val["instrumental"].as_bool().unwrap_or(false);
    let synced = val["syncedLyrics"].as_str().unwrap_or_default();
    let duration_ms = val["duration"]
        .as_f64()
        .filter(|d| *d > 0.0)
        .map(|d| (d * 1000.0).round() as u64)
        .unwrap_or(0);
    let lines = parse_lrc(synced);
    if !instrumental && lines.is_empty() {
        return None;
    }
    Some(CachedLyrics {
        version: CACHE_VERSION,
        fetched_at: Utc::now().timestamp(),
        source: "lrclib".into(),
        instrumental,
        duration_ms,
        lines,
    })
}

fn rank_netease_candidates(
    songs: &[serde_json::Value],
    title: &str,
    artist: &str,
    duration_sec: u64,
) -> Vec<(u64, u64)> {
    let mut scored: Vec<(u64, u64, u64)> = songs
        .iter()
        .enumerate()
        .filter_map(|(rank, song)| {
            let id = song["id"].as_u64()?;
            let raw_dur_ms = song["duration"].as_u64().unwrap_or(0);
            let dur_sec = (raw_dur_ms + 500) / 1_000;
            let mut names = Vec::new();
            if let Some(n) = song["name"].as_str() {
                names.push(n.to_owned());
            }
            for field in ["alias", "transNames"] {
                if let Some(arr) = song[field].as_array() {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            names.push(s.to_owned());
                        }
                    }
                }
            }
            let mut artists = Vec::new();
            if let Some(arr) = song["artists"].as_array() {
                for a in arr {
                    if let Some(s) = a["name"].as_str() {
                        artists.push(s.to_lowercase());
                    }
                    if let Some(s) = a["trans"].as_str() {
                        artists.push(s.to_lowercase());
                    }
                    if let Some(al) = a["alias"].as_array() {
                        for item in al {
                            if let Some(s) = item.as_str() {
                                artists.push(s.to_lowercase());
                            }
                        }
                    }
                }
            }
            let score = score_song_candidate(
                rank,
                title,
                artist,
                duration_sec,
                &names,
                &artists,
                dur_sec,
            )?;
            Some((score, id, raw_dur_ms))
        })
        .collect();
    scored.sort_by_key(|(score, _, _)| *score);
    scored
        .into_iter()
        .take(3)
        .map(|(_, id, dur)| (id, dur))
        .collect()
}

fn fetch_netease(
    client: &Client,
    title: &str,
    artist: &str,
    duration_sec: u64,
) -> Option<CachedLyrics> {
    if title.is_empty() {
        return None;
    }
    let query = if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} {artist}")
    };
    let resp = client
        .get("https://music.163.com/api/search/get/web")
        .header("Referer", "https://music.163.com/")
        .query(&[("s", query.as_str()), ("type", "1"), ("limit", "10")])
        .send()
        .ok()?;
    let val = read_json_limited(resp)?;
    let songs = val["result"]["songs"].as_array()?;
    let candidates = rank_netease_candidates(songs, title, artist, duration_sec);
    let mut instrumental_fallback: Option<CachedLyrics> = None;

    for (song_id, duration_ms) in candidates {
        let Ok(lyric_resp) = client
            .get("https://music.163.com/api/song/lyric")
            .header("Referer", "https://music.163.com/")
            .query(&[
                ("id", song_id.to_string()),
                ("lv", "1".into()),
                ("tv", "1".into()),
            ])
            .send()
        else {
            continue;
        };
        let Some(lyric_val) = read_json_limited(lyric_resp) else {
            continue;
        };
        let lrc_raw = lyric_val["lrc"]["lyric"].as_str().unwrap_or_default();
        let tlyric_raw = lyric_val["tlyric"]["lyric"].as_str().unwrap_or_default();
        let mut lines = parse_lrc(lrc_raw);
        if lines.is_empty() {
            let instrumental = lrc_raw.contains("纯音乐")
                || lyric_val["nolyric"].as_bool().unwrap_or(false)
                || lyric_val["pureMusic"].as_bool().unwrap_or(false);
            if instrumental && instrumental_fallback.is_none() {
                instrumental_fallback = Some(CachedLyrics {
                    version: CACHE_VERSION,
                    fetched_at: Utc::now().timestamp(),
                    source: "netease".into(),
                    instrumental: true,
                    duration_ms,
                    lines: Vec::new(),
                });
            }
            continue;
        }
        if !tlyric_raw.is_empty() {
            merge_translation_lrc(&mut lines, tlyric_raw);
        }
        return Some(CachedLyrics {
            version: CACHE_VERSION,
            fetched_at: Utc::now().timestamp(),
            source: "netease".into(),
            instrumental: false,
            duration_ms,
            lines,
        });
    }
    instrumental_fallback
}

fn fetch_kugou(
    client: &Client,
    title: &str,
    artist: &str,
    expected_duration_ms: u64,
) -> Option<CachedLyrics> {
    use base64::Engine;
    if title.is_empty() {
        return None;
    }
    let keyword = if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} {artist}")
    };
    let mut params = vec![
        ("ver", "1".to_owned()),
        ("man", "yes".to_owned()),
        ("client", "pc".to_owned()),
        ("keyword", keyword),
    ];
    if expected_duration_ms > 0 {
        params.push(("duration", expected_duration_ms.to_string()));
    }
    let resp = client
        .get("https://lyrics.kugou.com/search")
        .query(&params)
        .send()
        .ok()?;
    let val = read_json_limited(resp)?;
    let candidates = val["candidates"].as_array()?;
    let expected_sec = (expected_duration_ms + 500) / 1_000;
    let (id, accesskey, cand_dur_ms) = candidates
        .iter()
        .enumerate()
        .filter_map(|(rank, c)| {
            let id = c["id"].as_str()?;
            let key = c["accesskey"].as_str()?;
            let song = c["song"].as_str().unwrap_or_default().to_owned();
            let singer = c["singer"].as_str().unwrap_or_default();
            let dur_ms = c["duration"].as_u64().unwrap_or(0);
            let dur_sec = (dur_ms + 500) / 1_000;
            let cand_artists = split_artist_tokens(singer);
            let score = score_song_candidate(
                rank,
                title,
                artist,
                expected_sec,
                &[song],
                &cand_artists,
                dur_sec,
            )?;
            Some((score, (id.to_owned(), key.to_owned(), dur_ms)))
        })
        .min_by_key(|(score, _)| *score)?
        .1;

    let dl_resp = client
        .get("https://lyrics.kugou.com/download")
        .query(&[
            ("ver", "1"),
            ("client", "pc"),
            ("id", id.as_str()),
            ("accesskey", accesskey.as_str()),
            ("fmt", "lrc"),
            ("charset", "utf8"),
        ])
        .send()
        .ok()?;
    let dl_val = read_json_limited(dl_resp)?;
    let encoded = dl_val["content"].as_str()?;
    let decoded_bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded.as_bytes())
        .ok()?;
    let raw_lrc = String::from_utf8(decoded_bytes).ok()?;
    let lines = parse_lrc(&raw_lrc);
    if lines.is_empty() {
        return None;
    }
    Some(CachedLyrics {
        version: CACHE_VERSION,
        fetched_at: Utc::now().timestamp(),
        source: "kugou".into(),
        instrumental: false,
        duration_ms: cand_dur_ms,
        lines,
    })
}

fn cache_file_path(dir: &Path, key: &str) -> PathBuf {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let hex: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
    dir.join(format!("{hex}.json"))
}

fn read_cache(dir: &Path, key: &str) -> Option<CachedLyrics> {
    let path = cache_file_path(dir, key);
    crate::guard_path(&path).ok()?;
    let meta = fs::metadata(&path).ok()?;
    if meta.len() > MAX_CACHE_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(&path).ok()?;
    let doc: CachedLyrics = serde_json::from_slice(&bytes).ok()?;
    if doc.version != CACHE_VERSION {
        return None;
    }
    let age = Utc::now().timestamp().saturating_sub(doc.fetched_at);
    let ttl = if doc.lines.is_empty() && !doc.instrumental {
        MISS_TTL_SECS
    } else {
        HIT_TTL_SECS
    };
    (age >= 0 && age <= ttl).then_some(doc)
}

fn write_cache(dir: &Path, key: &str, doc: &CachedLyrics) -> Result<(), String> {
    crate::guard_path(dir)?;
    let path = cache_file_path(dir, key);
    crate::write_json_atomic(&path, &serde_json::to_value(doc).map_err(|e| e.to_string())?)?;
    prune_cache(dir);
    Ok(())
}

fn prune_cache(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), e.path()))
        })
        .collect();
    if files.len() <= MAX_CACHE_ENTRIES {
        return;
    }
    files.sort_by_key(|(modified, _)| *modified);
    let remove_count = files.len() - MAX_CACHE_ENTRIES;
    for (_, path) in files.into_iter().take(remove_count) {
        let _ = fs::remove_file(path);
    }
}

fn stable_hash(input: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in input.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multi_stamp_offset_inline_and_bilingual_lrc() {
        let raw = r#"
[ti:Test Song]
[ar:Singer]
[offset:200]
[00:10.50]First line
[00:10.55]第一行翻译
[00:15:25]<00:15.25>Second <00:15.80>line
[00:20.000][01:05.50]Chorus repeat
"#;
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].time_ms, 10_300);
        assert_eq!(lines[0].text, "First line");
        assert_eq!(lines[0].translation.as_deref(), Some("第一行翻译"));
        assert_eq!(lines[1].time_ms, 15_050);
        assert_eq!(lines[1].text, "Second line");
        assert_eq!(lines[2].time_ms, 19_800);
        assert_eq!(lines[2].text, "Chorus repeat");
        assert_eq!(lines[3].time_ms, 65_300);
        assert_eq!(lines[3].text, "Chorus repeat");
    }

    #[test]
    fn merges_separate_translated_lrc_within_tolerance() {
        let mut lines = parse_lrc("[00:12.00]Hello world\n[00:18.50]Blue sky\n");
        merge_translation_lrc(&mut lines, "[00:12.15]你好世界\n[00:18.40]蓝色天空\n");
        assert_eq!(lines[0].translation.as_deref(), Some("你好世界"));
        assert_eq!(lines[1].translation.as_deref(), Some("蓝色天空"));
    }

    #[test]
    fn normalizes_youtube_and_noise_titles() {
        assert_eq!(
            normalize_track_query("YOASOBI - 夜に駆ける (Official Music Video)", ""),
            ("夜に駆ける".into(), "YOASOBI".into())
        );
        assert_eq!(
            normalize_track_query("晴天 [MV]", "周杰伦 - Topic"),
            ("晴天".into(), "周杰伦".into())
        );
    }

    #[test]
    fn browser_sources_require_synced_lyrics_while_music_apps_expand_immediately() {
        let now = Instant::now();
        let make_snap = |browser_like: bool| PlaybackSnapshot {
            track: MediaTrack {
                title: "Track".into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: 180_000,
                app_id: if browser_like {
                    "msedge.exe".into()
                } else {
                    "Spotify.exe".into()
                },
                browser_like,
            },
            track_key: "track|artist|60".into(),
            track_hash: 42,
            playing: true,
            paused_since: None,
            has_timeline: true,
            anchor_pos_ms: 12_500,
            anchor_at: now,
            last_raw_pos_ms: 12_500,
            last_updated_ticks: 0,
        };
        assert!(build_lyric_view(&make_snap(true), Some(&LyricsLoad::Loading), now, true, 0).is_none());
        let music_loading =
            build_lyric_view(&make_snap(false), Some(&LyricsLoad::Loading), now, true, 0).unwrap();
        assert_eq!(music_loading.primary, "Track");
        assert_eq!(music_loading.secondary, "Artist");

        let ready = LyricsLoad::Ready(CachedLyrics {
            version: CACHE_VERSION,
            fetched_at: Utc::now().timestamp(),
            source: "lrclib".into(),
            instrumental: false,
            duration_ms: 180_000,
            lines: vec![
                LyricLine {
                    time_ms: 10_000,
                    text: "Line One".into(),
                    translation: Some("第一句".into()),
                },
                LyricLine {
                    time_ms: 16_000,
                    text: "Line Two".into(),
                    translation: None,
                },
            ],
        });
        let browser_synced = build_lyric_view(&make_snap(true), Some(&ready), now, true, 0).unwrap();
        assert_eq!(browser_synced.primary, "Line One");
        assert_eq!(browser_synced.secondary, "第一句");
        assert_eq!(browser_synced.next_change_ms, Some(3_500));

        let no_tr = build_lyric_view(&make_snap(true), Some(&ready), now, false, 0).unwrap();
        assert_eq!(no_tr.secondary, "Track · Artist");
    }

    #[test]
    fn interpolates_timeline_handles_seek_offset_and_pause_grace() {
        let t0 = Instant::now();
        let mut playback = None;
        let sample = RawSmtcSample {
            track: MediaTrack {
                title: "Song".into(),
                artist: "Band".into(),
                album: String::new(),
                duration_ms: 120_000,
                app_id: "cloudmusic.exe".into(),
                browser_like: false,
            },
            playing: true,
            paused: false,
            raw_pos_ms: 0,
            last_updated_ticks: 0,
            now_filetime_ticks: FILETIME_UNIX_EPOCH_TICKS,
        };
        let (changed, new_track) = update_playback_state(&mut playback, Some(sample.clone()), t0, 0);
        assert!(changed && new_track.is_some());
        // Broken player with Position=0 still advances monotonically from track start.
        let snap = playback.as_ref().unwrap();
        assert_eq!(snap.position_ms(t0 + Duration::from_millis(2_500), 0), 2_500);
        assert_eq!(snap.position_ms(t0 + Duration::from_millis(2_500), 500), 3_000);
        assert_eq!(snap.position_ms(t0 + Duration::from_millis(2_500), -5_000), 0);
        // Single-track repeat on timeline-less player wraps past duration instead of freezing.
        assert_eq!(
            snap.position_ms(t0 + Duration::from_millis(122_000), 0),
            2_000
        );

        // Pause freezes position and expires after PAUSE_GRACE_MS.
        let paused_sample = RawSmtcSample {
            playing: false,
            paused: true,
            ..sample
        };
        let t_pause = t0 + Duration::from_millis(3_000);
        let (changed, _) = update_playback_state(&mut playback, Some(paused_sample), t_pause, 0);
        assert!(changed);
        let snap = playback.as_ref().unwrap();
        assert!(snap.is_live(t_pause + Duration::from_millis(500)));
        assert!(!snap.is_live(t_pause + Duration::from_millis(PAUSE_GRACE_MS)));
        assert_eq!(snap.position_ms(t_pause + Duration::from_millis(1_000), 0), 3_000);
    }

    #[test]
    fn stale_smtc_timeline_does_not_leak_across_track_changes() {
        let t0 = Instant::now();
        let ticks = FILETIME_UNIX_EPOCH_TICKS + 1_000_000_000;
        let mut playback = None;
        let track_a = RawSmtcSample {
            track: MediaTrack {
                title: "Song A".into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: 200_000,
                app_id: "Spotify.exe".into(),
                browser_like: false,
            },
            playing: true,
            paused: false,
            raw_pos_ms: 195_000,
            last_updated_ticks: ticks,
            now_filetime_ticks: ticks,
        };
        update_playback_state(&mut playback, Some(track_a), t0, 0);
        assert_eq!(playback.as_ref().unwrap().anchor_pos_ms, 195_000);

        // Track changes to Song B, but SMTC still holds Song A's unchanged ticks.
        let track_b_stale = RawSmtcSample {
            track: MediaTrack {
                title: "Song B".into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: 180_000,
                app_id: "Spotify.exe".into(),
                browser_like: false,
            },
            playing: true,
            paused: false,
            raw_pos_ms: 195_000,
            last_updated_ticks: ticks,
            now_filetime_ticks: ticks + 2_000_000,
        };
        let t1 = t0 + Duration::from_millis(200);
        update_playback_state(&mut playback, Some(track_b_stale), t1, 0);
        assert_eq!(playback.as_ref().unwrap().anchor_pos_ms, 0);

        // Once SMTC publishes a fresh timeline for Song B, sync snaps onto it.
        let track_b_fresh = RawSmtcSample {
            track: MediaTrack {
                title: "Song B".into(),
                artist: "Artist".into(),
                album: String::new(),
                duration_ms: 180_000,
                app_id: "Spotify.exe".into(),
                browser_like: false,
            },
            playing: true,
            paused: false,
            raw_pos_ms: 1_200,
            last_updated_ticks: ticks + 5_000_000,
            now_filetime_ticks: ticks + 5_000_000,
        };
        let t2 = t1 + Duration::from_millis(300);
        update_playback_state(&mut playback, Some(track_b_fresh), t2, 0);
        assert_eq!(playback.as_ref().unwrap().anchor_pos_ms, 1_200);
    }

    #[test]
    fn scores_cross_script_exact_duration_and_prefers_original_over_remix() {
        let songs = vec![
            serde_json::json!({
                "id": 3430331915u64,
                "name": "バーンアウト",
                "duration": 132000u64,
                "artists": [{"name": "柿崎ユウタ"}]
            }),
            serde_json::json!({
                "id": 2706328904u64,
                "name": "Lepido",
                "duration": 219559u64,
                "artists": [{"name": "柿崎ユウタ"}]
            }),
        ];
        let ranked = rank_netease_candidates(&songs, "burnout", "カササギ", 132);
        assert_eq!(ranked.first().copied(), Some((3430331915, 132000)));

        let remix_first = vec![
            serde_json::json!({
                "id": 100u64,
                "name": "Wannabe (Remix)",
                "duration": 200000u64,
                "artists": [{"name": "Unlike Pluto"}]
            }),
            serde_json::json!({
                "id": 200u64,
                "name": "Wannabe",
                "duration": 190000u64,
                "artists": [{"name": "Unlike Pluto"}]
            }),
        ];
        let ranked_orig = rank_netease_candidates(&remix_first, "Wannabe", "Unlike Pluto", 0);
        assert_eq!(ranked_orig.first().copied(), Some((200, 190000)));
    }

    #[test]
    fn excludes_browsers_video_players_and_chat_apps_from_smtc() {
        for blocked in [
            "Chrome",
            "chrome.exe",
            "msedge.exe",
            "firefox.exe",
            "bilibili.exe",
            "PotPlayerMini64.exe",
            "vlc.exe",
            "Discord.exe",
            "QQ.exe",
            "WeChat.exe",
        ] {
            assert!(is_browser_or_video_app(blocked), "should ignore {blocked}");
        }
        for allowed in [
            "Spotify.exe",
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
            "lx-music-desktop.exe",
            "cloudmusic.exe",
            "QQMusic.exe",
            "foobar2000.exe",
            "MusicBee.exe",
        ] {
            assert!(!is_browser_or_video_app(allowed), "should allow {allowed}");
        }
    }

    #[test]
    fn parses_netease_and_qq_window_titles() {
        assert_eq!(
            parse_window_title_track(
                "cloudmusic.exe",
                "Wannabe - Why Mona/Unlike Pluto/Joanna Jones"
            ),
            Some((
                "Wannabe".into(),
                "Why Mona, Unlike Pluto, Joanna Jones".into()
            ))
        );
        assert_eq!(
            parse_window_title_track("cloudmusic.exe", "あさが来る！ (FloweR ver) - Chinozo"),
            Some(("あさが来る！ (FloweR ver)".into(), "Chinozo".into()))
        );
        assert_eq!(parse_window_title_track("cloudmusic.exe", "网易云音乐"), None);
        assert_eq!(parse_window_title_track("QQMusic.exe", "QQ音乐"), None);
        assert_eq!(
            parse_window_title_track("QQMusic.exe", "晴天 - 周杰伦"),
            Some(("晴天".into(), "周杰伦".into()))
        );
        assert_eq!(
            parse_window_title_track("Spotify.exe", "カササギ - burnout"),
            Some(("burnout".into(), "カササギ".into()))
        );
        assert_eq!(parse_window_title_track("Spotify.exe", "Spotify Premium"), None);
    }

    #[test]
    #[ignore = "reads live Windows SMTC / player window and fetches public lyrics"]
    fn live_probe_playing_track_and_lyrics() {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.join().ok());
        let (sample, used_fallback) = poll_media_source(manager.as_ref());
        let mode = if used_fallback {
            "WindowTitle+WASAPI"
        } else {
            "SMTC"
        };
        let sample = sample.expect("no active SMTC session or supported music window detected");
        println!(
            "DETECTED [{mode}]: app={} playing={} paused={} title={:?} artist={:?} raw_pos_ms={} dur_ms={}",
            sample.track.app_id,
            sample.playing,
            sample.paused,
            sample.track.title,
            sample.track.artist,
            sample.raw_pos_ms,
            sample.track.duration_ms
        );
        let key = sample.track.key();
        let doc = resolve_lyrics(&sample.track, &key, None);
        let tr_count = doc.lines.iter().filter(|l| l.translation.is_some()).count();
        println!(
            "LYRICS: source={} instrumental={} dur_ms={} lines={} translated={}",
            doc.source,
            doc.instrumental,
            doc.duration_ms,
            doc.lines.len(),
            tr_count
        );
        let now = Instant::now();
        let mut playback = None;
        update_playback_state(&mut playback, Some(sample), now, 0);
        if let Some(pb) = playback.as_mut() {
            if pb.track.duration_ms == 0 && doc.duration_ms > 0 {
                pb.track.duration_ms = doc.duration_ms;
            }
            let load = LyricsLoad::Ready(doc.clone());
            let view0 = build_lyric_view(pb, Some(&load), now, true, 0);
            println!("VIEW@now: {:?}", view0);
            let sample_time = now + Duration::from_secs(15);
            let view15 = build_lyric_view(pb, Some(&load), sample_time, true, 0);
            println!("VIEW@+15s: {:?}", view15);
        }
        if com_ok {
            unsafe {
                CoUninitialize();
            }
        }
    }

    #[test]
    fn cache_round_trip_writes_atomically_and_reads_valid_entries() {
        let dir = tempfile::tempdir().unwrap();
        let doc = CachedLyrics {
            version: CACHE_VERSION,
            fetched_at: Utc::now().timestamp(),
            source: "lrclib".into(),
            instrumental: false,
            duration_ms: 210_000,
            lines: vec![LyricLine {
                time_ms: 5_000,
                text: "Cached lyric".into(),
                translation: Some("缓存歌词".into()),
            }],
        };
        write_cache(dir.path(), "song|artist|60", &doc).unwrap();
        assert_eq!(read_cache(dir.path(), "song|artist|60"), Some(doc));
        assert!(read_cache(dir.path(), "missing").is_none());
    }
}
