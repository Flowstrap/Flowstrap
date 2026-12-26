//! Opt-in UI track for the *window* capture pipeline. Pixels come from our own
//! DIB and the two public WebViews, not from the desktop. No chat surface or
//! caller-selected HWND, file, URL or JS-supplied pixels enter this path.
use super::*;
use std::{
    fs::File,
    io::{Cursor, Write},
    os::windows::io::{AsRawHandle, FromRawHandle},
    process::Command,
    ptr::{null, null_mut},
    sync::atomic::AtomicU32,
};
use webview2_com::{
    CapturePreviewCompletedHandler,
    Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::Win32::{
    System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET},
    UI::Shell::SHCreateMemStream,
};
use windows_sys::Win32::{
    Foundation::{HWND, INVALID_HANDLE_VALUE, POINT, RECT},
    Graphics::Gdi::ClientToScreen,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND},
    System::Pipes::*,
    UI::WindowsAndMessaging::{GetClientRect, GetWindowRect, IsWindowVisible},
};

const RATE: u32 = 20;
const MAX_PREVIEW: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub(in crate::overlay) struct Pill {
    pub player: Player,
    pub hwnd: usize,
    pub width: i32,
    pub height: i32,
    pub pixels: Arc<[u8]>, // top-down premultiplied BGRA
}

fn visible(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe { (IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0).then_some(rect) }
}

fn client(player: Player) -> Option<RECT> {
    let mut r = RECT::default();
    let mut origin = POINT::default();
    unsafe {
        if GetClientRect(player.window(), &mut r) == 0
            || ClientToScreen(player.window(), &mut origin) == 0
            || r.right < 2
            || r.bottom < 2
        {
            return None;
        }
    }
    Some(RECT {
        left: origin.x,
        top: origin.y,
        right: origin.x + r.right,
        bottom: origin.y + r.bottom,
    })
}

struct Frame {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}
impl Frame {
    // Match gfxcapture's scale_aspect transform after a game resize. Never
    // scale or move the actual windows to match a video frame.
    fn composite(&mut self, game: RECT, clip: RECT, pos: (i32, i32), size: (i32, i32), src: &[u8]) {
        let scale = (self.width as f64 / (game.right - game.left) as f64)
            .min(self.height as f64 / (game.bottom - game.top) as f64);
        let center = |max: i32, start: i32, end: i32, anchor: i32| {
            (max as f64 * 0.5 + (anchor as f64 - (start as f64 + end as f64) * 0.5) * scale).round()
                as i32
        };
        let x0 = center(self.width, game.left, game.right, pos.0);
        let y0 = center(self.height, game.top, game.bottom, pos.1);
        let span = |len: i32| (len as f64 * scale).round() as i32;
        let x1 = (x0 + span(size.0))
            .min(self.width)
            .min(x0 + span(clip.right - pos.0));
        let y1 = (y0 + span(size.1))
            .min(self.height)
            .min(y0 + span(clip.bottom - pos.1));
        let left = x0.max(0).max(x0 + span(clip.left - pos.0));
        let top = y0.max(0).max(y0 + span(clip.top - pos.1));
        for y in top..y1 {
            let sy = (((y - y0) as f64 / scale) as i32).min(size.1 - 1);
            for x in left..x1 {
                let sx = (((x - x0) as f64 / scale) as i32).min(size.0 - 1);
                let a = (sy * size.0 + sx) as usize * 4;
                let b = (y * self.width + x) as usize * 4;
                let pixel = &src[a..a + 4];
                if pixel[3] == 0 {
                    continue;
                }
                let dst = &mut self.pixels[b..b + 4];
                if pixel[3] == 255 || dst[3] == 0 {
                    dst.copy_from_slice(pixel);
                } else {
                    let remaining = 255 - u16::from(pixel[3]);
                    for c in 0..4 {
                        dst[c] = pixel[c]
                            .saturating_add(((u16::from(dst[c]) * remaining + 127) / 255) as u8);
                    }
                }
            }
        }
    }
}

// The UI thread only requests a preview and copies the completed PNG out of
// its COM stream. Decode and compositing stay off both UI and hotkey threads.
fn preview(window: &tauri::WebviewWindow) -> Receiver<(i32, i32, Vec<u8>)> {
    let (tx, rx) = mpsc::channel();
    let _ = window.with_webview(move |view| unsafe {
        let controller = view.controller();
        let mut bounds = windows::Win32::Foundation::RECT::default();
        if controller.Bounds(&mut bounds).is_err() {
            return;
        }
        let Ok(core) = controller.CoreWebView2() else {
            return;
        };
        let Some(stream) = SHCreateMemStream(None) else {
            return;
        };
        let output = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            result?;
            let mut size = 0;
            output.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
            if size == 0 || size > MAX_PREVIEW as u64 {
                return Ok(());
            }
            output.Seek(0, STREAM_SEEK_SET, None)?;
            let mut png = vec![0; size as usize];
            let mut read = 0;
            output
                .Read(png.as_mut_ptr().cast(), size as u32, Some(&mut read))
                .ok()?;
            if u64::from(read) == size {
                let _ = tx.send((bounds.left, bounds.top, png));
            }
            Ok(())
        }));
        let _ = core.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        );
    });
    rx
}

fn decode(png: &[u8]) -> Option<Frame> {
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().ok()?;
    let len = reader.output_buffer_size()?;
    if len > MAX_PREVIEW {
        return None;
    }
    let mut bytes = vec![0; len];
    let info = reader.next_frame(&mut bytes).ok()?;
    if info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let stride = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    let mut pixels = Vec::with_capacity(info.width as usize * info.height as usize * 4);
    for pixel in bytes[..info.buffer_size()].chunks_exact(stride) {
        let alpha = pixel.get(3).copied().unwrap_or(255);
        let premul = |c: u8| ((u16::from(c) * u16::from(alpha) + 127) / 255) as u8;
        pixels.extend_from_slice(&[premul(pixel[2]), premul(pixel[1]), premul(pixel[0]), alpha]);
    }
    Some(Frame {
        width: info.width as i32,
        height: info.height as i32,
        pixels,
    })
}

#[derive(Default)]
struct Layer {
    hwnd: usize,
    pending: Option<Receiver<(i32, i32, Vec<u8>)>>,
    last: Option<(i32, i32, Frame)>,
}
impl Layer {
    fn draw(&mut self, window: Option<tauri::WebviewWindow>, game: RECT, frame: &mut Frame) -> bool {
        let Some((window, hwnd, r)) = window.and_then(|w| {
            let h = w.hwnd().ok()?.0;
            Some((w, h, visible(h)?))
        }) else {
            *self = Self::default();
            return false;
        };
        if self.hwnd != hwnd as usize {
            *self = Self {
                hwnd: hwnd as usize,
                ..Self::default()
            };
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok((x, y, png)) => {
                    self.last = decode(&png).map(|pic| (x, y, pic));
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
        if self.pending.is_none() {
            self.pending = Some(preview(&window));
        }
        if let Some((x, y, pic)) = &self.last {
            frame.composite(
                game,
                r,
                (r.left + x, r.top + y),
                (pic.width, pic.height),
                &pic.pixels,
            );
            return true;
        }
        false
    }
}

pub(super) struct Track {
    app: AppHandle,
    player: Player,
    pipe: File,
    path: String,
    size: (i32, i32),
}
impl Track {
    pub fn new(app: &AppHandle, player: Player) -> Result<Self, String> {
        let r = client(player).ok_or("无法获取游戏画面尺寸")?;
        let size = ((r.right - r.left) & !1, (r.bottom - r.top) & !1);
        if i64::from(size.0) * i64::from(size.1) > 16_777_216 {
            return Err("展示模式不支持此分辨率".into());
        }
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = format!(
            r"\\.\pipe\Flowstrap-UI-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_REJECT_REMOTE_CLIENTS | PIPE_NOWAIT,
                1,
                1024 * 1024,
                0,
                0,
                null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(crate::io_error(std::io::Error::last_os_error()));
        }
        Ok(Self {
            app: app.clone(),
            player,
            pipe: unsafe { File::from_raw_handle(handle) },
            path,
            size,
        })
    }
    pub fn configure(&self, cmd: &mut Command, source: &str) -> String {
        let (w, h) = self.size;
        cmd.args([
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &RATE.to_string(),
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-i",
            &self.path,
        ]);
        format!("{source}:width={w}:height={h}:max_framerate=60,hwdownload,format=bgra,setpts=PTS-STARTPTS[game];[game][1:v]overlay=format=rgb:alpha=premultiplied:shortest=1,format=nv12[v]")
    }
    pub fn start(mut self, child: u32, stop: Arc<AtomicBool>) {
        thread::spawn(move || {
            // The pipe is local, write-only and single-client. Send no pixels
            // unless the connecting process is the exact encoder we spawned.
            let h = self.pipe.as_raw_handle();
            let mut pid = 0;
            let deadline = Instant::now() + Duration::from_secs(8);
            unsafe {
                while GetNamedPipeClientProcessId(h, &mut pid) == 0 || pid == 0 {
                    if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                        return;
                    }
                    ConnectNamedPipe(h, null_mut());
                    thread::sleep(Duration::from_millis(10));
                }
                if pid != child || SetNamedPipeHandleState(h, &PIPE_WAIT, null(), null()) == 0 {
                    return;
                }
            }
            let (width, height) = self.size;
            let mut frame = Frame {
                width,
                height,
                pixels: vec![0; (width * height * 4) as usize],
            };
            let mut panels = [Layer::default(), Layer::default()];
            let state = self.app.state::<Overlay>();
            let mut due = Instant::now();
            let mut frame_dirty = false;
            while !stop.load(Ordering::Acquire) {
                if frame_dirty {
                    frame.pixels.fill(0);
                    frame_dirty = false;
                }
                let owner = *lock(&state.target);
                let enabled = lock(&state.settings).prefs.showcase;
                let show = owner == Some(self.player)
                    && enabled
                    && self.player.valid()
                    && self.player.foreground(&self.app);
                if let Some(game) = client(self.player).filter(|_| show) {
                    let pill = lock(&state.capture.pill).clone();
                    if let Some(pill) = pill.filter(|p| p.player == self.player) {
                        if let Some(r) = visible(pill.hwnd as HWND) {
                            frame.composite(
                                game,
                                r,
                                (r.left, r.top),
                                (pill.width, pill.height),
                                &pill.pixels,
                            );
                            frame_dirty = true;
                        }
                    }
                    if panels[0].draw(self.app.get_webview_window("overlay"), game, &mut frame) {
                        frame_dirty = true;
                    }
                    if panels[1].draw(self.app.get_webview_window("island"), game, &mut frame) {
                        frame_dirty = true;
                    }
                } else {
                    panels = [Layer::default(), Layer::default()];
                }
                if self.pipe.write_all(&frame.pixels).is_err() {
                    return;
                }
                due += Duration::from_millis(1000 / u64::from(RATE));
                thread::sleep(due.saturating_duration_since(Instant::now()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_layers_clip_to_player_and_blend_without_black_fringe() {
        let game = RECT {
            left: -200,
            top: 10,
            right: -196,
            bottom: 12,
        };
        let mut frame = Frame {
            width: 4,
            height: 2,
            pixels: vec![0; 32],
        };
        frame.composite(
            game,
            game,
            (-201, 10),
            (2, 1),
            &[1, 2, 3, 255, 0, 0, 180, 255],
        );
        assert_eq!(&frame.pixels[..4], &[0, 0, 180, 255]);
        frame.composite(game, game, (-200, 10), (1, 1), &[80, 0, 0, 128]);
        assert_eq!(&frame.pixels[..4], &[80, 0, 90, 255]);
        assert!(frame.pixels[4..].iter().all(|&b| b == 0));
    }

    #[test]
    fn cropped_webview_origin_does_not_cover_the_whole_game() {
        let game = RECT {
            left: 20,
            top: 15,
            right: 24,
            bottom: 17,
        };
        let drawer = RECT {
            left: 22,
            top: 15,
            right: 24,
            bottom: 17,
        };
        let mut frame = Frame {
            width: 4,
            height: 2,
            pixels: vec![0; 32],
        };
        frame.composite(game, drawer, (23, 15), (2, 2), &[255; 16]);
        for (i, pixel) in frame.pixels.chunks_exact(4).enumerate() {
            assert_eq!(pixel[3], if i % 4 == 3 { 255 } else { 0 });
        }
        assert!(decode(b"not a PNG").is_none());
    }
}
