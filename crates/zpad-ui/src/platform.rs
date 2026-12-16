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
