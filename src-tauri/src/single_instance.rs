//! Single-instance guard and protocol URL forwarding so opening `roblox://`
//! links from a browser reuses the running Flowstrap instance instead of
//! spawning a duplicate launcher window.

use crate::protocol;
use tauri::AppHandle;

const MAX_MESSAGE_BYTES: usize = 4096;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum IncomingMessage {
    ActivateOnly,
    Protocol(Result<String, String>),
}

fn encode_payload(result: &Result<Option<String>, String>) -> String {
    match result {
        Ok(None) => String::new(),
        Ok(Some(uri)) => format!("OK:{uri}"),
        Err(message) => format!("ERR:{message}"),
    }
}

fn decode_payload(raw: &str) -> IncomingMessage {
    let trimmed = raw.trim_matches('\0');
    if trimmed.is_empty() {
        return IncomingMessage::ActivateOnly;
    }
    if let Some(uri) = trimmed.strip_prefix("OK:") {
        // Always re-validate on the receiving instance so no local writer can
        // bypass `protocol::parse`.
        return IncomingMessage::Protocol(protocol::parse(uri));
    }
    if let Some(err) = trimmed.strip_prefix("ERR:") {
        let message = if err.is_empty() || err.len() > 256 {
            "无法识别或不受支持的 roblox:// 链接。".to_string()
        } else {
            err.to_string()
        };
        return IncomingMessage::Protocol(Err(message));
    }
    IncomingMessage::ActivateOnly
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use std::thread;
    use std::time::Duration;
    use tauri::{Emitter, Manager};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
        GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, ReadFile, WriteFile, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
        PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;

    pub(crate) struct InstanceGuard(HANDLE);

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn user_scope_tag() -> String {
        let mut hash: u64 = 0xcbf29ce484222325;
        for key in ["USERDOMAIN", "USERNAME"] {
            if let Some(val) = std::env::var_os(key) {
                for byte in val.to_string_lossy().as_bytes() {
                    hash ^= u64::from(byte.to_ascii_lowercase());
                    hash = hash.wrapping_mul(0x100000001b3);
                }
            }
            hash ^= b'\\' as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("{hash:016x}")
    }

    fn to_wide(value: &str) -> Vec<u16> {
        OsStr::new(value).encode_wide().chain(Some(0)).collect()
    }

    fn mutex_name() -> String {
        format!("Local\\Flowstrap_SingleInstance_{}", user_scope_tag())
    }

    fn pipe_name() -> String {
        format!(r"\\.\pipe\Flowstrap_SingleInstance_{}", user_scope_tag())
    }

    fn forward_to_primary(payload: &str) -> bool {
        let wide_pipe = to_wide(&pipe_name());
        let bytes = payload.as_bytes();
        let len = bytes.len().min(MAX_MESSAGE_BYTES);

        for _ in 0..20 {
            let handle = unsafe {
                CreateFileW(
                    wide_pipe.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    ptr::null(),
                    OPEN_EXISTING,
                    0,
                    ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE {
                let mut written = 0u32;
                let ok = unsafe {
                    let w = WriteFile(
                        handle,
                        bytes.as_ptr(),
                        len as u32,
                        &mut written,
                        ptr::null_mut(),
                    );
                    let _ = FlushFileBuffers(handle);
                    CloseHandle(handle);
                    w != 0
                };
                if ok {
                    return true;
                }
            } else {
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_BUSY {
                    unsafe {
                        WaitNamedPipeW(wide_pipe.as_ptr(), 150);
                    }
                    continue;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    }

    pub(crate) fn acquire_or_forward() -> Option<InstanceGuard> {
        let wide_mutex = to_wide(&mutex_name());
        let handle = unsafe { CreateMutexW(ptr::null(), 0, wide_mutex.as_ptr()) };
        if handle.is_null() {
            // Fail open rather than blocking launch if OS mutex creation fails unexpectedly.
            return Some(InstanceGuard(ptr::null_mut()));
        }
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            unsafe {
                CloseHandle(handle);
            }
            let payload = encode_payload(&protocol::startup());
            let _ = forward_to_primary(&payload);
            return None;
        }
        Some(InstanceGuard(handle))
    }

    pub(crate) fn start_listener(app: AppHandle) {
        let wide_pipe = to_wide(&pipe_name());
        thread::spawn(move || loop {
            let pipe = unsafe {
                CreateNamedPipeW(
                    wide_pipe.as_ptr(),
                    PIPE_ACCESS_INBOUND,
                    PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT,
                    1,
                    0,
                    MAX_MESSAGE_BYTES as u32,
                    0,
                    ptr::null(),
                )
            };
            if pipe == INVALID_HANDLE_VALUE {
                thread::sleep(Duration::from_millis(300));
                continue;
            }
            let connected = unsafe {
                ConnectNamedPipe(pipe, ptr::null_mut()) != 0
                    || GetLastError() == ERROR_PIPE_CONNECTED
            };
            if connected {
                let mut buffer = vec![0u8; MAX_MESSAGE_BYTES];
                let mut read = 0u32;
                let ok = unsafe {
                    ReadFile(
                        pipe,
                        buffer.as_mut_ptr(),
                        buffer.len() as u32,
                        &mut read,
                        ptr::null_mut(),
                    ) != 0
                };
                if ok {
                    let text = String::from_utf8_lossy(&buffer[..read as usize]);
                    handle_incoming(&app, decode_payload(&text));
                } else {
                    handle_incoming(&app, IncomingMessage::ActivateOnly);
                }
                unsafe {
                    DisconnectNamedPipe(pipe);
                }
            }
            unsafe {
                CloseHandle(pipe);
            }
        });
    }

    fn handle_incoming(app: &AppHandle, message: IncomingMessage) {
        match message {
            IncomingMessage::ActivateOnly => crate::tray::show(app),
            IncomingMessage::Protocol(result) => {
                let state = app.state::<crate::RuntimeState>();
                let event_payload: Result<bool, String> = match result {
                    Ok(uri) => {
                        *crate::lock(&state.pending_protocol) = Some(Ok(uri));
                        Ok(true)
                    }
                    Err(error) => {
                        *crate::lock(&state.pending_protocol) = None;
                        Err(error)
                    }
                };

                // Keep an existing hidden window in the tray. Its frontend is
                // still alive and can consume the launch event, after which
                // launch completion releases the window and its WebView2.
                // When the window was already destroyed, recreate it so the
                // normal hydrate path can consume pending_protocol.
                if app.get_webview_window("main").is_none() {
                    crate::tray::show(app);
                } else {
                    let _ = app.emit("flowstrap:protocol-launch", event_payload);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use tauri::AppHandle;

    pub(crate) struct InstanceGuard;

    pub(crate) fn acquire_or_forward() -> Option<InstanceGuard> {
        Some(InstanceGuard)
    }

    pub(crate) fn start_listener(_app: AppHandle) {}
}

pub(crate) use platform::{acquire_or_forward, start_listener};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrip_revalidates_protocol_uri() {
        let ok_uri = "roblox://spotlight/roblox-replay".to_string();
        let encoded = encode_payload(&Ok(Some(ok_uri.clone())));
        assert_eq!(decode_payload(&encoded), IncomingMessage::Protocol(Ok(ok_uri)));

        assert_eq!(
            decode_payload(&encode_payload(&Ok(None))),
            IncomingMessage::ActivateOnly
        );

        let err_encoded = encode_payload(&Err("bad link".into()));
        assert_eq!(
            decode_payload(&err_encoded),
            IncomingMessage::Protocol(Err("bad link".into()))
        );

        // Tampered payload sent over pipe is still rejected by `protocol::parse`.
        assert!(matches!(
            decode_payload("OK:roblox://placeId=1\" --evil"),
            IncomingMessage::Protocol(Err(_))
        ));
    }
}
