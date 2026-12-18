//! Process loopback runs on its own event thread. FFmpeg reads stdin in bursts
//! (notably at video startup); a pipe write must never hold up GetBuffer.
use std::{
    io::Write,
    process::ChildStdin,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender, TrySendError},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use wasapi::{AudioClient, BufferInfo, Direction, SampleType, StreamMode, WaveFormat};

const RATE: u64 = 48_000;
const FRAME: usize = 2 * size_of::<f32>();
const BLOCK: usize = RATE as usize / 100 * FRAME; // 10 ms, stereo f32le
const HNS: u64 = 10_000_000;

struct Queue(SyncSender<Box<[u8]>>);
impl Queue {
    fn submit(&self, data: &[u8]) -> Result<(), String> {
        for chunk in data.chunks(BLOCK) {
            self.0.try_send(chunk.into()).map_err(|e| match e {
                TrySendError::Full(_) => "进程音频编码积压，已停止录制以避免音画错位",
                TrySendError::Disconnected(_) => "编码器已关闭音频输入",
            })?;
        }
        Ok(())
    }
    fn silence(&self, frames: u64) -> Result<(), String> {
        let mut bytes = frames as usize * FRAME;
        while bytes != 0 {
            let n = bytes.min(BLOCK);
            self.submit(&[0; BLOCK][..n])?;
            bytes -= n;
        }
        Ok(())
    }
}

// Process loopback can return a constant device index. Its QPC timestamps
// describe the first sample of each packet, not when we got around to reading it.
#[derive(Default)]
struct Clock {
    next_qpc: Option<u64>,
    last_packet: Duration,
    idle_sent: u64,
}
impl Clock {
    fn packet(&mut self, now: Duration, info: BufferInfo, frames: u32) -> u64 {
        let valid = !info.flags.timestamp_error && info.timestamp != 0;
        let elapsed = now.saturating_sub(self.last_packet);
        let gap = if let Some(prev) = self.next_qpc.filter(|_| valid) {
            let delta = info.timestamp.saturating_sub(prev);
            // Ignore timestamp jitter and implausible jumps after device resets.
            if delta >= HNS / 500 && delta <= elapsed.as_micros() as u64 * 10 + HNS / 10 {
                (delta * RATE + HNS / 2) / HNS
            } else {
                0
            }
        } else if self.idle_sent != 0 {
            // First sound after a silent start, or missing QPC on resume.
            (elapsed.as_micros() as u64 * RATE / 1_000_000).saturating_sub(frames as u64)
        } else {
            0
        };
        self.next_qpc = valid.then(|| info.timestamp.saturating_add(frames as u64 * HNS / RATE));
        self.last_packet = now;
        gap.saturating_sub(std::mem::take(&mut self.idle_sent))
    }
    fn idle(&mut self, now: Duration) -> u64 {
        // Some endpoints deliver no packets at all while the game is silent.
        // Advance the muxer only on empty reads, not after delayed active packets.
        let elapsed = now.saturating_sub(self.last_packet);
        if elapsed < Duration::from_millis(100) {
            return 0;
        }
        let total = (elapsed.as_micros() as u64 - 20_000) * RATE / 1_000_000;
        let n = total.saturating_sub(self.idle_sent);
        self.idle_sent += n;
        n
    }
}

pub(crate) fn record(pid: u32, mut pipe: ChildStdin, stop: Arc<AtomicBool>) -> Result<(), String> {
    let _com = super::Apartment::enter()?;
    let err = |e: wasapi::WasapiError| format!("进程音频采集失败：{e}");
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, 2, None);
    let mut client = AudioClient::new_application_loopback_client(pid, true).map_err(err)?;
    client
        .initialize_client(
            &format,
            Direction::Capture,
            StreamMode::EventsShared {
                autoconvert: true,
                buffer_duration_hns: 1_000_000,
            },
            None,
        )
        .map_err(err)?;
    let signal = client.set_get_eventhandle().map_err(err)?;
    let capture = client.get_audiocaptureclient().map_err(err)?;
    // Up to 2 s / 750 KiB. Never wait for the writer on a capture error:
    // Encoder::drop terminates the child, releasing any outstanding pipe write.
    let (tx, rx) = mpsc::sync_channel(200);
    let queue = Queue(tx);
    let cancelled = stop.clone();
    thread::Builder::new()
        .name("loopback-pipe".into())
        .spawn(move || {
            for chunk in rx {
                if cancelled.load(Ordering::Acquire) || pipe.write_all(&chunk).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| format!("进程音频写入线程创建失败：{e}"))?;
    let mut bytes = Vec::with_capacity(BLOCK);
    let mut clock = Clock::default();
    client.start_stream().map_err(err)?;
    let start = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let _ = signal.wait_for_event(50);
        let mut empty = true;
        while !stop.load(Ordering::Acquire) {
            let Some(n) = capture
                .get_next_packet_size()
                .map_err(err)?
                .filter(|n| *n > 0)
            else {
                break;
            };
            bytes.resize(n as usize * FRAME, 0);
            // read_from_device releases the WASAPI buffer and honors SILENT.
            let (read, info) = capture.read_from_device(&mut bytes).map_err(err)?;
            if read == 0 {
                break;
            }
            empty = false;
            queue.silence(clock.packet(start.elapsed(), info, read))?;
            queue.submit(&bytes[..read as usize * FRAME])?;
        }
        if empty {
            queue.silence(clock.idle(start.elapsed()))?;
        }
    }
    let _ = client.stop_stream();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }
    fn at(n: u64) -> BufferInfo {
        BufferInfo::new(0, 0, (1000 + n) * 10_000)
    }

    #[test]
    fn late_delivery_is_not_silence() {
        let mut c = Clock::default();
        assert_eq!(c.packet(ms(20), at(0), 480), 0);
        assert_eq!(c.packet(ms(184), at(10), 480), 0);
        assert_eq!(c.packet(ms(185), at(20), 480), 0);
        let mut bad = at(100);
        bad.flags.timestamp_error = true;
        assert_eq!(c.packet(ms(186), bad, 480), 0);
        assert_eq!(c.packet(ms(187), at(40), 480), 0);
        assert_eq!(c.packet(ms(197), at(1_000_000), 480), 0);
    }
    #[test]
    fn silence_advances_once_and_preserves_real_gaps() {
        let mut c = Clock::default();
        assert_eq!(c.idle(ms(50)), 0);
        assert_eq!(c.idle(ms(100)) + c.idle(ms(150)), 130 * 48);
        assert_eq!(c.packet(ms(160), at(150), 480), 20 * 48);
        assert_eq!(c.idle(ms(260)), 80 * 48);
        assert_eq!(c.packet(ms(300), at(290), 480), 50 * 48);
        assert_eq!(c.packet(ms(330), at(320), 480), 20 * 48);
    }
    #[test]
    fn backpressure_is_bounded_and_does_not_replace_samples() {
        let (tx, rx) = mpsc::sync_channel(2);
        let q = Queue(tx);
        q.submit(&[41; BLOCK + 1]).unwrap();
        assert!(q.silence(480).unwrap_err().contains("积压"));
        assert_eq!(&*rx.recv().unwrap(), &[41; BLOCK]);
        assert_eq!(&*rx.recv().unwrap(), &[41]);
        drop(rx);
        assert!(q.submit(&[1]).is_err());
    }
}
