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
const FOLD_GUTTER_W: f32 = 14.0;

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
    ToggleFold(usize),
    ContextMenu {
        byte: usize,
        position: Point,
    },
    OpenUrl(String),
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

#[derive(Debug, Clone, Copy)]
struct WrapSegment {
    start_byte: usize,
    end_byte: usize,
    start_col: usize,
}

/// Curated monospace font families offered in Preferences.
pub const EDITOR_FONT_FAMILIES: [&str; 5] = [
    "Cascadia Mono",
    "Consolas",
    "JetBrains Mono",
    "Courier New",
    "System Monospace",
];

/// Map a configured font name to an `iced::Font`.
pub fn resolve_editor_font(name: &str) -> Font {
    match name {
        "Cascadia Mono" => Font::with_name("Cascadia Mono"),
        "Consolas" => Font::with_name("Consolas"),
        "JetBrains Mono" => Font::with_name("JetBrains Mono"),
        "Courier New" => Font::with_name("Courier New"),
        _ => Font::MONOSPACE,
    }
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
    measured_font_family: String,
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
            measured_font_family: String::new(),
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
    font_family: &'a str,
    tab_width: usize,
    focused: bool,
    word_wrap: bool,
    show_whitespace: bool,
    show_eol: bool,
    show_indent_guides: bool,
    syntax_lang: &'a SyntaxLanguage,
    highlight_cache: &'a RefCell<HighlightCache>,
    matches: &'a [SearchMatch],
    active_match: Option<usize>,
    marked_ranges: &'a [(usize, usize, u8)],
    smart_highlights: Vec<(usize, usize)>,
    on_event: Box<dyn Fn(EditorEvent) -> Message + 'a>,
}

impl<'a, Message> EditorView<'a, Message> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        doc: &'a Document,
        palette: ZpadPalette,
        syntax_theme: &'a str,
        font_size: f32,
        font_family: &'a str,
        tab_width: usize,
        focused: bool,
        word_wrap: bool,
        show_whitespace: bool,
        show_eol: bool,
        show_indent_guides: bool,
        syntax_lang: &'a SyntaxLanguage,
        highlight_cache: &'a RefCell<HighlightCache>,
        matches: &'a [SearchMatch],
        active_match: Option<usize>,
        marked_ranges: &'a [(usize, usize, u8)],
        smart_highlights: Vec<(usize, usize)>,
        on_event: impl Fn(EditorEvent) -> Message + 'a,
    ) -> Self {
        Self {
            doc,
            palette,
            syntax_theme,
            font_size,
            font_family,
            tab_width: tab_width.clamp(1, 16),
            focused,
            word_wrap,
            show_whitespace,
            show_eol,
            show_indent_guides,
            syntax_lang,
            highlight_cache,
            matches,
            active_match,
            marked_ranges,
            smart_highlights,
            on_event: Box::new(on_event),
        }
    }

    fn editor_font(&self) -> Font {
        resolve_editor_font(self.font_family)
    }

    fn line_height_px(&self) -> f32 {
        (self.font_size * 1.48).round().max(14.0)
    }

    fn gutter_width(&self, cell_width: f32) -> f32 {
        let digits = self.doc.line_count().max(10).ilog10() as usize + 1;
        let col_digits = digits.max(3) as f32;
        (BOOKMARK_MARGIN_W + col_digits * cell_width + 6.0 + FOLD_GUTTER_W).ceil()
    }

    fn wrap_cols_for_width(&self, total_width: f32, cell_width: f32) -> usize {
        let gutter_w = self.gutter_width(cell_width);
        let text_w = (total_width - gutter_w - 14.0 - SCROLLBAR_WIDTH).max(cell_width * 12.0);
        (text_w / cell_width.max(4.0)).floor().max(12.0) as usize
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
        let font = self.editor_font();
        if (state.measured_font_size - self.font_size).abs() > 0.05
            || state.measured_font_family != self.font_family
        {
            let probe = Renderer::Paragraph::with_text(Text {
                content: "0000000000",
                bounds: Size::new(10_000.0, 200.0),
                size: Pixels(self.font_size),
                line_height: text::LineHeight::Absolute(Pixels(self.line_height_px())),
                font,
                align_x: text::Alignment::Left,
                align_y: alignment::Vertical::Top,
                shaping: text::Shaping::Basic,
                wrapping: text::Wrapping::None,
            });
            let w = probe.min_width();
            if w > 1.0 {
                state.cell_width = w / 10.0;
                state.measured_font_size = self.font_size;
                state.measured_font_family = self.font_family.to_owned();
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

            if self.word_wrap {
                state.scroll_x = 0.0;
            } else {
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
        }
        if self.word_wrap {
            state.scroll_x = 0.0;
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

                    let clicked_line = self
                        .line_at_local_y(pos.y, bounds, state, line_h)
                        .min(total_lines.saturating_sub(1));

                    // Left bookmark margin click toggles bookmark
                    if pos.x < BOOKMARK_MARGIN_W {
                        shell.publish((self.on_event)(EditorEvent::ToggleBookmark(clicked_line)));
                        shell.capture_event();
                        return;
                    }

                    // Right fold margin click toggles code block folding
                    if pos.x >= gutter_w - FOLD_GUTTER_W && pos.x < gutter_w {
                        shell.publish((self.on_event)(EditorEvent::ToggleFold(clicked_line)));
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
                        if let Some(url) = self.url_at_byte(clicked_line, byte) {
                            shell.publish((self.on_event)(EditorEvent::OpenUrl(url)));
                        } else {
                            shell.publish((self.on_event)(EditorEvent::AddCursorAt(byte)));
                        }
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
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some(pos) = cursor.position_in(bounds) {
                    let byte = self.byte_at_point(pos, bounds, state, text_origin_x, line_h);
                    shell.publish((self.on_event)(EditorEvent::ContextMenu {
                        byte,
                        position: Point::new(bounds.x + pos.x, bounds.y + pos.y),
                    }));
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
                        let end_line = self.line_at_local_y(rel.y, bounds, state, line_h);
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
                    if state.modifiers.shift() && dx == 0.0 && !self.word_wrap {
                        state.scroll_x = (state.scroll_x - dy * state.cell_width * 2.0).max(0.0);
                    } else {
                        state.scroll_line = (state.scroll_line - dy).clamp(0.0, max_scroll);
                        if !self.word_wrap {
                            state.scroll_x = (state.scroll_x - dx * state.cell_width).max(0.0);
                        }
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

        let font = self.editor_font();
        let text_area = Rectangle::new(
            Point::new(bounds.x + gutter_w + 1.0, bounds.y),
            Size::new((bounds.width - gutter_w - 1.0).max(0.0), bounds.height),
        );
        let text_origin_x = bounds.x + gutter_w + 10.0 - state.scroll_x;
        let wrap_cols = self.wrap_cols_for_width(bounds.width, state.cell_width);

        // 2. Fetch viewport rows & viewport-cached syntax spans
        let raw_rows =
            self.doc
                .viewport_lines(first_line, visible_count + 64, MAX_RENDER_LINE_BYTES);
        let rows: Vec<_> = raw_rows
            .into_iter()
            .filter(|(line_idx, _, _)| !self.doc.is_line_hidden_by_fold(*line_idx))
            .take(visible_count + 4)
            .collect();
        let syntax_rows = self.highlight_cache.borrow_mut().highlight_viewport(
            self.doc,
            self.doc.revision(),
            self.syntax_lang,
            self.syntax_theme,
            p.is_dark,
            first_line,
            &rows,
        );
        let row_wraps: Vec<Vec<WrapSegment>> = rows
            .iter()
            .map(|(_, line_str, _)| {
                if self.word_wrap {
                    wrap_line_segments(line_str, self.tab_width, wrap_cols)
                } else {
                    vec![WrapSegment {
                        start_byte: 0,
                        end_byte: line_str.len(),
                        start_col: 0,
                    }]
                }
            })
            .collect();

        renderer.with_layer(bounds, |renderer| {
            // Gutter pass (active line highlight, active bar, bookmark dot, line number, fold box)
            let mut cur_y = bounds.y - y_sub;
            for (rel, (line_idx, _line_str, _truncated)) in rows.iter().enumerate() {
                let seg_count = row_wraps[rel].len();
                let block_h = seg_count as f32 * line_h;
                if cur_y + block_h >= bounds.y && cur_y <= bounds.y + bounds.height {
                    if *line_idx == active_line_idx {
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(
                                    Point::new(bounds.x, cur_y),
                                    Size::new(bounds.width, block_h),
                                ),
                                ..Quad::default()
                            },
                            Background::Color(p.bg_active_line),
                        );
                        // Crisp 2.5 px Rust-orange active indicator bar on gutter left edge
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(
                                    Point::new(bounds.x, cur_y),
                                    Size::new(2.5, block_h),
                                ),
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
                                    Point::new(bounds.x + 5.5, cur_y + (line_h - tag_h) * 0.5),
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
                            bounds: Size::new(
                                (gutter_w - BOOKMARK_MARGIN_W - FOLD_GUTTER_W - 4.0).max(16.0),
                                line_h,
                            ),
                            size: Pixels((self.font_size - 1.5).max(10.0)),
                            line_height: text::LineHeight::Absolute(Pixels(line_h)),
                            font,
                            align_x: text::Alignment::Right,
                            align_y: alignment::Vertical::Center,
                            shaping: text::Shaping::Basic,
                            wrapping: text::Wrapping::None,
                        },
                        Point::new(bounds.x + gutter_w - FOLD_GUTTER_W - 4.0, cur_y + line_h * 0.5),
                        if *line_idx == active_line_idx {
                            p.text_primary
                        } else {
                            p.text_muted
                        },
                        Rectangle::new(Point::new(bounds.x, cur_y), Size::new(gutter_w, line_h)),
                    );

                    // Code folding indicator (`-` expanded / `+` collapsed)
                    if self.doc.fold_end_line(*line_idx).is_some() {
                        let folded = self.doc.is_folded(*line_idx);
                        let fc = bounds.x + gutter_w - FOLD_GUTTER_W * 0.5 - 1.0;
                        let fy = cur_y + line_h * 0.5;
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(Point::new(fc - 4.0, fy - 4.0), Size::new(8.0, 8.0)),
                                border: Border {
                                    color: p.border_subtle,
                                    width: 1.0,
                                    radius: Radius::from(1.5),
                                },
                                ..Quad::default()
                            },
                            Background::Color(if folded { p.bg_elevated } else { p.bg_gutter }),
                        );
                        renderer.fill_quad(
                            Quad {
                                bounds: Rectangle::new(Point::new(fc - 2.0, fy - 0.5), Size::new(4.0, 1.0)),
                                ..Quad::default()
                            },
                            Background::Color(if folded { p.accent_primary } else { p.text_muted }),
                        );
                        if folded {
                            renderer.fill_quad(
                                Quad {
                                    bounds: Rectangle::new(Point::new(fc - 0.5, fy - 2.0), Size::new(1.0, 4.0)),
                                    ..Quad::default()
                                },
                                Background::Color(p.accent_primary),
                            );
                        }
                    }
                }
                cur_y += block_h;
                if cur_y > bounds.y + bounds.height {
                    break;
                }
            }

            // Text area pass
            renderer.with_layer(text_area, |renderer| {
                // Subtle empty-buffer shortcut hint
                if self.doc.byte_len() == 0 {
                    renderer.fill_text(
                        Text {
                            content: "Start typing  ·  Ctrl+O Open  ·  Ctrl+F Find  ·  Ctrl+Shift+P Commands  ·  Alt+W Wrap".to_owned(),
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

                let mut text_y = bounds.y - y_sub;
                for (rel, (line_idx, line_str, _truncated)) in rows.iter().enumerate() {
                    let segs = &row_wraps[rel];
                    let (line_start_byte, line_end_byte) = self.doc.line_content_range(*line_idx);
                    let spans: &[HighlightSpan] =
                        syntax_rows.get(rel).map(Vec::as_slice).unwrap_or(&[]);

                    for (seg_idx, seg) in segs.iter().enumerate() {
                        let y = text_y;
                        text_y += line_h;
                        if y + line_h < bounds.y || y > bounds.y + bounds.height {
                            continue;
                        }
                        let seg_abs_a = line_start_byte + seg.start_byte;
                        let seg_abs_b = line_start_byte + seg.end_byte;
                        let seg_str = &line_str[seg.start_byte..seg.end_byte];
                        let is_last_seg = seg_idx + 1 == segs.len();

                        // Selection highlights (supports multi-cursor, column mode, and wrapping)
                        for &(sel_a, sel_b) in &selections {
                            if sel_a <= seg_abs_b && sel_b >= seg_abs_a {
                                let local_a = sel_a.saturating_sub(seg_abs_a).min(seg_str.len());
                                let local_b = sel_b.saturating_sub(seg_abs_a).min(seg_str.len());
                                let x0 = text_origin_x
                                    + visual_column_from(&seg_str[..local_a], seg.start_col, self.tab_width)
                                        .saturating_sub(seg.start_col) as f32
                                        * state.cell_width;
                                let mut x1 = text_origin_x
                                    + visual_column_from(&seg_str[..local_b], seg.start_col, self.tab_width)
                                        .saturating_sub(seg.start_col) as f32
                                        * state.cell_width;
                                if is_last_seg && sel_b > line_end_byte {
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

                        // Persistent Multi-Style Token Marks (Mark All)
                        for &(ma, mb, style_slot) in self.marked_ranges {
                            if mb <= seg_abs_a || ma >= seg_abs_b {
                                continue;
                            }
                            let la = ma.saturating_sub(seg_abs_a).min(seg_str.len());
                            let lb = mb.saturating_sub(seg_abs_a).min(seg_str.len());
                            let x0 = text_origin_x
                                + visual_column_from(&seg_str[..la], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            let x1 = text_origin_x
                                + visual_column_from(&seg_str[..lb], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            if x1 > x0 {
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
                                    Background::Color(mark_style_color(style_slot, p.is_dark)),
                                );
                            }
                        }

                        // Smart Highlighting (auto-highlight all matching occurrences of selected identifier)
                        for &(sa, sb) in &self.smart_highlights {
                            if sb <= seg_abs_a || sa >= seg_abs_b {
                                continue;
                            }
                            let la = sa.saturating_sub(seg_abs_a).min(seg_str.len());
                            let lb = sb.saturating_sub(seg_abs_a).min(seg_str.len());
                            let x0 = text_origin_x
                                + visual_column_from(&seg_str[..la], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            let x1 = text_origin_x
                                + visual_column_from(&seg_str[..lb], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            if x1 > x0 {
                                renderer.fill_quad(
                                    Quad {
                                        bounds: Rectangle::new(
                                            Point::new(x0, y + 1.0),
                                            Size::new(x1 - x0, (line_h - 2.0).max(2.0)),
                                        ),
                                        border: Border {
                                            color: Color {
                                                a: 0.45,
                                                ..p.status_success
                                            },
                                            width: 1.0,
                                            radius: Radius::from(2.0),
                                        },
                                        ..Quad::default()
                                    },
                                    Background::Color(Color {
                                        a: if p.is_dark { 0.16 } else { 0.22 },
                                        ..p.status_success
                                    }),
                                );
                            }
                        }

                        // Vertical Indent Guides
                        if self.show_indent_guides && seg_idx == 0 {
                            let lead_cols = leading_indent_cols(line_str, self.tab_width);
                            let step = self.tab_width.max(1);
                            let mut col = step;
                            while col <= lead_cols {
                                let gx = text_origin_x + col as f32 * state.cell_width;
                                renderer.fill_quad(
                                    Quad {
                                        bounds: Rectangle::new(
                                            Point::new(gx, y),
                                            Size::new(1.0, line_h),
                                        ),
                                        ..Quad::default()
                                    },
                                    Background::Color(Color {
                                        a: 0.35,
                                        ..p.border_subtle
                                    }),
                                );
                                col += step;
                            }
                        }

                        // Search match highlights
                        for (m_idx, m) in self.matches.iter().enumerate() {
                            if m.end <= seg_abs_a || m.start >= seg_abs_b {
                                continue;
                            }
                            let la = m.start.saturating_sub(seg_abs_a).min(seg_str.len());
                            let lb = m.end.saturating_sub(seg_abs_a).min(seg_str.len());
                            let x0 = text_origin_x
                                + visual_column_from(&seg_str[..la], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            let x1 = text_origin_x
                                + visual_column_from(&seg_str[..lb], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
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
                                if b >= seg_abs_a && b < seg_abs_b {
                                    let local = (b - seg_abs_a).min(seg_str.len());
                                    let col = visual_column_from(
                                        &seg_str[..local],
                                        seg.start_col,
                                        self.tab_width,
                                    )
                                    .saturating_sub(seg.start_col);
                                    let bx = text_origin_x + col as f32 * state.cell_width;
                                    renderer.fill_quad(
                                        Quad {
                                            bounds: Rectangle::new(
                                                Point::new(bx, y + 1.5),
                                                Size::new(
                                                    state.cell_width.max(4.0),
                                                    (line_h - 3.0).max(4.0),
                                                ),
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
                        if self.show_whitespace && !seg_str.is_empty() {
                            let guides =
                                whitespace_guide_line_from(seg_str, seg.start_col, self.tab_width);
                            if !guides.is_empty() {
                                renderer.fill_text(
                                    Text {
                                        content: guides,
                                        bounds: Size::new(100_000.0, line_h),
                                        size: Pixels(self.font_size),
                                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                        font,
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

                        // Syntax-highlighted spans (or plain segment fallback)
                        if spans.is_empty() {
                            let expanded = expand_tabs_from(seg_str, seg.start_col, self.tab_width);
                            if !expanded.is_empty() {
                                renderer.fill_text(
                                    Text {
                                        content: expanded,
                                        bounds: Size::new(100_000.0, line_h),
                                        size: Pixels(self.font_size),
                                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                        font,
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
                                let s = span.byte_start.max(seg.start_byte).min(seg.end_byte);
                                let e = span.byte_end.max(seg.start_byte).min(seg.end_byte);
                                if e <= s {
                                    continue;
                                }
                                let rel_s = s - seg.start_byte;
                                let abs_col = visual_column_from(
                                    &seg_str[..rel_s],
                                    seg.start_col,
                                    self.tab_width,
                                );
                                let chunk = expand_tabs_from(
                                    &line_str[s..e],
                                    abs_col,
                                    self.tab_width,
                                );
                                if chunk.trim().is_empty() {
                                    continue;
                                }
                                let sx = text_origin_x
                                    + abs_col.saturating_sub(seg.start_col) as f32
                                        * state.cell_width;
                                let color =
                                    Color::from_rgb8(span.rgb[0], span.rgb[1], span.rgb[2]);
                                renderer.fill_text(
                                    Text {
                                        content: chunk,
                                        bounds: Size::new(100_000.0, line_h),
                                        size: Pixels(self.font_size),
                                        line_height: text::LineHeight::Absolute(Pixels(line_h)),
                                        font,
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

                        // Subtle clickable URL underline (`Ctrl+Click` opens)
                        for (ua, ub) in url_spans_in_line(seg_str) {
                            let u0 = text_origin_x
                                + visual_column_from(&seg_str[..ua], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            let u1 = text_origin_x
                                + visual_column_from(&seg_str[..ub], seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col) as f32
                                    * state.cell_width;
                            if u1 > u0 {
                                renderer.fill_quad(
                                    Quad {
                                        bounds: Rectangle::new(
                                            Point::new(u0, y + line_h - 3.0),
                                            Size::new(u1 - u0, 1.0),
                                        ),
                                        ..Quad::default()
                                    },
                                    Background::Color(Color {
                                        a: 0.65,
                                        ..p.accent_primary
                                    }),
                                );
                            }
                        }

                        // Folded block summary pill (`[+N lines]`)
                        if is_last_seg
                            && let Some(folded_n) = self.doc.folded_line_count_under(*line_idx)
                        {
                            let end_col =
                                visual_column_from(seg_str, seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col);
                            let px = text_origin_x + end_col as f32 * state.cell_width + 8.0;
                            let badge = format!("... +{folded_n} lines");
                            let pill_fs = (self.font_size - 2.5).max(9.5);
                            let pill_w = badge.len() as f32 * (pill_fs * 0.62) + 12.0;
                            let pill_h = (line_h - 4.0).max(12.0);
                            let pill_y = y + (line_h - pill_h) * 0.5;
                            renderer.fill_quad(
                                Quad {
                                    bounds: Rectangle::new(
                                        Point::new(px, pill_y),
                                        Size::new(pill_w, pill_h),
                                    ),
                                    border: Border {
                                        color: p.border_subtle,
                                        width: 1.0,
                                        radius: Radius::from(3.0),
                                    },
                                    ..Quad::default()
                                },
                                Background::Color(p.bg_elevated),
                            );
                            renderer.fill_text(
                                Text {
                                    content: badge,
                                    bounds: Size::new(pill_w, pill_h),
                                    size: Pixels(pill_fs),
                                    line_height: text::LineHeight::Absolute(Pixels(pill_h)),
                                    font,
                                    align_x: text::Alignment::Center,
                                    align_y: alignment::Vertical::Center,
                                    shaping: text::Shaping::Basic,
                                    wrapping: text::Wrapping::None,
                                },
                                Point::new(px + pill_w * 0.5, pill_y + pill_h * 0.5),
                                p.accent_primary,
                                text_area,
                            );
                        }

                        // Framed end-of-line pill when Show EOL is enabled
                        if self.show_eol && is_last_seg && *line_idx + 1 < total_lines {
                            let eol_label = self.doc.line_ending().label();
                            let end_col =
                                visual_column_from(seg_str, seg.start_col, self.tab_width)
                                    .saturating_sub(seg.start_col);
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
                                    font,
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
                                    let on_seg = if is_last_seg {
                                        cur_byte >= seg_abs_a && cur_byte <= seg_abs_b
                                    } else {
                                        cur_byte >= seg_abs_a && cur_byte < seg_abs_b
                                    };
                                    if on_seg {
                                        let rel_byte = cur_byte
                                            .saturating_sub(seg_abs_a)
                                            .min(seg_str.len());
                                        let caret_col = visual_column_from(
                                            &seg_str[..rel_byte],
                                            seg.start_col,
                                            self.tab_width,
                                        )
                                        .saturating_sub(seg.start_col);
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

                    if text_y > bounds.y + bounds.height {
                        break;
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

    fn url_at_byte(&self, line_idx: usize, byte: usize) -> Option<String> {
        let (la, lb) = self.doc.line_content_range(line_idx);
        let line_str = self.doc.rope().byte_slice(la..lb).to_string();
        let rel = byte.saturating_sub(la);
        for (ua, ub) in url_spans_in_line(&line_str) {
            if rel >= ua && rel <= ub {
                return Some(line_str[ua..ub].to_owned());
            }
        }
        None
    }

    fn line_at_local_y(
        &self,
        local_y: f32,
        bounds: Rectangle,
        state: &EditorViewState,
        line_h: f32,
    ) -> usize {
        let total = self.doc.line_count();
        let first_line = state.scroll_line.floor().max(0.0) as usize;
        let y_sub = (state.scroll_line - first_line as f32) * line_h;
        let wrap_cols = self.wrap_cols_for_width(bounds.width, state.cell_width);
        let mut cur_y = -y_sub;
        let max_scan = total.min(first_line + ((bounds.height / line_h).ceil() as usize + 128));
        for line_idx in first_line..max_scan {
            if self.doc.is_line_hidden_by_fold(line_idx) {
                continue;
            }
            let rows_for_line = if self.word_wrap {
                let (la, lb) = self.doc.line_content_range(line_idx);
                let line_str = self.doc.rope().byte_slice(la..lb).to_string();
                wrap_line_segments(&line_str, self.tab_width, wrap_cols).len()
            } else {
                1
            };
            cur_y += rows_for_line as f32 * line_h;
            if local_y < cur_y {
                return line_idx;
            }
        }
        total.saturating_sub(1)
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
        let rel_x = (bounds.x + local_pos.x - text_origin_x + state.scroll_x).max(0.0);
        let target_visual_col = (rel_x / state.cell_width).round() as usize;

        if !self.word_wrap {
            let line_idx = self.line_at_local_y(local_pos.y, bounds, state, line_h);
            let (la, lb) = self.doc.line_content_range(line_idx);
            let line_str = self.doc.rope().byte_slice(la..lb).to_string();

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
            return lb;
        }

        let first_line = state.scroll_line.floor().max(0.0) as usize;
        let y_sub = (state.scroll_line - first_line as f32) * line_h;
        let wrap_cols = self.wrap_cols_for_width(bounds.width, state.cell_width);
        let mut cur_y = -y_sub;
        let max_scan = total.min(first_line + ((bounds.height / line_h).ceil() as usize + 128));
        for line_idx in first_line..max_scan {
            if self.doc.is_line_hidden_by_fold(line_idx) {
                continue;
            }
            let (la, lb) = self.doc.line_content_range(line_idx);
            let line_str = self.doc.rope().byte_slice(la..lb).to_string();
            let segs = wrap_line_segments(&line_str, self.tab_width, wrap_cols);
            for seg in segs {
                if local_pos.y < cur_y + line_h {
                    let seg_str = &line_str[seg.start_byte..seg.end_byte];
                    let mut vis_col = 0usize;
                    let mut rel_byte = seg.start_byte;
                    let tw = self.tab_width;
                    for g in seg_str.graphemes(true) {
                        let abs_col = seg.start_col + vis_col;
                        let adv = if g == "\t" { tw - (abs_col % tw) } else { 1 };
                        if vis_col + adv / 2 >= target_visual_col {
                            return la + rel_byte;
                        }
                        vis_col += adv;
                        rel_byte += g.len();
                    }
                    return la + seg.end_byte;
                }
                cur_y += line_h;
            }
        }
        self.doc.byte_len()
    }
}

fn leading_indent_cols(line: &str, tab_width: usize) -> usize {
    let tw = tab_width.max(1);
    let mut col = 0usize;
    for ch in line.chars() {
        if ch == ' ' {
            col += 1;
        } else if ch == '\t' {
            col += tw - (col % tw);
        } else {
            break;
        }
    }
    col
}

fn url_spans_in_line(line: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < line.len() {
        let rest = &line[pos..];
        let next = rest
            .find("https://")
            .into_iter()
            .chain(rest.find("http://"))
            .min();
        let Some(rel) = next else {
            break;
        };
        let start = pos + rel;
        let mut end = start;
        for ch in line[start..].chars() {
            if ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | ')' | ']' | '`') {
                break;
            }
            end += ch.len_utf8();
        }
        while end > start && matches!(line.as_bytes()[end - 1], b'.' | b',' | b';' | b':') {
            end -= 1;
        }
        if end > start + 8 {
            out.push((start, end));
        }
        pos = end.max(start + 1);
    }
    out
}

fn wrap_line_segments(line: &str, tab_width: usize, wrap_cols: usize) -> Vec<WrapSegment> {
    if line.is_empty() {
        return vec![WrapSegment {
            start_byte: 0,
            end_byte: 0,
            start_col: 0,
        }];
    }
    let tw = tab_width.max(1);
    let max_cols = wrap_cols.max(8);
    let mut segs = Vec::new();
    let mut seg_start_byte = 0usize;
    let mut seg_start_col = 0usize;
    let mut cur_byte = 0usize;
    let mut cur_col = 0usize;
    let mut last_space_break: Option<(usize, usize)> = None;

    for g in line.graphemes(true) {
        let adv = if g == "\t" { tw - (cur_col % tw) } else { 1 };
        let seg_cols = cur_col - seg_start_col;
        if seg_cols > 0 && seg_cols + adv > max_cols {
            let (brk_byte, brk_col) = match last_space_break {
                Some((sb, sc)) if sc > seg_start_col + max_cols / 3 => (sb, sc),
                _ => (cur_byte, cur_col),
            };
            segs.push(WrapSegment {
                start_byte: seg_start_byte,
                end_byte: brk_byte,
                start_col: seg_start_col,
            });
            seg_start_byte = brk_byte;
            seg_start_col = brk_col;
            last_space_break = None;
        }
        cur_byte += g.len();
        cur_col += adv;
        if g == " " || g == "\t" {
            last_space_break = Some((cur_byte, cur_col));
        }
    }

    if seg_start_byte < line.len() || segs.is_empty() {
        segs.push(WrapSegment {
            start_byte: seg_start_byte,
            end_byte: line.len(),
            start_col: seg_start_col,
        });
    }
    segs
}

fn mark_style_color(slot: u8, is_dark: bool) -> Color {
    let alpha = if is_dark { 0.34 } else { 0.40 };
    match slot % 5 {
        0 => Color {
            r: 0.98,
            g: 0.75,
            b: 0.14,
            a: alpha,
        }, // Amber
        1 => Color {
            r: 0.22,
            g: 0.74,
            b: 0.97,
            a: alpha,
        }, // Sky
        2 => Color {
            r: 0.20,
            g: 0.83,
            b: 0.60,
            a: alpha,
        }, // Emerald
        3 => Color {
            r: 0.75,
            g: 0.52,
            b: 0.99,
            a: alpha,
        }, // Violet
        _ => Color {
            r: 0.98,
            g: 0.44,
            b: 0.52,
            a: alpha,
        }, // Rose
    }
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

fn whitespace_guide_line_from(s: &str, start_col: usize, tab_width: usize) -> String {
    let tw = tab_width.max(1);
    let mut out = String::with_capacity(s.len() + 8);
    let mut col = start_col;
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

fn visual_column_from(prefix: &str, start_col: usize, tab_width: usize) -> usize {
    let tw = tab_width.max(1);
    let mut col = start_col;
    for g in prefix.graphemes(true) {
        if g == "\t" {
            col += tw - (col % tw);
        } else {
            col += 1;
        }
    }
    col
}

fn visual_column_of(prefix: &str, tab_width: usize) -> usize {
    visual_column_from(prefix, 0, tab_width)
}
