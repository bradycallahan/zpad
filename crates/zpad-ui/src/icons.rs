//! Crisp, mathematically symmetric vector chrome icons with process-wide handle caching.
//!
//! Every symbol rasterizes via 4x supersampled anti-aliased signed-distance functions (SDF)
//! around exact buffer center `(half, half)`, guaranteeing equal arm lengths, balanced stroke
//! weights, and zero DPI-rounding lopsidedness across all display scales.

use iced::widget::image;
use iced::{Color, Element, Length};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ChromeIconKind {
    Minimize = 0,
    Maximize = 1,
    Restore = 2,
    Close = 3,
    TabClose = 4,
    Plus = 5,
    Check = 6,
    Search = 7,
    ChevronUp = 8,
    ChevronDown = 9,
    SplitPane = 10,
    Palette = 11,
    Bookmark = 12,
    Command = 13,
    Compare = 14,
    Hex = 15,
    ChevronRight = 16,
}

type IconCacheMap = HashMap<(u8, u32, u32), image::Handle>;

static ICON_CACHE: OnceLock<Mutex<IconCacheMap>> = OnceLock::new();

fn pack_rgba(color: Color) -> u32 {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let a = (color.a.clamp(0.0, 1.0) * 255.0).round() as u32;
    (r << 24) | (g << 16) | (b << 8) | a
}

fn cached_sdf_handle(kind: ChromeIconKind, px: u32, color: Color) -> image::Handle {
    let key = (kind as u8, pack_rgba(color), px);
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(existing) = guard.get(&key)
    {
        return existing.clone();
    }
    let handle = rasterize_sdf_icon(kind, px, color);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 256 {
            guard.clear();
        }
        guard.insert(key, handle.clone());
    }
    handle
}

pub fn chrome_icon<'a, Message: 'a>(
    kind: ChromeIconKind,
    color: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    let px = (width.max(height).round() as u32 * 4).max(48);
    let handle = cached_sdf_handle(kind, px, color);
    image(handle)
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .into()
}

fn rasterize_sdf_bytes(kind: ChromeIconKind, px: u32, color: Color) -> Vec<u8> {
    let mut rgba = vec![0u8; (px * px * 4) as usize];
    let s = px as f32;
    let half = s * 0.5;
    let aa = (s / 24.0).clamp(1.2, 2.8);
    let r = (color.r * 255.0).round() as u8;
    let g = (color.g * 255.0).round() as u8;
    let b = (color.b * 255.0).round() as u8;

    for y in 0..px {
        for x in 0..px {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let d = match kind {
                ChromeIconKind::Minimize => {
                    let sw = s * 0.045;
                    sd_box(fx, fy, half, half, s * 0.28, sw)
                }
                ChromeIconKind::Maximize => {
                    let sw = s * 0.044;
                    sd_rounded_box(fx, fy, half, half, s * 0.28, s * 0.28, s * 0.05).abs() - sw
                }
                ChromeIconKind::Restore => {
                    let sw = s * 0.042;
                    let hw = s * 0.21;
                    let off = s * 0.09;
                    let rad = s * 0.04;
                    let front_box = sd_rounded_box(fx, fy, half - off, half + off, hw, hw, rad);
                    let front_stroke = front_box.abs() - sw;
                    let back_stroke =
                        (sd_rounded_box(fx, fy, half + off, half - off, hw, hw, rad).abs() - sw)
                            .max(-(front_box - sw));
                    front_stroke.min(back_stroke)
                }
                ChromeIconKind::Close => {
                    let arm = s * 0.30;
                    let sw = s * 0.042;
                    let d1 = sd_seg(fx, fy, half - arm, half - arm, half + arm, half + arm) - sw;
                    let d2 = sd_seg(fx, fy, half + arm, half - arm, half - arm, half + arm) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::TabClose => {
                    let arm = s * 0.24;
                    let sw = s * 0.042;
                    let d1 = sd_seg(fx, fy, half - arm, half - arm, half + arm, half + arm) - sw;
                    let d2 = sd_seg(fx, fy, half + arm, half - arm, half - arm, half + arm) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::Plus => {
                    let arm = s * 0.29;
                    let sw = s * 0.042;
                    let h = sd_box(fx, fy, half, half, arm, sw);
                    let v = sd_box(fx, fy, half, half, sw, arm);
                    h.min(v)
                }
                ChromeIconKind::Check => {
                    let sw = s * 0.048;
                    let d1 = sd_seg(fx, fy, s * 0.22, s * 0.54, s * 0.41, s * 0.72) - sw;
                    let d2 = sd_seg(fx, fy, s * 0.41, s * 0.72, s * 0.78, s * 0.29) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::Search => {
                    let sw = s * 0.042;
                    let cx = s * 0.42;
                    let cy = s * 0.42;
                    let radius = s * 0.23;
                    let ring = (((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - radius).abs() - sw;
                    let handle = sd_seg(fx, fy, s * 0.59, s * 0.59, s * 0.81, s * 0.81) - sw;
                    ring.min(handle)
                }
                ChromeIconKind::ChevronUp => {
                    let sw = s * 0.044;
                    let dx = s * 0.24;
                    let dy = s * 0.13;
                    let d1 = sd_seg(fx, fy, half - dx, half + dy, half, half - dy) - sw;
                    let d2 = sd_seg(fx, fy, half, half - dy, half + dx, half + dy) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::ChevronDown => {
                    let sw = s * 0.044;
                    let dx = s * 0.24;
                    let dy = s * 0.13;
                    let d1 = sd_seg(fx, fy, half - dx, half - dy, half, half + dy) - sw;
                    let d2 = sd_seg(fx, fy, half, half + dy, half + dx, half - dy) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::ChevronRight => {
                    let sw = s * 0.044;
                    let dx = s * 0.13;
                    let dy = s * 0.24;
                    let d1 = sd_seg(fx, fy, half - dx, half - dy, half + dx, half) - sw;
                    let d2 = sd_seg(fx, fy, half + dx, half, half - dx, half + dy) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::SplitPane => {
                    let sw = s * 0.042;
                    let outer =
                        sd_rounded_box(fx, fy, half, half, s * 0.34, s * 0.28, s * 0.06).abs() - sw;
                    let mid = sd_box(fx, fy, half, half, sw, s * 0.28);
                    outer.min(mid)
                }
                ChromeIconKind::Palette => {
                    let sw = s * 0.042;
                    let radius = s * 0.32;
                    let dist = ((fx - half).powi(2) + (fy - half).powi(2)).sqrt();
                    let ring = (dist - radius).abs() - sw;
                    let right_half = (dist - radius).max(half - fx);
                    ring.min(right_half)
                }
                ChromeIconKind::Bookmark => {
                    let sw = s * 0.042;
                    let dx = s * 0.21;
                    let top = s * 0.18;
                    let bot = s * 0.82;
                    let notch = s * 0.64;
                    let t = sd_seg(fx, fy, half - dx, top, half + dx, top) - sw;
                    let l = sd_seg(fx, fy, half - dx, top, half - dx, bot) - sw;
                    let r_edge = sd_seg(fx, fy, half + dx, top, half + dx, bot) - sw;
                    let bl = sd_seg(fx, fy, half - dx, bot, half, notch) - sw;
                    let br = sd_seg(fx, fy, half, notch, half + dx, bot) - sw;
                    t.min(l).min(r_edge).min(bl).min(br)
                }
                ChromeIconKind::Command => {
                    let sw = s * 0.042;
                    let c1 = sd_seg(fx, fy, s * 0.20, s * 0.30, s * 0.42, s * 0.49) - sw;
                    let c2 = sd_seg(fx, fy, s * 0.42, s * 0.49, s * 0.20, s * 0.68) - sw;
                    let bar = sd_box(fx, fy, s * 0.64, s * 0.70, s * 0.16, sw);
                    c1.min(c2).min(bar)
                }
                ChromeIconKind::Compare => {
                    let sw = s * 0.042;
                    let y1 = s * 0.33;
                    let y2 = s * 0.67;
                    let top_shaft = sd_seg(fx, fy, s * 0.20, y1, s * 0.78, y1) - sw;
                    let top_a1 = sd_seg(fx, fy, s * 0.63, y1 - s * 0.13, s * 0.80, y1) - sw;
                    let top_a2 = sd_seg(fx, fy, s * 0.63, y1 + s * 0.13, s * 0.80, y1) - sw;
                    let bot_shaft = sd_seg(fx, fy, s * 0.22, y2, s * 0.80, y2) - sw;
                    let bot_a1 = sd_seg(fx, fy, s * 0.37, y2 - s * 0.13, s * 0.20, y2) - sw;
                    let bot_a2 = sd_seg(fx, fy, s * 0.37, y2 + s * 0.13, s * 0.20, y2) - sw;
                    top_shaft
                        .min(top_a1)
                        .min(top_a2)
                        .min(bot_shaft)
                        .min(bot_a1)
                        .min(bot_a2)
                }
                ChromeIconKind::Hex => {
                    let sw = s * 0.040;
                    let off = s * 0.125;
                    let arm = s * 0.29;
                    let v1 = sd_box(fx, fy, half - off, half, sw, arm);
                    let v2 = sd_box(fx, fy, half + off, half, sw, arm);
                    let h1 = sd_box(fx, fy, half, half - off, arm, sw);
                    let h2 = sd_box(fx, fy, half, half + off, arm, sw);
                    v1.min(v2).min(h1).min(h2)
                }
            };
            let cov = (0.5 - d / aa).clamp(0.0, 1.0);
            let alpha = (cov * color.a * 255.0).round() as u8;
            let idx = ((y * px + x) * 4) as usize;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = alpha;
        }
    }
    rgba
}

fn rasterize_sdf_icon(kind: ChromeIconKind, px: u32, color: Color) -> image::Handle {
    image::Handle::from_rgba(px, px, rasterize_sdf_bytes(kind, px, color))
}

fn sd_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32) -> f32 {
    let dx = (px - cx).abs() - hw;
    let dy = (py - cy).abs() - hh;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)
}

fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    sd_box(px, py, cx, cy, (hw - r).max(0.0), (hh - r).max(0.0)) - r
}

fn sd_seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 0.0 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_4way_symmetric(kind: ChromeIconKind) {
        let px = 56u32;
        let rgba = rasterize_sdf_bytes(kind, px, Color::WHITE);
        let alpha = |x: u32, y: u32| rgba[((y * px + x) * 4 + 3) as usize];
        for y in 0..px {
            for x in 0..px {
                let mx = px - 1 - x;
                let my = px - 1 - y;
                assert_eq!(
                    alpha(x, y),
                    alpha(mx, y),
                    "left-right asymmetry at ({x},{y})"
                );
                assert_eq!(
                    alpha(x, y),
                    alpha(x, my),
                    "top-bottom asymmetry at ({x},{y})"
                );
                assert_eq!(alpha(x, y), alpha(y, x), "diagonal asymmetry at ({x},{y})");
            }
        }
    }

    #[test]
    fn symmetric_chrome_icons_are_pixel_identical_across_axes() {
        assert_4way_symmetric(ChromeIconKind::Plus);
        assert_4way_symmetric(ChromeIconKind::Hex);
        assert_4way_symmetric(ChromeIconKind::Maximize);
        assert_4way_symmetric(ChromeIconKind::Close);
        assert_4way_symmetric(ChromeIconKind::TabClose);
    }
}
