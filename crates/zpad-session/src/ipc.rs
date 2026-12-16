//! Single-instance IPC handoff (`\\.\pipe\zpad-...` on Windows).
//!
//! When a second `zpad <files>` process launches without `--new-window`, it forwards
//! its file paths over a per-user Windows Named Pipe to the running primary instance
//! and grants foreground activation permission before exiting.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::mpsc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IpcPayload {
    pub paths: Vec<PathBuf>,
}

#[cfg(windows)]
fn pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .unwrap_or_else(|_| "default".to_owned())
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect::<String>();
    format!(r"\\.\pipe\zpad-ipc-{user}-v1")
}

/// Try forwarding `paths` to an already-running Zpad instance.
///
/// Returns `true` if the primary instance received the handoff.
#[cfg(windows)]
pub fn try_forward_to_running(paths: &[PathBuf]) -> bool {
    use std::fs::OpenOptions;
    use std::io::Write;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

    let name = pipe_name();
    let Ok(mut pipe) = OpenOptions::new().write(true).open(&name) else {
        return false;
    };

    let payload = IpcPayload {
        paths: paths.to_vec(),
    };
    let Ok(mut json) = serde_json::to_vec(&payload) else {
        return false;
    };
    json.push(b'\n');
    if pipe.write_all(&json).is_err() {
        return false;
    }
    let _ = pipe.flush();
    // SAFETY: ASFW_ANY allows the running primary Zpad instance to bring itself forward.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    true
}

#[cfg(not(windows))]
pub fn try_forward_to_running(_paths: &[PathBuf]) -> bool {
    false
}

/// Spawn a background listener thread that yields incoming file-open paths from secondary launches.
#[cfg(windows)]
pub fn spawn_ipc_listener() -> Option<mpsc::Receiver<Vec<PathBuf>>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    let (tx, rx) = mpsc::channel();
    let wide_name: Vec<u16> = OsStr::new(&pipe_name())
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    std::thread::Builder::new()
        .name("zpad-ipc".to_owned())
        .spawn(move || {
            loop {
                // SAFETY: `wide_name` is null-terminated UTF-16 and lives across the call.
                let handle = unsafe {
                    CreateNamedPipeW(
                        wide_name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        PIPE_UNLIMITED_INSTANCES,
                        4096,
                        4096,
                        0,
                        std::ptr::null(),
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    std::thread::sleep(std::time::Duration::from_millis(250));
                    continue;
                }

                // SAFETY: `handle` is a valid named pipe server handle.
                let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
                let ok = connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                if ok {
                    let mut buf = [0u8; 8192];
                    let mut bytes_read = 0u32;
                    let mut acc = Vec::new();
                    loop {
                        // SAFETY: `buf` is valid for `buf.len()` bytes.
                        let r = unsafe {
                            ReadFile(
                                handle,
                                buf.as_mut_ptr(),
                                buf.len() as u32,
                                &mut bytes_read,
                                std::ptr::null_mut(),
                            )
                        };
                        if r == 0 || bytes_read == 0 {
                            break;
                        }
                        acc.extend_from_slice(&buf[..bytes_read as usize]);
                        if acc.contains(&b'\n') {
                            break;
                        }
                    }
                    if let Ok(payload) = serde_json::from_slice::<IpcPayload>(acc.trim_ascii())
                        && tx.send(payload.paths).is_err()
                    {
                        unsafe {
                            DisconnectNamedPipe(handle);
                            CloseHandle(handle);
                        }
                        break;
                    }
                }
                // SAFETY: release client and pipe handle before waiting for next connection.
                unsafe {
                    DisconnectNamedPipe(handle);
                    CloseHandle(handle);
                }
            }
        })
        .ok()?;

    Some(rx)
}

#[cfg(not(windows))]
pub fn spawn_ipc_listener() -> Option<mpsc::Receiver<Vec<PathBuf>>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_payload_roundtrip() {
        let p = IpcPayload {
            paths: vec![PathBuf::from(r"D:\logs\app.log")],
        };
        let bytes = serde_json::to_vec(&p).unwrap();
        let decoded: IpcPayload = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(decoded.paths, p.paths);
    }
}
