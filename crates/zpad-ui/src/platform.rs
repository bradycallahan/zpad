//! Platform-isolated native window styling hooks (`#[cfg(windows)]` DWM corners & border).

use iced::Color;
use iced::window::Window;

/// Apply native Windows 11 rounded corners (`DWMWCP_ROUND`) and theme-matched border color.
#[cfg(windows)]
pub fn apply_window_chrome(handle: &dyn Window, border_color: Color, rounded: bool) {
    use iced::window::raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
        DwmSetWindowAttribute,
    };

    let Ok(raw) = handle.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = raw.as_raw() else {
        return;
    };

    let hwnd = win32.hwnd.get() as HWND;
    let corner_pref: u32 = if rounded {
        DWMWCP_ROUND as u32
    } else {
        DWMWCP_DONOTROUND as u32
    };
    let r = (border_color.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (border_color.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (border_color.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    // Win32 COLORREF is `0x00BBGGRR`.
    let colorref: u32 = (b << 16) | (g << 8) | r;

    // SAFETY: `hwnd` is a valid top-level window handle borrowed from the live winit window.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corner_pref).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&raw const colorref).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[cfg(not(windows))]
pub fn apply_window_chrome(_handle: &dyn Window, _border_color: Color, _rounded: bool) {}

/// Send `path` to the Windows Recycle Bin (`SHFileOperationW`), or unlink on other OSes.
#[cfg(windows)]
pub fn move_to_recycle_bin(path: &std::path::Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    let wide_double_null: Vec<u16> = OsStr::new(path.as_os_str())
        .encode_wide()
        .chain([0u16, 0u16])
        .collect();

    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: wide_double_null.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };

    // SAFETY: `wide_double_null` is double-NUL terminated UTF-16 and outlives `SHFileOperationW`.
    let rc = unsafe { SHFileOperationW(&raw mut op) };
    if rc == 0 {
        Ok(())
    } else {
        Err(format!("Windows Shell Recycle Bin error (code {rc})"))
    }
}

#[cfg(not(windows))]
pub fn move_to_recycle_bin(path: &std::path::Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

/// Open an external `http://`/`https://` URL or HTML print file using the system default handler.
pub fn open_external(target: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .args(["/c", "start", "", target])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(target).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}
