//! Crisp pixel-aligned vector & SDF chrome icons with process-wide handle caching.
//!
//! Rectangular primitives (`Minimize`, `Maximize`, `Restore`, `Plus`, `SplitPane`, `Hex`)
//! draw directly as exact `Quad` geometry, while diagonal/curved symbols (`Close`,
//! `TabClose`, `Check`, `Search`, `ChevronUp`, `ChevronDown`, `Palette`, `Bookmark`,
//! `Command`, `Compare`) rasterize via anti-aliased SDFs once per `(kind, color, size)`.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, Widget};
use iced::border::Radius;
use iced::widget::image;
use iced::{Background, Border, Color, Element, Length, Point, Rectangle, Size, Theme};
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

struct QuadIcon {
    kind: ChromeIconKind,
    color: Color,
    width: f32,
    height: f32,
}

impl<Message, Renderer> Widget<Message, Theme, Renderer> for QuadIcon
where
    Renderer: renderer::Renderer,
{
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.resolve(
            Length::Fixed(self.width),
            Length::Fixed(self.height),
            Size::ZERO,
        ))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        let cx = b.x + b.width * 0.5;
        let cy = b.y + b.height * 0.5;
        let bg = Background::Color(self.color);

        match self.kind {
            ChromeIconKind::Minimize => {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 5.0).round(), cy.round()),
                            Size::new(10.0, 1.25),
                        ),
                        ..Quad::default()
                    },
                    bg,
                );
            }
            ChromeIconKind::Maximize => {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 4.5).round(), (cy - 4.5).round()),
                            Size::new(9.0, 9.0),
                        ),
                        border: Border {
                            color: self.color,
                            width: 1.25,
                            radius: Radius::from(1.0),
                        },
                        ..Quad::default()
                    },
                    Background::Color(Color::TRANSPARENT),
                );
            }
            ChromeIconKind::Restore => {
                // Back square offset top-right
                let rx = (cx - 2.5).round();
                let ry = (cy - 4.5).round();
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(rx, ry), Size::new(7.0, 1.2)),
                        ..Quad::default()
                    },
                    bg,
                );
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(rx + 5.8, ry), Size::new(1.2, 7.0)),
                        ..Quad::default()
                    },
                    bg,
                );
                // Front outlined window
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 4.5).round(), (cy - 2.5).round()),
                            Size::new(7.0, 7.0),
                        ),
                        border: Border {
                            color: self.color,
                            width: 1.2,
                            radius: Radius::from(1.0),
                        },
                        ..Quad::default()
                    },
                    Background::Color(Color::TRANSPARENT),
                );
            }
            ChromeIconKind::Plus => {
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 4.5).round(), (cy - 0.6).round()),
                            Size::new(9.0, 1.4),
                        ),
                        ..Quad::default()
                    },
                    bg,
                );
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 0.6).round(), (cy - 4.5).round()),
                            Size::new(1.4, 9.0),
                        ),
                        ..Quad::default()
                    },
                    bg,
                );
            }
            ChromeIconKind::SplitPane => {
                let left = (cx - 6.0).round();
                let top = (cy - 5.0).round();
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(Point::new(left, top), Size::new(12.0, 10.0)),
                        border: Border {
                            color: self.color,
                            width: 1.25,
                            radius: Radius::from(1.5),
                        },
                        ..Quad::default()
                    },
                    Background::Color(Color::TRANSPARENT),
                );
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new((cx - 0.6).round(), top + 1.0),
                            Size::new(1.25, 8.0),
                        ),
                        ..Quad::default()
                    },
                    bg,
                );
            }
            ChromeIconKind::Hex => {
                // Crisp `#` octothorpe bars
                let h_len = 9.0;
                let v_len = 9.0;
                let left_bar_x = (cx - 1.8).round();
                let right_bar_x = (cx + 1.4).round();
                let top_bar_y = (cy - 1.8).round();
                let bot_bar_y = (cy + 1.4).round();
                for bx in [left_bar_x, right_bar_x] {
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle::new(
                                Point::new(bx, (cy - v_len * 0.5).round()),
                                Size::new(1.2, v_len),
                            ),
                            ..Quad::default()
                        },
                        bg,
                    );
                }
                for by in [top_bar_y, bot_bar_y] {
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle::new(
                                Point::new((cx - h_len * 0.5).round(), by),
                                Size::new(h_len, 1.2),
                            ),
                            ..Quad::default()
                        },
                        bg,
                    );
                }
            }
            _ => {}
        }
    }
}

pub fn chrome_icon<'a, Message: 'a>(
    kind: ChromeIconKind,
    color: Color,
    width: f32,
    height: f32,
) -> Element<'a, Message> {
    match kind {
        ChromeIconKind::Minimize
        | ChromeIconKind::Maximize
        | ChromeIconKind::Restore
        | ChromeIconKind::Plus
        | ChromeIconKind::SplitPane
        | ChromeIconKind::Hex => Element::new(QuadIcon {
            kind,
            color,
            width,
            height,
        }),
        _ => {
            let px = (width.max(height).round() as u32 * 2).max(24);
            let handle = cached_sdf_handle(kind, px, color);
            image(handle)
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .into()
        }
    }
}

fn rasterize_sdf_icon(kind: ChromeIconKind, px: u32, color: Color) -> image::Handle {
    let mut rgba = vec![0u8; (px * px * 4) as usize];
    let s = px as f32;
    let half = s * 0.5;
    let r = (color.r * 255.0).round() as u8;
    let g = (color.g * 255.0).round() as u8;
    let b = (color.b * 255.0).round() as u8;

    for y in 0..px {
        for x in 0..px {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let d = match kind {
                ChromeIconKind::Close => {
                    let arm = s * 0.34;
                    let sw = (s / 24.0) * 0.90;
                    let d1 = sd_seg(fx, fy, half - arm, half - arm, half + arm, half + arm) - sw;
                    let d2 = sd_seg(fx, fy, half + arm, half - arm, half - arm, half + arm) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::TabClose => {
                    let arm = s * 0.27;
                    let sw = (s / 24.0) * 0.85;
                    let d1 = sd_seg(fx, fy, half - arm, half - arm, half + arm, half + arm) - sw;
                    let d2 = sd_seg(fx, fy, half + arm, half - arm, half - arm, half + arm) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::Check => {
                    let sw = (s / 24.0) * 1.05;
                    let d1 = sd_seg(fx, fy, s * 0.22, s * 0.54, s * 0.41, s * 0.72) - sw;
                    let d2 = sd_seg(fx, fy, s * 0.41, s * 0.72, s * 0.79, s * 0.29) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::Search => {
                    let sw = (s / 24.0) * 1.0;
                    let cx = s * 0.42;
                    let cy = s * 0.42;
                    let radius = s * 0.23;
                    let ring = (((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() - radius).abs() - sw;
                    let handle = sd_seg(fx, fy, s * 0.59, s * 0.59, s * 0.82, s * 0.82) - sw;
                    ring.min(handle)
                }
                ChromeIconKind::ChevronUp => {
                    let sw = (s / 24.0) * 1.0;
                    let d1 = sd_seg(fx, fy, s * 0.26, s * 0.62, half, s * 0.36) - sw;
                    let d2 = sd_seg(fx, fy, half, s * 0.36, s * 0.74, s * 0.62) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::ChevronDown => {
                    let sw = (s / 24.0) * 1.0;
                    let d1 = sd_seg(fx, fy, s * 0.26, s * 0.38, half, s * 0.64) - sw;
                    let d2 = sd_seg(fx, fy, half, s * 0.64, s * 0.74, s * 0.38) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::ChevronRight => {
                    let sw = (s / 24.0) * 1.0;
                    let d1 = sd_seg(fx, fy, s * 0.38, s * 0.26, s * 0.64, half) - sw;
                    let d2 = sd_seg(fx, fy, s * 0.64, half, s * 0.38, s * 0.74) - sw;
                    d1.min(d2)
                }
                ChromeIconKind::Palette => {
                    // Clean contrast circle (half-filled theme disc)
                    let sw = (s / 24.0) * 0.95;
                    let radius = s * 0.34;
                    let dist = ((fx - half).powi(2) + (fy - half).powi(2)).sqrt();
                    let ring = (dist - radius).abs() - sw;
                    if fx >= half {
                        ring.min(dist - radius)
                    } else {
                        ring
                    }
                }
                ChromeIconKind::Bookmark => {
                    // Clean bookmark outline ribbon
                    let sw = (s / 24.0) * 0.95;
                    let left = s * 0.29;
                    let right = s * 0.71;
                    let top = s * 0.18;
                    let bot = s * 0.82;
                    let notch = s * 0.64;
                    let t = sd_seg(fx, fy, left, top, right, top) - sw;
                    let l = sd_seg(fx, fy, left, top, left, bot) - sw;
                    let r_edge = sd_seg(fx, fy, right, top, right, bot) - sw;
                    let bl = sd_seg(fx, fy, left, bot, half, notch) - sw;
                    let br = sd_seg(fx, fy, half, notch, right, bot) - sw;
                    t.min(l).min(r_edge).min(bl).min(br)
                }
                ChromeIconKind::Command => {
                    // Terminal/command prompt `>_`
                    let sw = (s / 24.0) * 0.95;
                    let c1 = sd_seg(fx, fy, s * 0.21, s * 0.29, s * 0.44, s * 0.48) - sw;
                    let c2 = sd_seg(fx, fy, s * 0.44, s * 0.48, s * 0.21, s * 0.67) - sw;
                    let bar = sd_seg(fx, fy, s * 0.49, s * 0.71, s * 0.80, s * 0.71) - sw;
                    c1.min(c2).min(bar)
                }
                ChromeIconKind::Compare => {
                    // Opposing horizontal diff arrows
                    let sw = (s / 24.0) * 0.95;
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
                _ => 10.0,
            };
            let cov = (0.5 - d / 1.1).clamp(0.0, 1.0);
            let alpha = (cov * color.a * 255.0).round() as u8;
            let idx = ((y * px + x) * 4) as usize;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = alpha;
        }
    }
    image::Handle::from_rgba(px, px, rgba)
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
