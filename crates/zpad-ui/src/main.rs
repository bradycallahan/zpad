//! Zpad — Fast, zero-bloat native Rust text editor & scratchpad.

mod editor_widget;
mod theme;

use editor_widget::{EditorEvent, EditorView, MoveKind};
use iced::keyboard::{self, Key, key};
use iced::widget::{
    button, column, container, image, mouse_area, operation, row, scrollable, space, stack, text,
    text_input,
};
use iced::window::{self, Direction};
use iced::{Alignment, Element, Font, Length, Padding, Size, Subscription, Task, Theme, clipboard};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use theme::{
    ZpadPalette, accent_rule_style, chrome_bar_style, divider_style, ghost_button_style,
    input_style, menu_item_style, menu_popup_style, menu_trigger_style, metrics,
    subtle_button_style, tab_button_style, window_control_style,
};
use zpad_core::search::{SearchOptions, find_next, find_prev};
use zpad_core::transforms::{
    SortMode, base64_decode, base64_encode, deduplicate_lines, json_minify, json_pretty,
    remove_empty_lines, sort_lines, trim_lines, url_decode, url_encode,
};
use zpad_core::{Document, LineEnding, SearchMatch, TextEncoding};
use zpad_session::{SessionStore, ThemeMode};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/zpad-64.png");
const TITLE_EMBLEM_PNG: &[u8] = include_bytes!("../../../assets/icons/zpad-32.png");

fn main() -> iced::Result {
    let icon = iced::window::icon::from_file_data(APP_ICON_PNG, None).ok();

    iced::application(ZpadApp::boot, ZpadApp::update, ZpadApp::view)
        .title(ZpadApp::title)
        .theme(ZpadApp::theme)
        .subscription(ZpadApp::subscription)
        .window(window::Settings {
            icon,
            decorations: false,
            size: Size::new(1160.0, 760.0),
            min_size: Some(Size::new(620.0, 400.0)),
            ..Default::default()
        })
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    File,
    Edit,
    Search,
    View,
    Tools,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransformKind {
    SortLexAsc,
    SortNumericAsc,
    DedupLines,
    TrimLines,
    RemoveEmptyLines,
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
    JsonPretty,
    JsonMinify,
}

#[derive(Debug, Clone)]
enum Message {
    WindowIdResolved(Option<window::Id>),
    TitleBarPressed,
    StartResize(Direction),
    MinimizeWindow,
    ToggleMaximizeWindow,
    CloseWindow,
    ToggleMenu(MenuKind),
    CloseMenu,
    Editor(EditorEvent),
    TriggerMenuPaste,
    PasteClipboard(Option<String>),
    SelectTab(usize),
    NewTab,
    CloseTab(usize),
    NextTab,
    PrevTab,
    OpenFileDialog,
    SaveActiveTab,
    SaveActiveTabAs,
    SaveAllTabs,
    ToggleTheme,
    OpenFindBar(bool),
    CloseOverlays,
    OpenGoToLine,
    GoToLineChanged(String),
    SubmitGoToLine,
    FindQueryChanged(String),
    ReplaceQueryChanged(String),
    ToggleCaseSensitive,
    ToggleRegex,
    ToggleWholeWord,
    FindNext,
    FindPrev,
    ReplaceOne,
    ReplaceAll,
    CycleLineEnding,
    CycleEncoding,
    ZoomStep(i8),
    ApplyTransform(TransformKind),
    DismissNotice,
    KeyboardEvent(keyboard::Event),
    MouseWheel(iced::mouse::ScrollDelta),
}

struct ZpadApp {
    window_id: Option<window::Id>,
    last_title_click: Option<Instant>,
    tabs: Vec<Document>,
    active_tab: usize,
    next_untitled_num: usize,
    theme_mode: ThemeMode,
    font_size: f32,
    editor_focused: bool,
    open_menu: Option<MenuKind>,
    session: Option<SessionStore>,
    show_find: bool,
    show_replace: bool,
    show_goto: bool,
    goto_input: String,
    find_query: String,
    replace_query: String,
    search_opts: SearchOptions,
    matches: Vec<SearchMatch>,
    active_match_idx: Option<usize>,
    status_notice: Option<(String, bool)>,
    modifiers: keyboard::Modifiers,
    find_input_id: iced::widget::Id,
    goto_input_id: iced::widget::Id,
    emblem_handle: iced::widget::image::Handle,
}

impl ZpadApp {
    fn boot() -> (Self, Task<Message>) {
        let session = SessionStore::new(SessionStore::default_root()).ok();
        let mut tabs = Vec::new();
        let mut active_tab = 0usize;
        let mut next_untitled_num = 1usize;
        let mut theme_mode = ThemeMode::SlateDark;
        let mut notice = None;

        if let Some(ref store) = session
            && let Ok(Some((manifest, restored_docs))) = store.load_workspace()
        {
            theme_mode = manifest.theme;
            next_untitled_num = manifest.next_untitled_num.max(1);
            active_tab = manifest.active_tab;
            tabs = restored_docs;
        }

        for arg in std::env::args_os().skip(1) {
            let path = PathBuf::from(&arg);
            if path.as_os_str().to_string_lossy().starts_with('-') {
                continue;
            }
            if let Some(existing_idx) = tabs
                .iter()
                .position(|d| d.path().is_some_and(|p| p == path))
            {
                active_tab = existing_idx;
            } else {
                let id = fresh_tab_id(tabs.len() + 1);
                match Document::load_from_path(&id, &path) {
                    Ok(doc) => {
                        tabs.push(doc);
                        active_tab = tabs.len() - 1;
                    }
                    Err(err) => {
                        notice = Some((format!("Could not open {}: {err}", path.display()), true));
                    }
                }
            }
        }

        if tabs.is_empty() {
            let id = fresh_tab_id(next_untitled_num);
            let title = format!("Untitled {next_untitled_num}");
            next_untitled_num += 1;
            tabs.push(Document::new_untitled(id, title));
            active_tab = 0;
        } else {
            active_tab = active_tab.min(tabs.len() - 1);
        }

        let app = Self {
            window_id: None,
            last_title_click: None,
            tabs,
            active_tab,
            next_untitled_num,
            theme_mode,
            font_size: metrics::DEFAULT_EDITOR_FONT_SIZE,
            editor_focused: true,
            open_menu: None,
            session,
            show_find: false,
            show_replace: false,
            show_goto: false,
            goto_input: String::new(),
            find_query: String::new(),
            replace_query: String::new(),
            search_opts: SearchOptions::default(),
            matches: Vec::new(),
            active_match_idx: None,
            status_notice: notice,
            modifiers: keyboard::Modifiers::empty(),
            find_input_id: iced::widget::Id::unique(),
            goto_input_id: iced::widget::Id::unique(),
            emblem_handle: iced::widget::image::Handle::from_bytes(TITLE_EMBLEM_PNG),
        };
        app.persist_session();
        (app, window::oldest().map(Message::WindowIdResolved))
    }

    fn title(&self) -> String {
        let doc = &self.tabs[self.active_tab];
        let dirty = if doc.is_dirty() { " •" } else { "" };
        format!("{}{} — Zpad", doc.title(), dirty)
    }

    fn theme(&self) -> Theme {
        ZpadPalette::for_mode(self.theme_mode).iced_theme(self.theme_mode)
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            keyboard::listen().map(Message::KeyboardEvent),
            iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) => {
                    Some(Message::MouseWheel(delta))
                }
                _ => None,
            }),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowIdResolved(id) => {
                self.window_id = id;
            }
            Message::TitleBarPressed => {
                self.open_menu = None;
                let now = Instant::now();
                let is_double = self
                    .last_title_click
                    .is_some_and(|prev| now.duration_since(prev).as_millis() < 350);
                self.last_title_click = Some(now);
                if let Some(id) = self.window_id {
                    if is_double {
                        self.last_title_click = None;
                        return window::toggle_maximize(id);
                    }
                    return window::drag(id);
                }
            }
            Message::StartResize(dir) => {
                if let Some(id) = self.window_id {
                    return window::drag_resize(id, dir);
                }
            }
            Message::MinimizeWindow => {
                if let Some(id) = self.window_id {
                    return window::minimize(id, true);
                }
            }
            Message::ToggleMaximizeWindow => {
                if let Some(id) = self.window_id {
                    return window::toggle_maximize(id);
                }
            }
            Message::CloseWindow => {
                self.persist_session();
                if let Some(id) = self.window_id {
                    return window::close(id);
                }
                return iced::exit();
            }
            Message::ToggleMenu(kind) => {
                self.open_menu = if self.open_menu == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
            }
            Message::CloseMenu => {
                self.open_menu = None;
            }
            Message::Editor(ev) => {
                self.open_menu = None;
                return self.handle_editor_event(ev);
            }
            Message::TriggerMenuPaste => {
                self.open_menu = None;
                return clipboard::read().map(Message::PasteClipboard);
            }
            Message::PasteClipboard(maybe_txt) => {
                if let Some(txt) = maybe_txt {
                    let normalized = txt.replace("\r\n", "\n").replace('\r', "\n");
                    self.tabs[self.active_tab].insert_text(&normalized);
                    self.after_doc_edit();
                }
            }
            Message::SelectTab(idx) => {
                self.open_menu = None;
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.editor_focused = true;
                    self.persist_session();
                    if self.show_find && !self.find_query.is_empty() {
                        self.refresh_matches();
                    }
                }
            }
            Message::NewTab => {
                self.open_menu = None;
                self.create_new_tab();
            }
            Message::CloseTab(idx) => {
                self.open_menu = None;
                self.close_tab(idx);
            }
            Message::NextTab => {
                self.open_menu = None;
                if self.tabs.len() > 1 {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.persist_session();
                }
            }
            Message::PrevTab => {
                self.open_menu = None;
                if self.tabs.len() > 1 {
                    self.active_tab = if self.active_tab == 0 {
                        self.tabs.len() - 1
                    } else {
                        self.active_tab - 1
                    };
                    self.persist_session();
                }
            }
            Message::OpenFileDialog => {
                self.open_menu = None;
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.open_path(path);
                }
            }
            Message::SaveActiveTab => {
                self.open_menu = None;
                self.save_active(false);
            }
            Message::SaveActiveTabAs => {
                self.open_menu = None;
                self.save_active(true);
            }
            Message::SaveAllTabs => {
                self.open_menu = None;
                self.save_all();
            }
            Message::ToggleTheme => {
                self.open_menu = None;
                self.theme_mode = match self.theme_mode {
                    ThemeMode::SlateDark => ThemeMode::PaperLight,
                    ThemeMode::PaperLight => ThemeMode::SlateDark,
                };
                self.persist_session();
            }
            Message::OpenFindBar(with_replace) => {
                self.open_menu = None;
                self.show_goto = false;
                self.show_find = true;
                self.show_replace = with_replace;
                self.editor_focused = false;
                if let Some(sel) = self.tabs[self.active_tab].selected_text()
                    && !sel.contains('\n')
                    && !sel.is_empty()
                {
                    self.find_query = sel;
                }
                self.refresh_matches();
                return operation::focus(self.find_input_id.clone());
            }
            Message::OpenGoToLine => {
                self.open_menu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_goto = true;
                self.editor_focused = false;
                self.goto_input = self.tabs[self.active_tab]
                    .cursor_position()
                    .line
                    .to_string();
                return operation::focus(self.goto_input_id.clone());
            }
            Message::GoToLineChanged(val) => {
                self.goto_input = val.chars().filter(|c| c.is_ascii_digit()).collect();
            }
            Message::SubmitGoToLine => {
                if let Ok(line) = self.goto_input.parse::<usize>()
                    && line > 0
                {
                    let doc = &mut self.tabs[self.active_tab];
                    doc.goto_line(line);
                    self.show_goto = false;
                    self.editor_focused = true;
                    self.persist_session();
                }
            }
            Message::CloseOverlays => {
                self.open_menu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_goto = false;
                self.editor_focused = true;
                self.status_notice = None;
            }
            Message::FindQueryChanged(q) => {
                self.find_query = q;
                self.refresh_matches();
            }
            Message::ReplaceQueryChanged(r) => {
                self.replace_query = r;
            }
            Message::ToggleCaseSensitive => {
                self.search_opts.case_sensitive = !self.search_opts.case_sensitive;
                self.refresh_matches();
            }
            Message::ToggleRegex => {
                self.search_opts.regex = !self.search_opts.regex;
                self.refresh_matches();
            }
            Message::ToggleWholeWord => {
                self.search_opts.whole_word = !self.search_opts.whole_word;
                self.refresh_matches();
            }
            Message::FindNext => {
                self.jump_match(true);
            }
            Message::FindPrev => {
                self.jump_match(false);
            }
            Message::ReplaceOne => {
                self.replace_current_match();
            }
            Message::ReplaceAll => {
                self.replace_all_matches();
            }
            Message::CycleLineEnding => {
                let doc = &mut self.tabs[self.active_tab];
                let next = match doc.line_ending() {
                    LineEnding::Crlf => LineEnding::Lf,
                    LineEnding::Lf => LineEnding::Cr,
                    LineEnding::Cr | LineEnding::Mixed => LineEnding::Crlf,
                };
                doc.set_line_ending(next);
                self.persist_session();
                self.status_notice = Some((format!("EOL: {}", next.label()), false));
            }
            Message::CycleEncoding => {
                let doc = &mut self.tabs[self.active_tab];
                let all = TextEncoding::all();
                let pos = all.iter().position(|e| *e == doc.encoding()).unwrap_or(0);
                let next = all[(pos + 1) % all.len()];
                doc.set_encoding(next);
                self.persist_session();
                self.status_notice = Some((format!("Encoding: {}", next.label()), false));
            }
            Message::ZoomStep(dir) => {
                self.open_menu = None;
                self.apply_zoom(dir);
            }
            Message::ApplyTransform(kind) => {
                self.open_menu = None;
                self.apply_transform(kind);
            }
            Message::DismissNotice => {
                self.status_notice = None;
            }
            Message::MouseWheel(delta) => {
                if self.modifiers.command() {
                    let y = match delta {
                        iced::mouse::ScrollDelta::Lines { y, .. } => y,
                        iced::mouse::ScrollDelta::Pixels { y, .. } => y,
                    };
                    if y > 0.0 {
                        self.apply_zoom(1);
                    } else if y < 0.0 {
                        self.apply_zoom(-1);
                    }
                }
            }
            Message::KeyboardEvent(event) => match event {
                keyboard::Event::ModifiersChanged(mods) => {
                    self.modifiers = mods;
                }
                keyboard::Event::KeyPressed { key, modifiers, .. } => {
                    let ctrl = modifiers.command() || self.modifiers.command();
                    let shift = modifiers.shift() || self.modifiers.shift();
                    let alt = modifiers.alt() || self.modifiers.alt();

                    if ctrl && !alt {
                        match key.as_ref() {
                            Key::Character("n") => {
                                self.open_menu = None;
                                self.create_new_tab();
                            }
                            Key::Character("o") => {
                                self.open_menu = None;
                                if let Some(path) = rfd::FileDialog::new().pick_file() {
                                    self.open_path(path);
                                }
                            }
                            Key::Character("s") if shift => {
                                self.open_menu = None;
                                self.save_all();
                            }
                            Key::Character("s") => {
                                self.open_menu = None;
                                self.save_active(false);
                            }
                            Key::Character("w") | Key::Named(key::Named::F4) => {
                                self.open_menu = None;
                                self.close_tab(self.active_tab);
                            }
                            Key::Named(key::Named::Tab) | Key::Named(key::Named::PageDown) => {
                                return self.update(if shift {
                                    Message::PrevTab
                                } else {
                                    Message::NextTab
                                });
                            }
                            Key::Named(key::Named::PageUp) => {
                                return self.update(Message::PrevTab);
                            }
                            Key::Character("f") => {
                                return self.update(Message::OpenFindBar(false));
                            }
                            Key::Character("h") => {
                                return self.update(Message::OpenFindBar(true));
                            }
                            Key::Character("g") => {
                                return self.update(Message::OpenGoToLine);
                            }
                            _ => {}
                        }
                    } else if ctrl && alt {
                        if let Key::Character("s") = key.as_ref() {
                            self.open_menu = None;
                            self.save_active(true);
                        }
                    } else if matches!(key.as_ref(), Key::Named(key::Named::Escape)) {
                        return self.update(Message::CloseOverlays);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F3)) {
                        self.jump_match(!shift);
                    }
                }
                _ => {}
            },
        }
        Task::none()
    }

    fn handle_editor_event(&mut self, ev: EditorEvent) -> Task<Message> {
        let doc = &mut self.tabs[self.active_tab];
        match ev {
            EditorEvent::Focus => {
                self.editor_focused = true;
            }
            EditorEvent::SetCursor { byte, extend } => {
                self.editor_focused = true;
                doc.set_cursor_byte(byte, extend);
            }
            EditorEvent::SelectWordAt(byte) => {
                self.editor_focused = true;
                doc.select_word_at(byte);
            }
            EditorEvent::SelectLineAt(byte) => {
                self.editor_focused = true;
                doc.select_line_at(byte);
            }
            EditorEvent::Move(kind, extend) => match kind {
                MoveKind::Left => doc.move_left(extend),
                MoveKind::Right => doc.move_right(extend),
                MoveKind::WordLeft => doc.move_word_left(extend),
                MoveKind::WordRight => doc.move_word_right(extend),
                MoveKind::Home => doc.move_line_home(extend),
                MoveKind::End => doc.move_line_end(extend),
                MoveKind::Up => doc.move_vertical(-1, extend),
                MoveKind::Down => doc.move_vertical(1, extend),
                MoveKind::PageUp(lines) => doc.move_vertical(-(lines as isize), extend),
                MoveKind::PageDown(lines) => doc.move_vertical(lines as isize, extend),
                MoveKind::DocStart => doc.move_doc_start(extend),
                MoveKind::DocEnd => doc.move_doc_end(extend),
            },
            EditorEvent::InsertText(s) => {
                doc.insert_text(&s);
                self.after_doc_edit();
            }
            EditorEvent::InsertNewline => {
                doc.insert_newline_auto_indent();
                self.after_doc_edit();
            }
            EditorEvent::Backspace { word } => {
                if word {
                    doc.delete_word_backward();
                } else {
                    doc.backspace();
                }
                self.after_doc_edit();
            }
            EditorEvent::Delete { word } => {
                if word {
                    doc.delete_word_forward();
                } else {
                    doc.delete_forward();
                }
                self.after_doc_edit();
            }
            EditorEvent::Indent { unindent } => {
                doc.indent_selection(unindent);
                self.after_doc_edit();
            }
            EditorEvent::DuplicateLine => {
                doc.duplicate_line_or_selection();
                self.after_doc_edit();
            }
            EditorEvent::DeleteLine => {
                doc.delete_current_line();
                self.after_doc_edit();
            }
            EditorEvent::MoveLine { down } => {
                doc.move_current_line(down);
                self.after_doc_edit();
            }
            EditorEvent::Undo => {
                if doc.undo() {
                    self.after_doc_edit();
                }
            }
            EditorEvent::Redo => {
                if doc.redo() {
                    self.after_doc_edit();
                }
            }
            EditorEvent::SelectAll => {
                doc.select_all();
            }
            EditorEvent::Copy => {
                if let Some(sel) = doc.selected_text() {
                    return clipboard::write(sel);
                }
            }
            EditorEvent::Cut => {
                if let Some(sel) = doc.selected_text() {
                    doc.backspace();
                    self.after_doc_edit();
                    return clipboard::write(sel);
                }
            }
            EditorEvent::Paste(txt) => {
                doc.insert_text(&txt);
                self.after_doc_edit();
            }
            EditorEvent::Zoom(dir) => {
                self.apply_zoom(dir);
            }
        }
        Task::none()
    }

    fn after_doc_edit(&mut self) {
        self.persist_session();
        if self.show_find && !self.find_query.is_empty() {
            self.refresh_matches();
        }
    }

    fn apply_zoom(&mut self, dir: i8) {
        if dir == 0 {
            self.font_size = metrics::DEFAULT_EDITOR_FONT_SIZE;
        } else if dir > 0 {
            self.font_size = (self.font_size + 1.0).min(36.0);
        } else {
            self.font_size = (self.font_size - 1.0).max(9.0);
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let p = ZpadPalette::for_mode(self.theme_mode);
        let active_doc = &self.tabs[self.active_tab];

        // 1. Custom Integrated Windows 11 Title Bar (34 px)
        let menus = row![
            menu_btn("File", MenuKind::File, self.open_menu, p),
            menu_btn("Edit", MenuKind::Edit, self.open_menu, p),
            menu_btn("Search", MenuKind::Search, self.open_menu, p),
            menu_btn("View", MenuKind::View, self.open_menu, p),
            menu_btn("Tools", MenuKind::Tools, self.open_menu, p),
        ]
        .spacing(2)
        .align_y(Alignment::Center);

        let drag_title = mouse_area(
            container(
                text(self.title())
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center),
        )
        .on_press(Message::TitleBarPressed);

        let window_controls = row![
            button(
                text("—")
                    .size(11)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fixed(44.0))
            .height(Length::Fixed(metrics::TITLE_BAR_HEIGHT))
            .style(window_control_style(p, false))
            .on_press(Message::MinimizeWindow),
            button(
                text("□")
                    .size(12)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fixed(44.0))
            .height(Length::Fixed(metrics::TITLE_BAR_HEIGHT))
            .style(window_control_style(p, false))
            .on_press(Message::ToggleMaximizeWindow),
            button(
                text("✕")
                    .size(11)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fixed(44.0))
            .height(Length::Fixed(metrics::TITLE_BAR_HEIGHT))
            .style(window_control_style(p, true))
            .on_press(Message::CloseWindow),
        ]
        .align_y(Alignment::Center);

        let title_bar = container(
            row![
                row![
                    image(self.emblem_handle.clone())
                        .width(Length::Fixed(18.0))
                        .height(Length::Fixed(18.0)),
                    menus,
                ]
                .spacing(8)
                .padding(Padding::from([0, 10]))
                .align_y(Alignment::Center),
                drag_title,
                window_controls,
            ]
            .align_y(Alignment::Center),
        )
        .height(metrics::TITLE_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        // 2. Clean Tab Strip (32 px) — purely tabs, no cluttered pills
        let mut tab_strip = row![].spacing(0).align_y(Alignment::Center);
        for (idx, doc) in self.tabs.iter().enumerate() {
            let is_active = idx == self.active_tab;

            let mut tab_content = row![text(doc.title()).size(metrics::UI_FONT_SIZE)]
                .spacing(6)
                .align_y(Alignment::Center);
            if doc.is_dirty() {
                tab_content = tab_content.push(text("●").size(8).color(p.status_dirty));
            }
            tab_content = tab_content.push(
                button(text("×").size(12))
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseTab(idx)),
            );

            let tab_btn = button(tab_content)
                .padding([5, 11])
                .height(Length::Fixed(metrics::TAB_BAR_HEIGHT - 2.0))
                .style(tab_button_style(p, is_active))
                .on_press(Message::SelectTab(idx));

            let cell: Element<'_, Message> = if is_active {
                column![
                    container(space().width(Length::Fill).height(2.0)).style(accent_rule_style(p)),
                    tab_btn,
                ]
                .into()
            } else {
                column![space().height(2.0), tab_btn].into()
            };

            tab_strip = tab_strip
                .push(cell)
                .push(container(space().width(1.0).height(18.0)).style(divider_style(p)));
        }

        let new_tab_btn = button(text("+").size(15))
            .padding([3, 10])
            .style(ghost_button_style(p))
            .on_press(Message::NewTab);

        let tab_bar = container(
            scrollable(
                row![tab_strip, new_tab_btn]
                    .spacing(2)
                    .align_y(Alignment::Center),
            )
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::hidden(),
            ))
            .width(Length::Fill),
        )
        .height(metrics::TAB_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let mut main_col = column![
            title_bar,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            tab_bar,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
        ];

        // 3. Optional Slim Find/Replace or Go-To-Line Strip
        if self.show_find {
            let match_badge = if self.find_query.is_empty() {
                "0 matches".to_owned()
            } else if let Some(idx) = self.active_match_idx {
                format!("{} / {}", idx + 1, self.matches.len())
            } else {
                format!("{} matches", self.matches.len())
            };

            let find_row = row![
                text_input("Find...", &self.find_query)
                    .id(self.find_input_id.clone())
                    .on_input(Message::FindQueryChanged)
                    .on_submit(Message::FindNext)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([4, 8])
                    .width(Length::Fixed(240.0))
                    .style(input_style(p)),
                button(text("Aa").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, self.search_opts.case_sensitive))
                    .on_press(Message::ToggleCaseSensitive),
                button(text(".*").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, self.search_opts.regex))
                    .on_press(Message::ToggleRegex),
                button(text("\\b").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, self.search_opts.whole_word))
                    .on_press(Message::ToggleWholeWord),
                button(text("Prev").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::FindPrev),
                button(text("Next").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::FindNext),
                text(match_badge)
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                space().width(Length::Fill),
                button(text("✕").size(11))
                    .padding([3, 7])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            let mut strip = column![find_row].spacing(6);
            if self.show_replace {
                let replace_row = row![
                    text_input("Replace with...", &self.replace_query)
                        .on_input(Message::ReplaceQueryChanged)
                        .on_submit(Message::ReplaceOne)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([4, 8])
                        .width(Length::Fixed(240.0))
                        .style(input_style(p)),
                    button(text("Replace").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ReplaceOne),
                    button(text("Replace All").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ReplaceAll),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                strip = strip.push(replace_row);
            }

            main_col = main_col
                .push(
                    container(strip)
                        .padding([6, 12])
                        .width(Length::Fill)
                        .style(chrome_bar_style(p)),
                )
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        } else if self.show_goto {
            let goto_row = row![
                text("Go to line:")
                    .size(metrics::UI_FONT_SIZE)
                    .color(p.text_secondary),
                text_input("Line number", &self.goto_input)
                    .id(self.goto_input_id.clone())
                    .on_input(Message::GoToLineChanged)
                    .on_submit(Message::SubmitGoToLine)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([4, 8])
                    .width(Length::Fixed(140.0))
                    .style(input_style(p)),
                button(text("Go").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 10])
                    .style(subtle_button_style(p, true))
                    .on_press(Message::SubmitGoToLine),
                text(format!("(1 – {})", active_doc.line_count()))
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_muted),
                space().width(Length::Fill),
                button(text("✕").size(11))
                    .padding([3, 7])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            main_col = main_col
                .push(
                    container(goto_row)
                        .padding([6, 12])
                        .width(Length::Fill)
                        .style(chrome_bar_style(p)),
                )
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        }

        // 4. Virtualized Editor Canvas with Synchronized Line-Number Gutter
        let editor_widget: Element<'_, Message> = EditorView::new(
            active_doc,
            p,
            self.font_size,
            self.editor_focused && self.open_menu.is_none(),
            if self.show_find { &self.matches } else { &[] },
            self.active_match_idx,
            Message::Editor,
        )
        .into();

        main_col = main_col.push(editor_widget);

        // 5. Status Bar (24 px)
        let pos = active_doc.cursor_position();
        let sel_len = active_doc.selection_char_len();
        let total_lines = active_doc.line_count();
        let byte_label = format_bytes(active_doc.byte_len());
        let zoom_pct =
            ((self.font_size / metrics::DEFAULT_EDITOR_FONT_SIZE) * 100.0).round() as u32;

        let mut left_status = row![
            text(format!(
                "Ln {}, Col {}   Sel {}",
                pos.line, pos.column, sel_len
            ))
            .font(Font::MONOSPACE)
            .size(metrics::CAPTION_FONT_SIZE)
            .color(p.text_secondary),
            text(format!("{total_lines} lines · {byte_label}"))
                .font(Font::MONOSPACE)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_muted),
        ]
        .spacing(16)
        .align_y(Alignment::Center);

        if active_doc.had_lossy_bytes() {
            left_status = left_status.push(
                text("Lossy decode")
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.status_warning),
            );
        }

        if let Some((ref msg, is_err)) = self.status_notice {
            left_status = left_status.push(
                button(text(msg).size(metrics::CAPTION_FONT_SIZE).color(if is_err {
                    p.status_error
                } else {
                    p.status_success
                }))
                .padding([0, 4])
                .style(ghost_button_style(p))
                .on_press(Message::DismissNotice),
            );
        }

        let right_status = row![
            button(
                text(format!("{zoom_pct}%"))
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE),
            )
            .padding([1, 6])
            .style(ghost_button_style(p))
            .on_press(Message::ZoomStep(0)),
            button(
                text(active_doc.line_ending().label())
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE),
            )
            .padding([1, 6])
            .style(ghost_button_style(p))
            .on_press(Message::CycleLineEnding),
            button(
                text(active_doc.encoding().label())
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE),
            )
            .padding([1, 6])
            .style(ghost_button_style(p))
            .on_press(Message::CycleEncoding),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let status_bar = container(
            row![left_status, space().width(Length::Fill), right_status]
                .padding(Padding::from([0, 12]))
                .align_y(Alignment::Center),
        )
        .height(metrics::STATUS_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let base_ui: Element<'_, Message> = main_col
            .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
            .push(status_bar)
            .into();

        // 6. Layer dropdown menu (when open) + thin frameless resize strips
        let resize_overlay = column![
            mouse_area(space().width(Length::Fill).height(3.0))
                .on_press(Message::StartResize(Direction::North))
                .interaction(iced::mouse::Interaction::ResizingVertically),
            row![
                mouse_area(space().width(3.0).height(Length::Fill))
                    .on_press(Message::StartResize(Direction::West))
                    .interaction(iced::mouse::Interaction::ResizingHorizontally),
                space().width(Length::Fill).height(Length::Fill),
                mouse_area(space().width(3.0).height(Length::Fill))
                    .on_press(Message::StartResize(Direction::East))
                    .interaction(iced::mouse::Interaction::ResizingHorizontally),
            ]
            .height(Length::Fill),
            mouse_area(space().width(Length::Fill).height(3.0))
                .on_press(Message::StartResize(Direction::South))
                .interaction(iced::mouse::Interaction::ResizingVertically),
        ];

        if let Some(menu_kind) = self.open_menu {
            let left_offset = match menu_kind {
                MenuKind::File => 34.0,
                MenuKind::Edit => 74.0,
                MenuKind::Search => 114.0,
                MenuKind::View => 168.0,
                MenuKind::Tools => 210.0,
            };
            let popup = self.build_menu_popup(menu_kind, p);
            let menu_layer = mouse_area(
                column![
                    space().height(metrics::TITLE_BAR_HEIGHT),
                    row![space().width(left_offset), popup],
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .on_press(Message::CloseMenu);

            stack![base_ui, resize_overlay, menu_layer].into()
        } else {
            stack![base_ui, resize_overlay].into()
        }
    }

    fn build_menu_popup(&self, kind: MenuKind, p: ZpadPalette) -> Element<'_, Message> {
        let content: Element<'_, Message> = match kind {
            MenuKind::File => column![
                menu_item("New Tab", "Ctrl+N", Message::NewTab, p),
                menu_item("Open...", "Ctrl+O", Message::OpenFileDialog, p),
                menu_sep(p),
                menu_item("Save", "Ctrl+S", Message::SaveActiveTab, p),
                menu_item("Save As...", "Ctrl+Alt+S", Message::SaveActiveTabAs, p),
                menu_item("Save All", "Ctrl+Shift+S", Message::SaveAllTabs, p),
                menu_sep(p),
                menu_item("Close Tab", "Ctrl+W", Message::CloseTab(self.active_tab), p),
                menu_item("Exit", "Alt+F4", Message::CloseWindow, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::Edit => column![].into(),
            MenuKind::Search => column![
                menu_item("Find...", "Ctrl+F", Message::OpenFindBar(false), p),
                menu_item("Replace...", "Ctrl+H", Message::OpenFindBar(true), p),
                menu_item("Find Next", "F3", Message::FindNext, p),
                menu_item("Find Previous", "Shift+F3", Message::FindPrev, p),
                menu_sep(p),
                menu_item("Go to Line...", "Ctrl+G", Message::OpenGoToLine, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::View => column![
                menu_item(
                    match self.theme_mode {
                        ThemeMode::SlateDark => "Switch to Zpad Paper (Light)",
                        ThemeMode::PaperLight => "Switch to Zpad Slate (Dark)",
                    },
                    "",
                    Message::ToggleTheme,
                    p,
                ),
                menu_sep(p),
                menu_item("Zoom In", "Ctrl++", Message::ZoomStep(1), p),
                menu_item("Zoom Out", "Ctrl+-", Message::ZoomStep(-1), p),
                menu_item("Restore Default Zoom", "Ctrl+0", Message::ZoomStep(0), p),
            ]
            .spacing(2)
            .into(),
            MenuKind::Tools => column![
                menu_item(
                    "Sort Lines (A–Z)",
                    "",
                    Message::ApplyTransform(TransformKind::SortLexAsc),
                    p,
                ),
                menu_item(
                    "Sort Lines (Numeric)",
                    "",
                    Message::ApplyTransform(TransformKind::SortNumericAsc),
                    p,
                ),
                menu_item(
                    "Deduplicate Lines",
                    "",
                    Message::ApplyTransform(TransformKind::DedupLines),
                    p,
                ),
                menu_item(
                    "Trim Whitespace",
                    "",
                    Message::ApplyTransform(TransformKind::TrimLines),
                    p,
                ),
                menu_item(
                    "Remove Empty Lines",
                    "",
                    Message::ApplyTransform(TransformKind::RemoveEmptyLines),
                    p,
                ),
                menu_sep(p),
                menu_item(
                    "Base64 Encode",
                    "",
                    Message::ApplyTransform(TransformKind::Base64Encode),
                    p,
                ),
                menu_item(
                    "Base64 Decode",
                    "",
                    Message::ApplyTransform(TransformKind::Base64Decode),
                    p,
                ),
                menu_item(
                    "URL Encode",
                    "",
                    Message::ApplyTransform(TransformKind::UrlEncode),
                    p,
                ),
                menu_item(
                    "URL Decode",
                    "",
                    Message::ApplyTransform(TransformKind::UrlDecode),
                    p,
                ),
                menu_sep(p),
                menu_item(
                    "JSON Pretty-Print",
                    "",
                    Message::ApplyTransform(TransformKind::JsonPretty),
                    p,
                ),
                menu_item(
                    "JSON Minify",
                    "",
                    Message::ApplyTransform(TransformKind::JsonMinify),
                    p,
                ),
            ]
            .spacing(2)
            .into(),
        };

        if kind == MenuKind::Edit {
            let edit_content = column![
                menu_item("Undo", "Ctrl+Z", Message::Editor(EditorEvent::Undo), p),
                menu_item("Redo", "Ctrl+Y", Message::Editor(EditorEvent::Redo), p),
                menu_sep(p),
                menu_item("Cut", "Ctrl+X", Message::Editor(EditorEvent::Cut), p),
                menu_item("Copy", "Ctrl+C", Message::Editor(EditorEvent::Copy), p),
                menu_item("Paste", "Ctrl+V", Message::TriggerMenuPaste, p),
                menu_item(
                    "Select All",
                    "Ctrl+A",
                    Message::Editor(EditorEvent::SelectAll),
                    p,
                ),
                menu_sep(p),
                menu_item(
                    "Duplicate Line",
                    "Ctrl+D",
                    Message::Editor(EditorEvent::DuplicateLine),
                    p,
                ),
                menu_item(
                    "Delete Line",
                    "Ctrl+L",
                    Message::Editor(EditorEvent::DeleteLine),
                    p,
                ),
                menu_item(
                    "Move Line Up",
                    "Ctrl+Shift+Up",
                    Message::Editor(EditorEvent::MoveLine { down: false }),
                    p,
                ),
                menu_item(
                    "Move Line Down",
                    "Ctrl+Shift+Down",
                    Message::Editor(EditorEvent::MoveLine { down: true }),
                    p,
                ),
                menu_sep(p),
                menu_item(
                    "Indent",
                    "Tab",
                    Message::Editor(EditorEvent::Indent { unindent: false }),
                    p,
                ),
                menu_item(
                    "Unindent",
                    "Shift+Tab",
                    Message::Editor(EditorEvent::Indent { unindent: true }),
                    p,
                ),
            ]
            .spacing(2);
            return container(edit_content)
                .padding(6)
                .width(Length::Fixed(245.0))
                .style(menu_popup_style(p))
                .into();
        }

        container(content)
            .padding(6)
            .width(Length::Fixed(245.0))
            .style(menu_popup_style(p))
            .into()
    }

    fn create_new_tab(&mut self) {
        let id = fresh_tab_id(self.next_untitled_num);
        let title = format!("Untitled {}", self.next_untitled_num);
        self.next_untitled_num += 1;
        self.tabs.push(Document::new_untitled(id, title));
        self.active_tab = self.tabs.len() - 1;
        self.editor_focused = true;
        self.persist_session();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            let id = fresh_tab_id(self.next_untitled_num);
            let title = format!("Untitled {}", self.next_untitled_num);
            self.next_untitled_num += 1;
            self.tabs.push(Document::new_untitled(id, title));
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > idx {
            self.active_tab -= 1;
        }
        self.editor_focused = true;
        self.persist_session();
    }

    fn open_path(&mut self, path: PathBuf) {
        if let Some(existing) = self
            .tabs
            .iter()
            .position(|d| d.path().is_some_and(|p| p == path))
        {
            self.active_tab = existing;
            self.editor_focused = true;
            self.persist_session();
            return;
        }
        let id = fresh_tab_id(self.tabs.len() + 1);
        match Document::load_from_path(id, &path) {
            Ok(doc) => {
                if self.tabs.len() == 1
                    && self.tabs[0].path().is_none()
                    && !self.tabs[0].is_dirty()
                    && self.tabs[0].byte_len() == 0
                {
                    self.tabs[0] = doc;
                    self.active_tab = 0;
                } else {
                    self.tabs.push(doc);
                    self.active_tab = self.tabs.len() - 1;
                }
                self.editor_focused = true;
                self.status_notice = Some((format!("Opened {}", path.display()), false));
                self.persist_session();
            }
            Err(err) => {
                self.status_notice = Some((format!("Open failed: {err}"), true));
            }
        }
    }

    fn save_active(&mut self, force_save_as: bool) {
        let doc = &mut self.tabs[self.active_tab];
        let target = if force_save_as || doc.path().is_none() {
            rfd::FileDialog::new()
                .set_file_name(doc.title())
                .save_file()
        } else {
            doc.path().map(PathBuf::from)
        };
        let Some(path) = target else {
            return;
        };
        match doc.save_to_path(&path) {
            Ok(()) => {
                self.status_notice = Some((format!("Saved {}", doc.title()), false));
                self.persist_session();
            }
            Err(err) => {
                self.status_notice = Some((format!("Save failed: {err}"), true));
            }
        }
    }

    fn save_all(&mut self) {
        let mut saved_count = 0usize;
        for doc in &mut self.tabs {
            if let Some(path) = doc.path().map(PathBuf::from)
                && doc.is_dirty()
                && doc.save_to_path(&path).is_ok()
            {
                saved_count += 1;
            }
        }
        self.persist_session();
        self.status_notice = Some((format!("Saved {saved_count} file(s)"), false));
    }

    fn refresh_matches(&mut self) {
        let doc = &self.tabs[self.active_tab];
        if self.find_query.is_empty() {
            self.matches.clear();
            self.active_match_idx = None;
            return;
        }
        match doc.find_all(&self.find_query, &self.search_opts) {
            Ok(hits) => {
                self.matches = hits;
                self.active_match_idx = if self.matches.is_empty() {
                    None
                } else {
                    Some(0)
                };
                self.status_notice = None;
            }
            Err(err) => {
                self.matches.clear();
                self.active_match_idx = None;
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn jump_match(&mut self, forward: bool) {
        if self.matches.is_empty() {
            self.refresh_matches();
        }
        if self.matches.is_empty() {
            return;
        }
        let doc = &mut self.tabs[self.active_tab];
        let cur = doc.cursor_byte();
        let chosen = if forward {
            find_next(&self.matches, cur + 1)
        } else {
            find_prev(&self.matches, cur)
        };
        if let Some((idx, m)) = chosen {
            self.active_match_idx = Some(idx);
            doc.set_selection(m.start, m.end);
        }
    }

    fn replace_current_match(&mut self) {
        if self.matches.is_empty() || self.find_query.is_empty() {
            return;
        }
        let idx = self
            .active_match_idx
            .unwrap_or(0)
            .min(self.matches.len() - 1);
        let m = self.matches[idx];
        let doc = &mut self.tabs[self.active_tab];
        doc.set_selection(m.start, m.end);
        doc.insert_text(&self.replace_query);
        self.persist_session();
        self.refresh_matches();
        self.jump_match(true);
    }

    fn replace_all_matches(&mut self) {
        if self.find_query.is_empty() {
            return;
        }
        let doc = &mut self.tabs[self.active_tab];
        match doc.replace_all(&self.find_query, &self.replace_query, &self.search_opts) {
            Ok(count) => {
                self.persist_session();
                self.refresh_matches();
                self.status_notice = Some((format!("Replaced {count} match(es)"), false));
            }
            Err(err) => {
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn apply_transform(&mut self, kind: TransformKind) {
        let doc = &mut self.tabs[self.active_tab];
        let selected = doc.selected_text();
        let src = selected.clone().unwrap_or_else(|| doc.text());
        let res: Result<String, String> = match kind {
            TransformKind::SortLexAsc => Ok(sort_lines(&src, SortMode::LexAsc)),
            TransformKind::SortNumericAsc => Ok(sort_lines(&src, SortMode::NumericAsc)),
            TransformKind::DedupLines => Ok(deduplicate_lines(&src)),
            TransformKind::TrimLines => Ok(trim_lines(&src, true, true)),
            TransformKind::RemoveEmptyLines => Ok(remove_empty_lines(&src, true)),
            TransformKind::Base64Encode => Ok(base64_encode(&src)),
            TransformKind::Base64Decode => base64_decode(&src).map_err(|e| e.to_string()),
            TransformKind::UrlEncode => Ok(url_encode(&src)),
            TransformKind::UrlDecode => url_decode(&src).map_err(|e| e.to_string()),
            TransformKind::JsonPretty => json_pretty(&src).map_err(|e| e.to_string()),
            TransformKind::JsonMinify => json_minify(&src).map_err(|e| e.to_string()),
        };

        match res {
            Ok(out) => {
                if selected.is_some() {
                    doc.insert_text(&out);
                } else {
                    doc.replace_all_text(&out);
                }
                self.after_doc_edit();
                self.status_notice = Some(("Transform applied".to_owned(), false));
            }
            Err(err) => {
                self.status_notice = Some((err, true));
            }
        }
    }

    fn persist_session(&self) {
        let Some(ref store) = self.session else {
            return;
        };
        let _ = store.save_workspace(
            &self.tabs,
            self.active_tab,
            self.next_untitled_num,
            self.theme_mode,
        );
    }
}

fn menu_btn<'a>(
    label: &'a str,
    kind: MenuKind,
    open_menu: Option<MenuKind>,
    p: ZpadPalette,
) -> Element<'a, Message> {
    button(text(label).size(metrics::UI_FONT_SIZE))
        .padding([4, 9])
        .style(menu_trigger_style(p, open_menu == Some(kind)))
        .on_press(Message::ToggleMenu(kind))
        .into()
}

fn menu_item<'a>(
    label: &'a str,
    shortcut: &'a str,
    msg: Message,
    p: ZpadPalette,
) -> Element<'a, Message> {
    button(
        row![
            text(label).size(metrics::UI_FONT_SIZE),
            space().width(Length::Fill),
            text(shortcut)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_muted),
        ]
        .align_y(Alignment::Center),
    )
    .padding([5, 10])
    .width(Length::Fill)
    .style(menu_item_style(p))
    .on_press(msg)
    .into()
}

fn menu_sep<'a>(p: ZpadPalette) -> Element<'a, Message> {
    container(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
        .padding([3, 6])
        .width(Length::Fill)
        .into()
}

fn fresh_tab_id(seq: usize) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("tab-{ms}-{seq}")
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
