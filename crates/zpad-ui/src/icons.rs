//! Crisp pixel-aligned vector chrome icons with zero extra dependencies.
//!
//! Draws `Minimize`, `Maximize`, and `Plus` via exact `Quad` primitives, and
//! anti-aliased diagonal `Close` / `TabClose` marks via pure-Rust SDF RGBA icons.

use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::widget::{Tree, Widget};
use iced::widget::image;
use iced::{Background, Border, Color, Element, Length, Point, Rectangle, Size, Theme};

#[derive(Debug, Clone, Copy)]
pub enum ChromeIconKind {
    Minimize,
    Maximize,
    Close,
    TabClose,
    Plus,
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
                            ..Border::default()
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
            ChromeIconKind::Close | ChromeIconKind::TabClose => {}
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
        ChromeIconKind::Close | ChromeIconKind::TabClose => {
            let stroke = if matches!(kind, ChromeIconKind::Close) {
                1.35
            } else {
                1.2
            };
            let arm = if matches!(kind, ChromeIconKind::Close) {
                0.35
            } else {
                0.28
            };
            let handle = render_cross_handle(24, color, stroke, arm);
            image(handle)
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .into()
        }
        _ => Element::new(QuadIcon {
            kind,
            color,
            width,
            height,
        }),
    }
}

fn render_cross_handle(px: u32, color: Color, stroke_px: f32, arm_ratio: f32) -> image::Handle {
    let mut rgba = vec![0u8; (px * px * 4) as usize];
    let half = px as f32 * 0.5;
    let arm = px as f32 * arm_ratio;
    let half_stroke = stroke_px;
    let r = (color.r * 255.0).round() as u8;
    let g = (color.g * 255.0).round() as u8;
    let b = (color.b * 255.0).round() as u8;

    for y in 0..px {
        for x in 0..px {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let d1 = sd_seg(fx, fy, half - arm, half - arm, half + arm, half + arm) - half_stroke;
            let d2 = sd_seg(fx, fy, half + arm, half - arm, half - arm, half + arm) - half_stroke;
            let d = d1.min(d2);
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
