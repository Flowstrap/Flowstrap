//! NVIDIA App has no required integration or service here. Its local Overlay
//! records manual Capture Events separately from the instant replay buffer.
//! Only keep the state bit; never forward or persist log contents.
use super::*;
use chrono::{Local, NaiveDateTime};
use std::io::{Read, Seek, SeekFrom};
use std::time::SystemTime;

const MAX_READ: u64 = 2 * 1024 * 1024;
const MAX_EVENT: usize = 4096;
const EVENT: &str = "Capture Event:";

#[derive(Default)]
struct Events {
    partial: String,
    recording: bool,
}
impl Events {
    fn accept(&mut self, data: &[u8], started: SystemTime) {
        self.partial.push_str(&String::from_utf8_lossy(data));
        let mut rest = self.partial.as_str();
        let mut pending = "";
        while let Some((line, next)) = rest.split_once('\n') {
            if line.contains(EVENT) {
                pending = rest;
            }
            if !pending.is_empty() {
                let len = pending.len() - next.len();
                if len > MAX_EVENT {
                    pending = "";
                } else if line.trim_end().ends_with('}') {
                    if let Some(on) = manual(&pending[..len], started) {
                        self.recording = on;
                    }
                    pending = "";
                }
            }
            rest = next;
        }
        let tail = if pending.is_empty() { rest } else { pending };
        self.partial = if tail.len() <= MAX_EVENT {
            tail.into()
        } else {
            String::new()
        };
    }
}

fn manual(event: &str, started: SystemTime) -> Option<bool> {
    let (prefix, body) = event.split_once(EVENT)?;
    if !prefix.trim_end().ends_with("ShadowPlayService") {
        return None;
    }
    let when = NaiveDateTime::parse_from_str(prefix.get(..23)?, "%Y-%m-%d %H:%M:%S%.3f").ok()?;
    let when: SystemTime = when.and_local_timezone(Local).latest()?.into();
    if when < started || when > SystemTime::now() + Duration::from_secs(2) {
        return None;
    }
    let data: serde_json::Value = serde_json::from_str(body).ok()?;
    if data["captureMode"] != "manual" {
        return None;
    }
    match data["recordingState"].as_str()? {
        "started" => Some(true),
        "stopped" | "available" | "failed" | "disabled" | "error" => Some(false),
        _ => None,
    }
}

#[derive(Default)]
struct Trace {
    started: Option<SystemTime>,
    offset: u64,
    events: Events,
    last_check: Option<Instant>,
    bootstrapped: bool,
}
impl Trace {
    fn poll(&mut self, path: &Path) -> bool {
        // Validate the live process even if the log is silent (abnormal exit).
        // Its presence alone, a hotkey, or an active NVENC session proves nothing.
        let check_interval = if self.started.is_some() {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(3)
        };
        if self
            .last_check
            .is_none_or(|t| t.elapsed() >= check_interval)
        {
            let Ok(processes) = crate::activity::running("NVIDIA Overlay.exe") else {
                return self.events.recording;
            };
            let started = processes
                .into_iter()
                .filter_map(crate::activity::process_started)
                .min();
            if self.started != started {
                *self = Self {
                    started,
                    ..Self::default()
                };
            }
            self.last_check = Some(Instant::now());
        }
        let Some(started) = self.started else {
            return false;
        };
        // A recording may have begun before Flowstrap opened, even in the
        // previous log segment. Its timestamp must still belong to this process.
        if !self.bootstrapped {
            let backup = path.with_file_name("console.log.bak");
            let _ = self.read_segment(&backup, 0, started);
            self.events.partial.clear();
            self.bootstrapped = true;
        }
        // Skip opening console.log if its length is unchanged since the last read.
        if self.offset > 0
            && std::fs::metadata(path).is_ok_and(|meta| meta.len() == self.offset)
        {
            return self.events.recording;
        }
        // Missing files during rotation are not stop events. Keep the last
        // confirmed state until a stop event or an actual process change.
        if let Ok(offset) = self.read_segment(path, self.offset, started) {
            self.offset = offset;
        }
        self.events.recording
    }
    fn read_segment(
        &mut self,
        path: &Path,
        mut offset: u64,
        started: SystemTime,
    ) -> std::io::Result<u64> {
        if offset == 0 && crate::guard_path(path).is_err() {
            return Ok(0);
        }
        let mut file = std::fs::File::open(path)?;
        let end = file.seek(SeekFrom::End(0))?;
        if end < offset || end.saturating_sub(offset) > MAX_READ {
            offset = end.saturating_sub(MAX_READ);
            self.events.partial.clear();
        }
        if end > offset {
            file.seek(SeekFrom::Start(offset))?;
            let mut bytes = Vec::new();
            let n = file.take(MAX_READ).read_to_end(&mut bytes)?;
            self.events.accept(&bytes, started);
            offset += n as u64;
        }
        Ok(offset)
    }
}

// The watcher sleeps without a Player. The first read for a new target must
// finish before its replay worker can claim an encoder (already recording).
pub(in crate::overlay) struct Watch {
    current: Option<Player>,
    tx: mpsc::Sender<Option<Player>>,
}
impl Watch {
    pub fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let path = app
                .path()
                .local_data_dir()
                .ok()
                .map(|p| p.join("NVIDIA Corporation/NVIDIA Overlay/console.log"));
            let state = app.state::<Overlay>();
            let mut trace = Trace::default();
            let mut current = None;
            loop {
                let requested = if current.is_some() {
                    let wait = if trace.started.is_some() {
                        Duration::from_millis(400)
                    } else {
                        Duration::from_secs(3)
                    };
                    rx.recv_timeout(wait)
                } else {
                    rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
                };
                match requested {
                    Ok(player) => current = player,
                    Err(mpsc::RecvTimeoutError::Timeout) => (),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                let recording = current.is_some() && path.as_deref().is_some_and(|p| trace.poll(p));
                state.capture.nvidia_changed(&app, current, recording);
            }
        });
        Self { current: None, tx }
    }
    pub fn sync(&mut self, capture: &Recorder, player: Option<Player>) {
        if self.current != player {
            self.current = player;
            let mut session = lock(&capture.session);
            session.watching = player;
            session.checking = self.tx.send(player).is_ok() && player.is_some();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_this_process_manual_record_events_count_even_across_reads() {
        let mut events = Events::default();
        let event = |mode: &str, state: &str| {
            format!(
            "2001-01-01 01:02:03.456 INFO  ShadowPlayService  Capture Event: {{\r\n\t\"captureMode\": \"{mode}\",\r\n\t\"recordingState\": \"{state}\"\r\n}} \r\n")
        };
        let start = event("manual", "started");
        let old = SystemTime::UNIX_EPOCH;
        events.accept(start.as_bytes(), SystemTime::now());
        assert!(!events.recording);
        events.accept(event("instantReplay", "started").as_bytes(), old);
        assert!(!events.recording);
        for part in start.as_bytes().chunks(7) {
            events.accept(part, old);
        }
        assert!(events.recording);
        events.accept(event("instantReplay", "available").as_bytes(), old);
        assert!(events.recording);
        events.accept(event("manual", "available").as_bytes(), old);
        assert!(!events.recording);
    }
}
