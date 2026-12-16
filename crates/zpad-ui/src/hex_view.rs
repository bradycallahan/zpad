//! Virtualized Hex Viewer widget for inspecting raw document bytes.
//!
//! Renders 16-byte rows (`OFFSET  HEX BYTES  |ASCII|`) directly from `&[u8]`
//! without allocating UI widgets for off-screen rows.

use crate::theme::ZpadPalette;
use iced::advanced::Shell;
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse;
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Text};
use iced::advanced::widget::{Tree, Widget};
use iced::alignment;
use iced::border::Radius;
use iced::{
    Background, Border, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme,
};

const BYTES_PER_ROW: usize = 16;
const SCROLLBAR_WIDTH: f32 = 10.0;

#[derive(Debug, Default)]
struct HexViewState {
    scroll_row: f32,
    is_dragging_scrollbar: bool,
}

pub struct HexView<'a> {
    bytes: &'a [u8],
    palette: ZpadPalette,
    font_size: f32,
}

impl<'a> HexView<'a> {
    pub fn new(bytes: &'a [u8], palette: ZpadPalette, font_size: f32) -> Self {
        Self {
            bytes,
            palette,
            font_size,
        }
    }

    fn row_count(&self) -> usize {
        self.bytes.len().div_ceil(BYTES_PER_ROW).max(1)
    }

    fn line_height_px(&self) -> f32 {
        (self.font_size * 1.48).round().max(15.0)
    }
}

impl<'a, Message, Renderer> Widget<Message, Theme, Renderer> for HexView<'a>
where
    Renderer: renderer::Renderer + text::Renderer<Font = Font>,
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<HexViewState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(HexViewState::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let size = limits.resolve(Length::Fill, Length::Fill, Size::ZERO);
        let state = tree.state.downcast_mut::<HexViewState>();
        let vis = (size.height / self.line_height_px()).floor().max(1.0);
        let max_scroll = (self.row_count() as f32 - vis + 2.0).max(0.0);
        state.scroll_row = state.scroll_row.clamp(0.0, max_scroll);
        layout::Node::new(size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<HexViewState>();
        let bounds = layout.bounds();
        let line_h = self.line_height_px();
        let vis = (bounds.height / line_h).floor().max(1.0);
        let total = self.row_count();
        let max_scroll = (total as f32 - vis + 2.0).max(0.0);

        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let dy = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y * 3.0,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / line_h,
                };
                state.scroll_row = (state.scroll_row - dy).clamp(0.0, max_scroll);
                shell.capture_event();
                shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds)
                    && total as f32 > vis
                    && pos.x >= bounds.width - SCROLLBAR_WIDTH - 2.0
                {
                    state.is_dragging_scrollbar = true;
                    let ratio = (pos.y / bounds.height).clamp(0.0, 1.0);
                    state.scroll_row = (ratio * max_scroll).clamp(0.0, max_scroll);
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.is_dragging_scrollbar
                    && let Some(pos) = cursor.position()
                {
                    let ratio = ((pos.y - bounds.y) / bounds.height.max(1.0)).clamp(0.0, 1.0);
                    state.scroll_row = (ratio * max_scroll).clamp(0.0, max_scroll);
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.is_dragging_scrollbar = false;
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<HexViewState>();
        let bounds = layout.bounds();
        let p = self.palette;
        let line_h = self.line_height_px();
        let gutter_w = 96.0;

        renderer.fill_quad(
            Quad {
                bounds,
                ..Quad::default()
            },
            Background::Color(p.bg_canvas),
        );
        renderer.fill_quad(
            Quad {
                bounds: Rectangle::new(bounds.position(), Size::new(gutter_w, bounds.height)),
                ..Quad::default()
            },
            Background::Color(p.bg_gutter),
        );

        let first_row = state.scroll_row.floor().max(0.0) as usize;
        let y_sub = (state.scroll_row - first_row as f32) * line_h;
        let visible_rows = ((bounds.height + y_sub) / line_h).ceil() as usize + 1;
        let total = self.row_count();

        renderer.with_layer(bounds, |renderer| {
            for rel in 0..visible_rows {
                let row_idx = first_row + rel;
                if row_idx >= total {
                    break;
                }
                let y = bounds.y + rel as f32 * line_h - y_sub;
                let offset = row_idx * BYTES_PER_ROW;
                let end = (offset + BYTES_PER_ROW).min(self.bytes.len());
                let slice = &self.bytes[offset..end];

                // Offset gutter
                renderer.fill_text(
                    Text {
                        content: format!("{offset:08X}"),
                        bounds: Size::new(gutter_w - 16.0, line_h),
                        size: Pixels((self.font_size - 1.0).max(10.0)),
                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                        font: Font::MONOSPACE,
                        align_x: text::Alignment::Right,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(bounds.x + gutter_w - 12.0, y + line_h * 0.5),
                    p.text_muted,
                    bounds,
                );

                // Hex pairs + ASCII preview
                let mut hex_str = String::with_capacity(50);
                let mut ascii_str = String::with_capacity(18);
                for i in 0..BYTES_PER_ROW {
                    if i == 8 {
                        hex_str.push(' ');
                    }
                    if let Some(&b) = slice.get(i) {
                        use std::fmt::Write;
                        let _ = write!(hex_str, "{b:02X} ");
                        let ch = if (0x20..=0x7E).contains(&b) {
                            b as char
                        } else {
                            '.'
                        };
                        ascii_str.push(ch);
                    } else {
                        hex_str.push_str("   ");
                        ascii_str.push(' ');
                    }
                }

                let hex_x = bounds.x + gutter_w + 16.0;
                renderer.fill_text(
                    Text {
                        content: hex_str,
                        bounds: Size::new(600.0, line_h),
                        size: Pixels(self.font_size),
                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                        font: Font::MONOSPACE,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(hex_x, y + line_h * 0.5),
                    p.text_primary,
                    bounds,
                );

                let ascii_x = hex_x + (52.0 * (self.font_size * 0.6));
                renderer.fill_text(
                    Text {
                        content: format!("|{ascii_str}|"),
                        bounds: Size::new(400.0, line_h),
                        size: Pixels(self.font_size),
                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                        font: Font::MONOSPACE,
                        align_x: text::Alignment::Left,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(ascii_x, y + line_h * 0.5),
                    p.accent_primary,
                    bounds,
                );
            }

            // Gutter divider
            renderer.fill_quad(
                Quad {
                    bounds: Rectangle::new(
                        Point::new(bounds.x + gutter_w, bounds.y),
                        Size::new(1.0, bounds.height),
                    ),
                    ..Quad::default()
                },
                Background::Color(p.border_subtle),
            );

            // Scrollbar
            let vis = (bounds.height / line_h).floor().max(1.0);
            if total as f32 > vis {
                let max_s = (total as f32 - vis + 2.0).max(1.0);
                let thumb_h = ((vis / total as f32) * bounds.height).clamp(26.0, bounds.height);
                let thumb_y = bounds.y
                    + (state.scroll_row / max_s).clamp(0.0, 1.0) * (bounds.height - thumb_h);
                let sb_hover = state.is_dragging_scrollbar
                    || cursor
                        .position_in(bounds)
                        .is_some_and(|pt| pt.x >= bounds.width - SCROLLBAR_WIDTH - 2.0);
                renderer.fill_quad(
                    Quad {
                        bounds: Rectangle::new(
                            Point::new(bounds.x + bounds.width - SCROLLBAR_WIDTH + 2.0, thumb_y),
                            Size::new(SCROLLBAR_WIDTH - 4.0, thumb_h),
                        ),
                        border: Border {
                            radius: Radius::from(3.0),
                            ..Border::default()
                        },
                        ..Quad::default()
                    },
                    Background::Color(if sb_hover {
                        p.scrollbar_thumb_hover
                    } else {
                        p.scrollbar_thumb
                    }),
                );
            }
        });
    }
}

impl<'a, Message: 'a, Renderer> From<HexView<'a>> for Element<'a, Message, Theme, Renderer>
where
    Renderer: renderer::Renderer + text::Renderer<Font = Font> + 'a,
{
    fn from(view: HexView<'a>) -> Self {
        Element::new(view)
    }
}
