//! Custom virtualized text editor widget with synchronized line-number gutter,
//! bookmarks, whitespace guides, and viewport-cached syntax highlighting.

use crate::theme::ZpadPalette;
use iced::advanced::Shell;
use iced::advanced::clipboard::{Clipboard, Kind as ClipboardKind};
use iced::advanced::input_method::{self, InputMethod, Preedit};
use iced::advanced::layout::{self, Layout};
use iced::advanced::mouse::{self, Click, click::Kind as ClickKind};
use iced::advanced::renderer::{self, Quad};
use iced::advanced::text::{self, Paragraph as _, Text};
use iced::advanced::widget::{self, Tree, Widget};
use iced::alignment;
use iced::border::Radius;
use iced::keyboard::{self, Key, key};
use iced::window;
use iced::{
    Background, Border, Color, Element, Event, Font, Length, Pixels, Point, Rectangle, Size, Theme,
};
use std::cell::RefCell;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;
use zpad_core::{Document, SearchMatch};
use zpad_highlight::{HighlightCache, HighlightSpan, SyntaxLanguage};

const CARET_BLINK_MS: u128 = 530;
const SCROLLBAR_WIDTH: f32 = 10.0;
const MAX_RENDER_LINE_BYTES: usize = 8_192;
const BOOKMARK_MARGIN_W: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    Up,
    Down,
    PageUp(usize),
    PageDown(usize),
    DocStart,
    DocEnd,
}

#[derive(Debug, Clone)]
pub enum EditorEvent {
    Focus,
    SetCursor {
        byte: usize,
        extend: bool,
    },
    AddCursorAt(usize),
    AddCursorVertical {
        down: bool,
    },
    AddNextOccurrence,
    ClearExtraCursors,
    SelectColumnBlock {
        start_line: usize,
        start_col: usize,
        end_line: usize,
        end_col: usize,
    },
    SelectWordAt(usize),
    SelectLineAt(usize),
    ToggleBookmark(usize),
    Move(MoveKind, bool),
    InsertText(String),
    InsertNewline,
    Backspace {
        word: bool,
    },
    Delete {
        word: bool,
    },
    Indent {
        unindent: bool,
    },
    DuplicateLine,
    DeleteLine,
    MoveLine {
        down: bool,
    },
    ToggleLineComment,
    GotoMatchingBrace,
    Undo,
    Redo,
    SelectAll,
    Copy,
    Cut,
    Paste(String),
    Zoom(i8),
}

#[derive(Debug)]
struct EditorViewState {
    scroll_line: f32,
    scroll_x: f32,
    last_click: Option<Click>,
    is_dragging: bool,
    column_anchor: Option<(usize, usize)>,
    kbd_column_anchor: Option<(usize, usize)>,
    kbd_column_head: Option<(usize, usize)>,
    is_dragging_scrollbar: bool,
    modifiers: keyboard::Modifiers,
    cell_width: f32,
    measured_font_size: f32,
    blink_epoch: Instant,
    now: Instant,
    window_focused: bool,
    last_cursor_byte: usize,
    last_doc_id: String,
    preedit: Option<Preedit>,
}

impl Default for EditorViewState {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            scroll_line: 0.0,
            scroll_x: 0.0,
            last_click: None,
            is_dragging: false,
            column_anchor: None,
            kbd_column_anchor: None,
            kbd_column_head: None,
            is_dragging_scrollbar: false,
            modifiers: keyboard::Modifiers::empty(),
            cell_width: 8.4,
            measured_font_size: 0.0,
            blink_epoch: now,
            now,
            window_focused: true,
            last_cursor_byte: 0,
            last_doc_id: String::new(),
            preedit: None,
        }
    }
}

pub struct EditorView<'a, Message> {
    doc: &'a Document,
    palette: ZpadPalette,
    syntax_theme: &'a str,
    font_size: f32,
    tab_width: usize,
    focused: bool,
    show_whitespace: bool,
    show_eol: bool,
    syntax_lang: &'a SyntaxLanguage,
    highlight_cache: &'a RefCell<HighlightCache>,
    matches: &'a [SearchMatch],
    active_match: Option<usize>,
    on_event: Box<dyn Fn(EditorEvent) -> Message + 'a>,
}

impl<'a, Message> EditorView<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        doc: &'a Document,
        palette: ZpadPalette,
        syntax_theme: &'a str,
        font_size: f32,
        tab_width: usize,
        focused: bool,
        show_whitespace: bool,
        show_eol: bool,
        syntax_lang: &'a SyntaxLanguage,
        highlight_cache: &'a RefCell<HighlightCache>,
        matches: &'a [SearchMatch],
        active_match: Option<usize>,
        on_event: impl Fn(EditorEvent) -> Message + 'a,
    ) -> Self {
        Self {
            doc,
            palette,
            syntax_theme,
            font_size,
            tab_width: tab_width.clamp(1, 16),
            focused,
            show_whitespace,
            show_eol,
            syntax_lang,
            highlight_cache,
            matches,
            active_match,
            on_event: Box::new(on_event),
        }
    }

    fn line_height_px(&self) -> f32 {
        (self.font_size * 1.48).round().max(14.0)
    }

    fn gutter_width(&self, cell_width: f32) -> f32 {
        let digits = self.doc.line_count().max(10).ilog10() as usize + 1;
        let col_digits = digits.max(3) as f32;
        (BOOKMARK_MARGIN_W + col_digits * cell_width + 14.0).ceil()
    }
}

impl<'a, Message, Renderer> Widget<Message, Theme, Renderer> for EditorView<'a, Message>
where
    Renderer: renderer::Renderer + text::Renderer<Font = Font>,
{
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<EditorViewState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(EditorViewState::default())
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
        let state = tree.state.downcast_mut::<EditorViewState>();
        if (state.measured_font_size - self.font_size).abs() > 0.05 {
            let probe = Renderer::Paragraph::with_text(Text {
                content: "0000000000",
                bounds: Size::new(10_000.0, 200.0),
                size: Pixels(self.font_size),
                line_height: text::LineHeight::Absolute(Pixels(self.line_height_px())),
                font: Font::MONOSPACE,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            });
            let w = probe.min_width();
            if w > 1.0 {
                state.cell_width = w / 10.0;
                state.measured_font_size = self.font_size;
            }
        }

        let size = limits.resolve(Length::Fill, Length::Fill, Size::ZERO);
        let line_h = self.line_height_px();
        let visible_lines = (size.height / line_h).floor().max(1.0);
        let total_lines = self.doc.line_count() as f32;
        let max_scroll = (total_lines - visible_lines + 2.0).max(0.0);

        let cursor_byte = self.doc.cursor_byte();
        let doc_changed = state.last_doc_id != self.doc.id();
        if doc_changed || cursor_byte != state.last_cursor_byte {
            state.last_doc_id = self.doc.id().to_owned();
            state.last_cursor_byte = cursor_byte;
            state.blink_epoch = Instant::now();

            let pos = self.doc.cursor_position();
            let cur_line = (pos.line - 1) as f32;
            if cur_line < state.scroll_line {
                state.scroll_line = cur_line;
            } else if cur_line + 1.0 > state.scroll_line + visible_lines {
                state.scroll_line = (cur_line + 1.0 - visible_lines).max(0.0);
            }

            let gutter_w = self.gutter_width(state.cell_width);
            let text_w = (size.width - gutter_w - SCROLLBAR_WIDTH - 16.0).max(40.0);
            let line_idx = pos.line - 1;
            let (la, _) = self.doc.line_content_range(line_idx);
            let line_prefix = self.doc.rope().byte_slice(la..cursor_byte).to_string();
            let visual_col = visual_column_of(&line_prefix, self.tab_width);
            let caret_x = visual_col as f32 * state.cell_width;
            if caret_x < state.scroll_x {
                state.scroll_x = caret_x;
            } else if caret_x + state.cell_width * 2.0 > state.scroll_x + text_w {
                state.scroll_x = (caret_x + state.cell_width * 2.0 - text_w).max(0.0);
            }
        }

        state.scroll_line = state.scroll_line.clamp(0.0, max_scroll);
        layout::Node::new(size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<EditorViewState>();
        let bounds = layout.bounds();
        let line_h = self.line_height_px();
        let gutter_w = self.gutter_width(state.cell_width);
        let text_origin_x = bounds.x + gutter_w + 10.0;
        let visible_lines = (bounds.height / line_h).floor().max(1.0) as usize;
        let total_lines = self.doc.line_count();
        let max_scroll = (total_lines as f32 - visible_lines as f32 + 2.0).max(0.0);

        match event {
            Event::Window(window::Event::Focused) => {
                state.window_focused = true;
                state.blink_epoch = Instant::now();
                shell.request_redraw();
            }
            Event::Window(window::Event::Unfocused) => {
                state.window_focused = false;
                state.is_dragging = false;
                state.is_dragging_scrollbar = false;
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                state.now = *now;
                if self.focused && state.window_focused {
                    let pos = self.doc.cursor_position();
                    let line_idx = pos.line - 1;
                    let (la, lb) = self.doc.line_content_range(line_idx);
                    let cur_byte = self.doc.cursor_byte().clamp(la, lb);
                    let prefix = self.doc.rope().byte_slice(la..cur_byte).to_string();
                    let caret_x = text_origin_x - state.scroll_x
                        + visual_column_of(&prefix, self.tab_width) as f32 * state.cell_width;
                    let caret_y = bounds.y + (line_idx as f32 - state.scroll_line) * line_h;
                    shell.request_input_method(&InputMethod::Enabled {
                        cursor: Rectangle::new(
                            Point::new(caret_x, caret_y),
                            Size::new(2.0, line_h),
                        ),
                        purpose: input_method::Purpose::Normal,
                        preedit: state.preedit.as_ref().map(Preedit::as_ref),
                    });

                    let elapsed = now.duration_since(state.blink_epoch).as_millis();
                    let until_next = CARET_BLINK_MS - (elapsed % CARET_BLINK_MS);
                    shell.request_redraw_at(*now + Duration::from_millis(until_next as u64));
                }
            }
            Event::InputMethod(ime_event) if self.focused => match ime_event {
                input_method::Event::Opened => {}
                input_method::Event::Preedit(content, selection) => {
                    if content.is_empty() {
                        state.preedit = None;
                    } else {
                        state.preedit = Some(Preedit {
                            content: content.clone(),
                            selection: selection.clone(),
                            text_size: Some(Pixels(self.font_size)),
                        });
                    }
                    shell.request_redraw();
                }
                input_method::Event::Commit(committed) => {
                    state.preedit = None;
                    if !committed.is_empty() {
                        shell.publish((self.on_event)(EditorEvent::InsertText(committed.clone())));
                    }
                }
                input_method::Event::Closed => {
                    state.preedit = None;
                    shell.request_redraw();
                }
            },
            Event::Keyboard(keyboard::Event::ModifiersChanged(mods)) => {
                state.modifiers = *mods;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    shell.publish((self.on_event)(EditorEvent::Focus));
                    state.blink_epoch = Instant::now();

                    if total_lines > visible_lines && pos.x >= bounds.width - SCROLLBAR_WIDTH - 2.0
                    {
                        state.is_dragging_scrollbar = true;
                        let ratio = (pos.y / bounds.height).clamp(0.0, 1.0);
                        state.scroll_line = (ratio * max_scroll).clamp(0.0, max_scroll);
                        shell.capture_event();
                        shell.request_redraw();
                        return;
                    }

                    let abs_pos = Point::new(bounds.x + pos.x, bounds.y + pos.y);
                    let click = Click::new(abs_pos, mouse::Button::Left, state.last_click);
                    let kind = click.kind();
                    state.last_click = Some(click);

                    let clicked_line = ((state.scroll_line + pos.y / line_h).floor() as usize)
                        .min(total_lines.saturating_sub(1));

                    // Left bookmark margin click toggles bookmark
                    if pos.x < BOOKMARK_MARGIN_W {
                        shell.publish((self.on_event)(EditorEvent::ToggleBookmark(clicked_line)));
                        shell.capture_event();
                        return;
                    }

                    // Line number click selects entire line
                    if pos.x < gutter_w {
                        let start = self.doc.line_start_byte(clicked_line);
                        shell.publish((self.on_event)(EditorEvent::SelectLineAt(start)));
                        shell.capture_event();
                        return;
                    }

                    let byte = self.byte_at_point(pos, bounds, state, text_origin_x, line_h);
                    if state.modifiers.alt() {
                        let col = self.visual_col_at_point(pos, state, bounds, text_origin_x);
                        state.column_anchor = Some((clicked_line, col));
                        state.is_dragging = true;
                        shell.publish((self.on_event)(EditorEvent::SelectColumnBlock {
                            start_line: clicked_line,
                            start_col: col,
                            end_line: clicked_line,
                            end_col: col,
                        }));
                        shell.capture_event();
                        return;
                    }

                    if state.modifiers.command() {
                        shell.publish((self.on_event)(EditorEvent::AddCursorAt(byte)));
                        shell.capture_event();
                        return;
                    }

                    match kind {
                        ClickKind::Single => {
                            state.column_anchor = None;
                            state.is_dragging = true;
                            shell.publish((self.on_event)(EditorEvent::SetCursor {
                                byte,
                                extend: state.modifiers.shift(),
                            }));
                        }
                        ClickKind::Double => {
                            shell.publish((self.on_event)(EditorEvent::SelectWordAt(byte)));
                        }
                        ClickKind::Triple => {
                            shell.publish((self.on_event)(EditorEvent::SelectLineAt(byte)));
                        }
                    }
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if state.is_dragging_scrollbar
                    && let Some(pos) = cursor.position()
                {
                    let rel_y = (pos.y - bounds.y).clamp(0.0, bounds.height);
                    let ratio = rel_y / bounds.height.max(1.0);
                    state.scroll_line = (ratio * max_scroll).clamp(0.0, max_scroll);
                    shell.request_redraw();
                } else if state.is_dragging
                    && let Some(pos) = cursor.position()
                {
                    let rel = Point::new(
                        (pos.x - bounds.x).max(gutter_w),
                        (pos.y - bounds.y).clamp(0.0, bounds.height),
                    );
                    if let Some((start_line, start_col)) = state.column_anchor {
                        let end_line = ((state.scroll_line + rel.y / line_h).floor().max(0.0)
                            as usize)
                            .min(total_lines.saturating_sub(1));
                        let end_col = self.visual_col_at_point(rel, state, bounds, text_origin_x);
                        shell.publish((self.on_event)(EditorEvent::SelectColumnBlock {
                            start_line,
                            start_col,
                            end_line,
                            end_col,
                        }));
                    } else {
                        let byte = self.byte_at_point(rel, bounds, state, text_origin_x, line_h);
                        shell.publish((self.on_event)(EditorEvent::SetCursor {
                            byte,
                            extend: true,
                        }));
                    }
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.is_dragging = false;
                state.column_anchor = None;
                state.is_dragging_scrollbar = false;
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                if cursor.is_over(bounds) {
                    let (dx, dy) = match delta {
                        mouse::ScrollDelta::Lines { x, y } => (*x * 4.0, *y * 3.0),
                        mouse::ScrollDelta::Pixels { x, y } => (*x / state.cell_width, *y / line_h),
                    };
                    if state.modifiers.shift() && dx == 0.0 {
                        state.scroll_x = (state.scroll_x - dy * state.cell_width * 2.0).max(0.0);
                    } else {
                        state.scroll_line = (state.scroll_line - dy).clamp(0.0, max_scroll);
                        state.scroll_x = (state.scroll_x - dx * state.cell_width).max(0.0);
                    }
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) if self.focused => {
                state.blink_epoch = Instant::now();
                let ctrl = modifiers.command();
                let shift = modifiers.shift();
                let alt = modifiers.alt();

                if ctrl && !alt {
                    match key.as_ref() {
                        Key::Character("c") => {
                            if let Some(sel) = self.doc.selected_text() {
                                clipboard.write(ClipboardKind::Standard, sel);
                            }
                            shell.publish((self.on_event)(EditorEvent::Copy));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("x") => {
                            if let Some(sel) = self.doc.selected_text() {
                                clipboard.write(ClipboardKind::Standard, sel);
                            }
                            shell.publish((self.on_event)(EditorEvent::Cut));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("v") => {
                            if let Some(clip) = clipboard.read(ClipboardKind::Standard) {
                                let normalized = clip.replace("\r\n", "\n").replace('\r', "\n");
                                shell.publish((self.on_event)(EditorEvent::Paste(normalized)));
                            }
                            shell.capture_event();
                            return;
                        }
                        Key::Character("a") => {
                            shell.publish((self.on_event)(EditorEvent::SelectAll));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("z") if shift => {
                            shell.publish((self.on_event)(EditorEvent::Redo));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("z") => {
                            shell.publish((self.on_event)(EditorEvent::Undo));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("y") => {
                            shell.publish((self.on_event)(EditorEvent::Redo));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("d") => {
                            shell.publish((self.on_event)(EditorEvent::DuplicateLine));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("l") => {
                            shell.publish((self.on_event)(EditorEvent::DeleteLine));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("q") => {
                            shell.publish((self.on_event)(EditorEvent::ToggleLineComment));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("b") => {
                            shell.publish((self.on_event)(EditorEvent::GotoMatchingBrace));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("=") | Key::Character("+") => {
                            shell.publish((self.on_event)(EditorEvent::Zoom(1)));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("-") => {
                            shell.publish((self.on_event)(EditorEvent::Zoom(-1)));
                            shell.capture_event();
                            return;
                        }
                        Key::Character("0") | Key::Character("/") => {
                            shell.publish((self.on_event)(EditorEvent::Zoom(0)));
                            shell.capture_event();
                            return;
                        }
                        _ => {}
                    }
                }

                if ctrl && shift && !alt {
                    match key.as_ref() {
                        Key::Character("d") | Key::Character("D") => {
                            shell.publish((self.on_event)(EditorEvent::AddNextOccurrence));
                            shell.capture_event();
                            return;
                        }
                        Key::Named(key::Named::ArrowUp) => {
                            shell.publish((self.on_event)(EditorEvent::MoveLine { down: false }));
                            shell.capture_event();
                            return;
                        }
                        Key::Named(key::Named::ArrowDown) => {
                            shell.publish((self.on_event)(EditorEvent::MoveLine { down: true }));
                            shell.capture_event();
                            return;
                        }
                        _ => {}
                    }
                }

                if ctrl && alt && !shift {
                    match key.as_ref() {
                        Key::Named(key::Named::ArrowUp) => {
                            shell.publish((self.on_event)(EditorEvent::AddCursorVertical {
                                down: false,
                            }));
                            shell.capture_event();
                            return;
                        }
                        Key::Named(key::Named::ArrowDown) => {
                            shell.publish((self.on_event)(EditorEvent::AddCursorVertical {
                                down: true,
                            }));
                            shell.capture_event();
                            return;
                        }
                        _ => {}
                    }
                }

                if alt && shift && !ctrl {
                    let delta = match key.as_ref() {
                        Key::Named(key::Named::ArrowLeft) => Some((0isize, -1isize)),
                        Key::Named(key::Named::ArrowRight) => Some((0, 1)),
                        Key::Named(key::Named::ArrowUp) => Some((-1, 0)),
                        Key::Named(key::Named::ArrowDown) => Some((1, 0)),
                        _ => None,
                    };
                    if let Some((dl, dc)) = delta {
                        let pos = self.doc.cursor_position();
                        let cur_pt = (pos.line - 1, pos.column - 1);
                        let anchor = *state.kbd_column_anchor.get_or_insert(cur_pt);
                        let prev_head = state.kbd_column_head.unwrap_or(cur_pt);
                        let next_line = (prev_head.0 as isize + dl)
                            .clamp(0, total_lines.saturating_sub(1) as isize)
                            as usize;
                        let next_col = (prev_head.1 as isize + dc).max(0) as usize;
                        state.kbd_column_head = Some((next_line, next_col));
                        shell.publish((self.on_event)(EditorEvent::SelectColumnBlock {
                            start_line: anchor.0,
                            start_col: anchor.1,
                            end_line: next_line,
                            end_col: next_col,
                        }));
                        shell.capture_event();
                        return;
                    }
                } else {
                    state.kbd_column_anchor = None;
                    state.kbd_column_head = None;
                }

                if matches!(key.as_ref(), Key::Named(key::Named::Escape))
                    && self.doc.cursor_count() > 1
                {
                    shell.publish((self.on_event)(EditorEvent::ClearExtraCursors));
                    shell.capture_event();
                    return;
                }

                match key.as_ref() {
                    Key::Named(key::Named::ArrowLeft) => {
                        let kind = if ctrl {
                            MoveKind::WordLeft
                        } else {
                            MoveKind::Left
                        };
                        shell.publish((self.on_event)(EditorEvent::Move(kind, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::ArrowRight) => {
                        let kind = if ctrl {
                            MoveKind::WordRight
                        } else {
                            MoveKind::Right
                        };
                        shell.publish((self.on_event)(EditorEvent::Move(kind, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::ArrowUp) if !ctrl => {
                        shell.publish((self.on_event)(EditorEvent::Move(MoveKind::Up, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::ArrowDown) if !ctrl => {
                        shell.publish((self.on_event)(EditorEvent::Move(MoveKind::Down, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Home) => {
                        let kind = if ctrl {
                            MoveKind::DocStart
                        } else {
                            MoveKind::Home
                        };
                        shell.publish((self.on_event)(EditorEvent::Move(kind, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::End) => {
                        let kind = if ctrl {
                            MoveKind::DocEnd
                        } else {
                            MoveKind::End
                        };
                        shell.publish((self.on_event)(EditorEvent::Move(kind, shift)));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::PageUp) if !ctrl => {
                        shell.publish((self.on_event)(EditorEvent::Move(
                            MoveKind::PageUp(visible_lines.max(1)),
                            shift,
                        )));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::PageDown) if !ctrl => {
                        shell.publish((self.on_event)(EditorEvent::Move(
                            MoveKind::PageDown(visible_lines.max(1)),
                            shift,
                        )));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Backspace) if !alt => {
                        shell.publish((self.on_event)(EditorEvent::Backspace { word: ctrl }));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Delete) if !alt => {
                        shell.publish((self.on_event)(EditorEvent::Delete { word: ctrl }));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Enter) if !ctrl && !alt => {
                        shell.publish((self.on_event)(EditorEvent::InsertNewline));
                        shell.capture_event();
                    }
                    Key::Named(key::Named::Tab) if !ctrl && !alt => {
                        shell.publish((self.on_event)(EditorEvent::Indent { unindent: shift }));
                        shell.capture_event();
                    }
                    _ if !ctrl && !alt => {
                        if let Some(txt) = text {
                            let clean: String = txt.chars().filter(|c| !c.is_control()).collect();
                            if !clean.is_empty() {
                                shell.publish((self.on_event)(EditorEvent::InsertText(clean)));
                                shell.capture_event();
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<EditorViewState>();
        let bounds = layout.bounds();
        if let Some(pos) = cursor.position_in(bounds) {
            let gutter_w = self.gutter_width(state.cell_width);
            if pos.x >= bounds.width - SCROLLBAR_WIDTH - 2.0 || pos.x < gutter_w {
                return mouse::Interaction::Pointer;
            }
            return mouse::Interaction::Text;
        }
        mouse::Interaction::default()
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
        let state = tree.state.downcast_ref::<EditorViewState>();
        let bounds = layout.bounds();
        let p = self.palette;
        let line_h = self.line_height_px();
        let gutter_w = self.gutter_width(state.cell_width);
        let first_line = state.scroll_line.floor().max(0.0) as usize;
        let y_sub = (state.scroll_line - first_line as f32) * line_h;
        let visible_count = ((bounds.height + y_sub) / line_h).ceil() as usize + 1;
        let total_lines = self.doc.line_count();
        let active_line_idx = self.doc.cursor_position().line - 1;
        let selections = self.doc.all_selection_ranges();
        let all_carets = self.doc.all_carets();
        let brace_pair = self.doc.matching_brace_pair();

        // 1. Backgrounds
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

        let text_area = Rectangle::new(
            Point::new(bounds.x + gutter_w + 1.0, bounds.y),
            Size::new((bounds.width - gutter_w - 1.0).max(0.0), bounds.height),
        );
        let text_origin_x = bounds.x + gutter_w + 10.0 - state.scroll_x;

        // 2. Fetch viewport rows & viewport-cached syntax spans
        let rows = self
            .doc
            .viewport_lines(first_line, visible_count, MAX_RENDER_LINE_BYTES);
        let syntax_rows = self.highlight_cache.borrow_mut().highlight_viewport(
            self.doc,
            self.doc.revision(),
            self.syntax_lang,
            self.syntax_theme,
            p.is_dark,
            first_line,
            &rows,
        );

        renderer.with_layer(bounds, |renderer| {
            // Gutter pass (active line highlight, active bar, bookmark dot, line number)
            for (rel, (line_idx, _line_str, _truncated)) in rows.iter().enumerate() {
                let y = bounds.y + rel as f32 * line_h - y_sub;
                if y + line_h < bounds.y || y > bounds.y + bounds.height {
                    continue;
                }

                if *line_idx == active_line_idx {
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle::new(
                                Point::new(bounds.x, y),
                                Size::new(bounds.width, line_h),
                            ),
                            ..Quad::default()
                        },
                        Background::Color(p.bg_active_line),
                    );
                    // Crisp 2 px Rust-orange active indicator bar on gutter left edge
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle::new(Point::new(bounds.x, y), Size::new(2.5, line_h)),
                            ..Quad::default()
                        },
                        Background::Color(p.accent_primary),
                    );
                }

                // Bookmark indicator in left gutter margin (sleek rounded bookmark ribbon tag)
                if self.doc.is_bookmarked(*line_idx) {
                    let tag_w = 7.0;
                    let tag_h = (line_h * 0.52).clamp(8.0, 11.0);
                    renderer.fill_quad(
                        Quad {
                            bounds: Rectangle::new(
                                Point::new(bounds.x + 5.5, y + (line_h - tag_h) * 0.5),
                                Size::new(tag_w, tag_h),
                            ),
                            border: Border {
                                radius: Radius::from(2.0),
                                ..Border::default()
                            },
                            ..Quad::default()
                        },
                        Background::Color(p.accent_primary),
                    );
                }

                renderer.fill_text(
                    Text {
                        content: (line_idx + 1).to_string(),
                        bounds: Size::new((gutter_w - BOOKMARK_MARGIN_W - 10.0).max(16.0), line_h),
                        size: Pixels((self.font_size - 1.5).max(10.0)),
                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                        font: Font::MONOSPACE,
                        align_x: text::Alignment::Right,
                        align_y: alignment::Vertical::Center,
                        shaping: text::Shaping::Basic,
                        wrapping: text::Wrapping::None,
                    },
                    Point::new(bounds.x + gutter_w - 10.0, y + line_h * 0.5),
                    if *line_idx == active_line_idx {
                        p.text_primary
                    } else {
                        p.text_muted
                    },
                    Rectangle::new(Point::new(bounds.x, y), Size::new(gutter_w, line_h)),
                );
            }

            // Text area pass
            renderer.with_layer(text_area, |renderer| {
                // Subtle empty-buffer shortcut hint
                if self.doc.byte_len() == 0 {
                    renderer.fill_text(
                        Text {
                            content: "Start typing  ·  Ctrl+O Open  ·  Ctrl+F Find  ·  Ctrl+Shift+P Commands  ·  Ctrl+F2 Bookmark".to_owned(),
                            bounds: Size::new(10_000.0, line_h),
                            size: Pixels((self.font_size - 1.0).max(11.0)),
                            line_height: text::LineHeight::Absolute(Pixels(line_h)),
                            font: Font::DEFAULT,
                            align_x: text::Alignment::Left,
                            align_y: alignment::Vertical::Center,
                            shaping: text::Shaping::Basic,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(text_origin_x, bounds.y + line_h * 0.5),
                        Color {
                            a: 0.48,
                            ..p.text_muted
                        },
                        text_area,
                    );
                }

                for (rel, (line_idx, line_str, _truncated)) in rows.iter().enumerate() {
                    let y = bounds.y + rel as f32 * line_h - y_sub;
                    if y + line_h < bounds.y || y > bounds.y + bounds.height {
                        continue;
                    }

                    let (line_start_byte, line_end_byte) = self.doc.line_content_range(*line_idx);

                    // Selection highlights (supports multi-cursor & column mode)
                    for &(sel_a, sel_b) in &selections {
                        if sel_a <= line_end_byte && sel_b >= line_start_byte {
                            let local_a = sel_a.saturating_sub(line_start_byte).min(line_str.len());
                            let local_b = sel_b.saturating_sub(line_start_byte).min(line_str.len());
                            let x0 = text_origin_x
                                + visual_column_of(&line_str[..local_a], self.tab_width) as f32
                                    * state.cell_width;
                            let mut x1 = text_origin_x
                                + visual_column_of(&line_str[..local_b], self.tab_width) as f32
                                    * state.cell_width;
                            if sel_b > line_end_byte {
                                x1 += state.cell_width * 0.6;
                            }
                            if x1 > x0 {
                                renderer.fill_quad(
                                    Quad {
                                        bounds: Rectangle::new(
                                            Point::new(x0, y),
                                            Size::new(x1 - x0, line_h),
                                        ),
                                        ..Quad::default()
                                    },
                                    Background::Color(p.bg_selection),
                                );
                            }
                        }
                    }

                    // Search match highlights
                    for (m_idx, m) in self.matches.iter().enumerate() {
                        if m.end <= line_start_byte || m.start >= line_end_byte {
                            continue;
                        }
                        let la = m.start.saturating_sub(line_start_byte).min(line_str.len());
                        let lb = m.end.saturating_sub(line_start_byte).min(line_str.len());
                        let x0 = text_origin_x
                            + visual_column_of(&line_str[..la], self.tab_width) as f32
                                * state.cell_width;
                        let x1 = text_origin_x
                            + visual_column_of(&line_str[..lb], self.tab_width) as f32
                                * state.cell_width;
                        if x1 > x0 {
                            let is_active = self.active_match == Some(m_idx);
                            renderer.fill_quad(
                                Quad {
                                    bounds: Rectangle::new(
                                        Point::new(x0, y + 1.0),
                                        Size::new(x1 - x0, (line_h - 2.0).max(2.0)),
                                    ),
                                    border: Border {
                                        radius: Radius::from(2.0),
                                        ..Border::default()
                                    },
                                    ..Quad::default()
                                },
                                Background::Color(if is_active {
                                    p.bg_match_active
                                } else {
                                    p.bg_match
                                }),
                            );
                        }
                    }

                    // Live matching brace-pair highlights
                    if let Some((b1, b2)) = brace_pair {
                        for b in [b1, b2] {
                            if b >= line_start_byte && b < line_end_byte {
                                let local = (b - line_start_byte).min(line_str.len());
                                let col = visual_column_of(&line_str[..local], self.tab_width);
                                let bx = text_origin_x + col as f32 * state.cell_width;
                                renderer.fill_quad(
                                    Quad {
                                        bounds: Rectangle::new(
                                            Point::new(bx, y + 1.5),
                                            Size::new(state.cell_width.max(4.0), (line_h - 3.0).max(4.0)),
                                        ),
                                        border: Border {
                                            color: Color {
                                                a: 0.65,
                                                ..p.accent_primary
                                            },
                                            width: 1.0,
                                            radius: Radius::from(2.0),
                                        },
                                        ..Quad::default()
                                    },
                                    Background::Color(p.bg_brace_match),
                                );
                            }
                        }
                    }

                    // Whitespace guides (`·` and `→`)
                    if self.show_whitespace && !line_str.is_empty() {
                        let guides = whitespace_guide_line(line_str, self.tab_width);
                        if !guides.is_empty() {
                            renderer.fill_text(
                                Text {
                                    content: guides,
                                    bounds: Size::new(100_000.0, line_h),
                                    size: Pixels(self.font_size),
                                    line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                    font: Font::MONOSPACE,
                                    align_x: text::Alignment::Left,
                                    align_y: alignment::Vertical::Center,
                                    shaping: text::Shaping::Auto,
                                    wrapping: text::Wrapping::None,
                                },
                                Point::new(text_origin_x, y + line_h * 0.5),
                                Color {
                                    a: 0.42,
                                    ..p.text_muted
                                },
                                text_area,
                            );
                        }
                    }

                    // Syntax-highlighted spans (or plain line fallback)
                    let spans: &[HighlightSpan] =
                        syntax_rows.get(rel).map(Vec::as_slice).unwrap_or(&[]);
                    if spans.is_empty() {
                        let expanded = expand_tabs(line_str, self.tab_width);
                        if !expanded.is_empty() {
                            renderer.fill_text(
                                Text {
                                    content: expanded,
                                    bounds: Size::new(100_000.0, line_h),
                                    size: Pixels(self.font_size),
                                    line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                    font: Font::MONOSPACE,
                                    align_x: text::Alignment::Left,
                                    align_y: alignment::Vertical::Center,
                                    shaping: text::Shaping::Auto,
                                    wrapping: text::Wrapping::None,
                                },
                                Point::new(text_origin_x, y + line_h * 0.5),
                                p.text_primary,
                                text_area,
                            );
                        }
                    } else {
                        for span in spans {
                            let s = span.byte_start.min(line_str.len());
                            let e = span.byte_end.min(line_str.len());
                            if e <= s {
                                continue;
                            }
                            let col = visual_column_of(&line_str[..s], self.tab_width);
                            let chunk = expand_tabs_from(&line_str[s..e], col, self.tab_width);
                            if chunk.trim().is_empty() {
                                continue;
                            }
                            let sx = text_origin_x + col as f32 * state.cell_width;
                            let color = Color::from_rgb8(span.rgb[0], span.rgb[1], span.rgb[2]);
                            renderer.fill_text(
                                Text {
                                    content: chunk,
                                    bounds: Size::new(100_000.0, line_h),
                                    size: Pixels(self.font_size),
                                    line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                    font: Font::MONOSPACE,
                                    align_x: text::Alignment::Left,
                                    align_y: alignment::Vertical::Center,
                                    shaping: text::Shaping::Auto,
                                    wrapping: text::Wrapping::None,
                                },
                                Point::new(sx, y + line_h * 0.5),
                                color,
                                text_area,
                            );
                        }
                    }

                    // Framed end-of-line pill when Show EOL is enabled
                    if self.show_eol && *line_idx + 1 < total_lines {
                        let eol_label = self.doc.line_ending().label();
                        let end_col = visual_column_of(line_str, self.tab_width);
                        let ex = text_origin_x + end_col as f32 * state.cell_width + 5.0;
                        let pill_fs = (self.font_size - 3.5).max(8.5);
                        let pill_w = eol_label.len() as f32 * (pill_fs * 0.62) + 8.0;
                        let pill_h = (line_h - 5.0).max(11.0);
                        let pill_y = y + (line_h - pill_h) * 0.5;
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(
                                    Point::new(ex, pill_y),
                                    Size::new(pill_w, pill_h),
                                ),
                                border: Border {
                                    color: Color {
                                        a: 0.45,
                                        ..p.border_subtle
                                    },
                                    width: 1.0,
                                    radius: Radius::from(3.0),
                                },
                                ..Quad::default()
                            },
                            Background::Color(p.bg_eol_pill),
                        );
                        renderer.fill_text(
                            Text {
                                content: eol_label.to_owned(),
                                bounds: Size::new(pill_w, pill_h),
                                size: Pixels(pill_fs),
                                line_height: text::LineHeight::Absolute(Pixels(pill_h)),
                                font: Font::MONOSPACE,
                                align_x: text::Alignment::Center,
                                align_y: alignment::Vertical::Center,
                                shaping: text::Shaping::Basic,
                                wrapping: text::Wrapping::None,
                            },
                            Point::new(ex + pill_w * 0.5, pill_y + pill_h * 0.5),
                            p.text_muted,
                            text_area,
                        );
                    }

                    // Blinking carets (primary + multi-cursors)
                    if self.focused && state.window_focused {
                        let elapsed = state.now.duration_since(state.blink_epoch).as_millis();
                        if (elapsed / CARET_BLINK_MS).is_multiple_of(2) {
                            for &cur_byte in &all_carets {
                                if cur_byte >= line_start_byte && cur_byte <= line_end_byte {
                                    let rel_byte = cur_byte
                                        .saturating_sub(line_start_byte)
                                        .min(line_str.len());
                                    let caret_col =
                                        visual_column_of(&line_str[..rel_byte], self.tab_width);
                                    let cx = text_origin_x + caret_col as f32 * state.cell_width;
                                    renderer.fill_quad(
                                        Quad {
                                            bounds: Rectangle::new(
                                                Point::new(cx, y + 2.0),
                                                Size::new(2.0, (line_h - 4.0).max(4.0)),
                                            ),
                                            ..Quad::default()
                                        },
                                        Background::Color(p.accent_primary),
                                    );
                                }
                            }
                        }
                    }
                }
            });

            // 3. Crisp 1 px gutter divider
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

            // 4. Vertical scrollbar thumb when document exceeds viewport
            let vis = (bounds.height / line_h).floor().max(1.0);
            if total_lines as f32 > vis {
                let max_s = (total_lines as f32 - vis + 2.0).max(1.0);
                let thumb_h =
                    ((vis / total_lines as f32) * bounds.height).clamp(26.0, bounds.height);
                let thumb_y = bounds.y
                    + (state.scroll_line / max_s).clamp(0.0, 1.0) * (bounds.height - thumb_h);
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

impl<'a, Message, Renderer> From<EditorView<'a, Message>> for Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Renderer: renderer::Renderer + text::Renderer<Font = Font> + 'a,
{
    fn from(editor: EditorView<'a, Message>) -> Self {
        Element::new(editor)
    }
}

impl<'a, Message> EditorView<'a, Message> {
    fn visual_col_at_point(
        &self,
        local_pos: Point,
        state: &EditorViewState,
        bounds: Rectangle,
        text_origin_x: f32,
    ) -> usize {
        let rel_x = (bounds.x + local_pos.x - text_origin_x + state.scroll_x).max(0.0);
        (rel_x / state.cell_width).round() as usize
    }

    fn byte_at_point(
        &self,
        local_pos: Point,
        bounds: Rectangle,
        state: &EditorViewState,
        text_origin_x: f32,
        line_h: f32,
    ) -> usize {
        let total = self.doc.line_count();
        let line_idx = ((state.scroll_line + local_pos.y / line_h).floor().max(0.0) as usize)
            .min(total.saturating_sub(1));
        let (la, lb) = self.doc.line_content_range(line_idx);
        let line_str = self.doc.rope().byte_slice(la..lb).to_string();
        let rel_x = (bounds.x + local_pos.x - text_origin_x + state.scroll_x).max(0.0);
        let target_visual_col = (rel_x / state.cell_width).round() as usize;

        let mut vis_col = 0usize;
        let mut rel_byte = 0usize;
        let tw = self.tab_width;
        for g in line_str.graphemes(true) {
            let adv = if g == "\t" { tw - (vis_col % tw) } else { 1 };
            if vis_col + adv / 2 >= target_visual_col {
                return la + rel_byte;
            }
            vis_col += adv;
            rel_byte += g.len();
        }
        lb
    }
}

fn expand_tabs(s: &str, tab_width: usize) -> String {
    expand_tabs_from(s, 0, tab_width)
}

fn expand_tabs_from(s: &str, start_col: usize, tab_width: usize) -> String {
    if !s.contains('\t') {
        return s.to_owned();
    }
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(s.len() + 16);
    let mut col = start_col;
    for g in s.graphemes(true) {
        if g == "\t" {
            let spaces = tw - (col % tw);
            for _ in 0..spaces {
                out.push(' ');
            }
            col += spaces;
        } else {
            out.push_str(g);
            col += 1;
        }
    }
    out
}

fn whitespace_guide_line(s: &str, tab_width: usize) -> String {
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(s.len() + 8);
    let mut col = 0usize;
    for g in s.graphemes(true) {
        if g == " " {
            out.push('·');
            col += 1;
        } else if g == "\t" {
            let spaces = tw - (col % tw);
            out.push('→');
            for _ in 1..spaces {
                out.push(' ');
            }
            col += spaces;
        } else {
            out.push(' ');
            col += 1;
        }
    }
    out
}

fn visual_column_of(prefix: &str, tab_width: usize) -> usize {
    let tw = tab_width.max(1);
    let mut col = 0usize;
    for g in prefix.graphemes(true) {
        if g == "\t" {
            col += tw - (col % tw);
        } else {
            col += 1;
        }
    }
    col
}
