//! Two independent WASAPI paths: per-session volume and process-only recording.
//! There is deliberately no default-device loopback or microphone fallback.
use serde_json::{json, Value};
use windows::{
    core::Interface,
    Win32::{Media::Audio::*, System::Com::*},
};

struct Apartment;
impl Apartment {
    fn enter() -> Result<Self, String> {
        wasapi::initialize_mta().ok().map_err(|e| e.to_string())?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            wasapi::deinitialize();
        }
    }
}

pub(super) fn session(pid: u32, volume: Option<u8>, muted: Option<bool>) -> Result<Value, String> {
    let _com = Apartment::enter()?;
    let result = || -> windows::core::Result<Option<Value>> {
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let devices = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut result = None;
            for i in 0..devices.GetCount()? {
                let Ok(manager) = devices
                    .Item(i)
                    .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
                else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                for j in 0..sessions.GetCount()? {
                    let Ok(s) = sessions
                        .GetSession(j)
                        .and_then(|s| s.cast::<IAudioSessionControl2>())
                    else {
                        continue;
                    };
                    if s.GetProcessId().ok() != Some(pid)
                        || s.GetState()? == AudioSessionStateExpired
                    {
                        continue;
                    }
                    let mixer: ISimpleAudioVolume = s.cast()?;
                    if let Some(level) = volume {
                        mixer
                            .SetMasterVolume(f32::from(level.min(100)) / 100., std::ptr::null())?;
                    }
                    if let Some(mute) = muted {
                        mixer.SetMute(mute, std::ptr::null())?;
                    }
                    result = Some(
                        json!({"volume":(100.*mixer.GetMasterVolume()?).round() as u8,"muted":mixer.GetMute()?.as_bool()}),
                    );
                }
            }
            Ok(result)
        }
    };
    result()
        .map_err(|e| e.to_string())?
        .ok_or("尚未找到 Player 音频会话".into())
}

mod loopback;
pub(super) use loopback::record as loopback;

/// Play a quiet, continuous reference in this process only. Always stop on unwind.
#[cfg(test)]
pub(super) fn reference_tone() -> impl Drop {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread,
    };
    use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
    struct Tone(Arc<AtomicBool>, Option<thread::JoinHandle<()>>);
    impl Drop for Tone {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            let _ = self.1.take().unwrap().join();
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let done = stop.clone();
    let (ready, started) = std::sync::mpsc::channel();
    let task = thread::spawn(move || {
        let _com = Apartment::enter().unwrap();
        let device = DeviceEnumerator::new()
            .unwrap()
            .get_default_device(Direction::Render)
            .unwrap();
        let mut client = device.get_iaudioclient().unwrap();
        client
            .initialize_client(
                &WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None),
                Direction::Render,
                StreamMode::EventsShared {
                    autoconvert: true,
                    buffer_duration_hns: 1_000_000,
                },
                None,
            )
            .unwrap();
        let event = client.set_get_eventhandle().unwrap();
        let render = client.get_audiorenderclient().unwrap();
        // 400 Hz at -46 dBFS. The 120-frame period divides the analysis window.
        let mut samples = (0..120)
            .map(|i| (std::f32::consts::TAU * i as f32 / 120.).sin() * 0.005)
            .cycle();
        let mut fill = || {
            let n = client.get_available_space_in_frames().unwrap();
            if n == 0 {
                return;
            }
            let mut data = Vec::with_capacity(n as usize * 8);
            for _ in 0..n {
                let sample = samples.next().unwrap().to_le_bytes();
                data.extend(sample);
                data.extend(sample);
            }
            render.write_to_device(&data, None).unwrap();
        };
        fill();
        client.start_stream().unwrap();
        ready.send(()).unwrap();
        while !done.load(Ordering::Acquire) {
            event.wait_for_event(1000).unwrap();
            fill();
        }
        client.stop_stream().unwrap();
    });
    started.recv().unwrap();
    Tone(stop, Some(task))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Windows output endpoint"]
    fn change_only_own_test_session() {
        use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
        let _com = Apartment::enter().unwrap();
        let device = DeviceEnumerator::new()
            .unwrap()
            .get_default_device(Direction::Render)
            .unwrap();
        let mut client = device.get_iaudioclient().unwrap();
        let format = WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None);
        client
            .initialize_client(
                &format,
                Direction::Render,
                StreamMode::EventsShared {
                    autoconvert: true,
                    buffer_duration_hns: 0,
                },
                None,
            )
            .unwrap();
        let _event = client.set_get_eventhandle().unwrap();
        let render = client.get_audiorenderclient().unwrap();
        let n = client.get_buffer_size().unwrap() as usize;
        render.write_to_device(&vec![0; n * 8], None).unwrap();
        client.start_stream().unwrap();
        let pid = std::process::id();
        let old = session(pid, None, None).unwrap();
        let changed = session(pid, Some(37), Some(true));
        let restored = session(
            pid,
            Some(old["volume"].as_u64().unwrap() as u8),
            old["muted"].as_bool(),
        );
        client.stop_stream().unwrap();
        assert_eq!(restored.unwrap(), old);
        assert_eq!(changed.unwrap(), json!({"volume":37,"muted":true}));
        assert!(session(0xffff_ffff, None, None).is_err());
    }
}
