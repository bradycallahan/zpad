//! Zpad — Fast, zero-bloat native Rust text editor & scratchpad.

mod editor_widget;
mod icons;
mod theme;

use editor_widget::{EditorEvent, EditorView, MoveKind};
use iced::keyboard::{self, Key, key};
use iced::widget::{
    button, column, container, image, mouse_area, operation, row, scrollable, space, stack, text,
    text_input,
};
use iced::window::{self, Direction};
use iced::{Alignment, Element, Font, Length, Padding, Size, Subscription, Task, Theme, clipboard};
use icons::{ChromeIconKind, chrome_icon};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use theme::{
    ZpadPalette, accent_rule_style, canvas_surface_style, chrome_bar_style, diff_row_style,
    divider_style, ghost_button_style, input_style, menu_item_style, menu_popup_style,
    menu_trigger_style, metrics, palette_row_style, subtle_button_style, tab_button_style,
    window_control_style, window_frame_style,
};
use zpad_core::search::{SearchOptions, find_next, find_prev};
use zpad_core::transforms::{
    SortMode, base64_decode, base64_encode, deduplicate_lines, json_minify, json_pretty,
    remove_empty_lines, sort_lines, trim_lines, url_decode, url_encode,
};
use zpad_core::{DiffReport, DiffTag, Document, LineEnding, SearchMatch, TextEncoding, diff_texts};
use zpad_highlight::{HighlightCache, SyntaxLanguage};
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
            size: Size::new(1180.0, 770.0),
            min_size: Some(Size::new(660.0, 420.0)),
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
    Compare,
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
struct TabSearchHit {
    tab_idx: usize,
    tab_title: String,
    line_1based: usize,
    start_byte: usize,
    end_byte: usize,
    preview: String,
}

#[derive(Debug, Clone)]
enum Message {
    Noop,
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
    ToggleWhitespace,
    CycleLanguage,
    SetLanguage(SyntaxLanguage),
    OpenFindBar(bool),
    FindAllInOpenTabs,
    JumpSearchResult(usize),
    CloseSearchResults,
    OpenGoToLine,
    GoToLineChanged(String),
    SubmitGoToLine,
    OpenCommandPalette,
    PaletteQueryChanged(String),
    RunPaletteSelected,
    RunPaletteAction(PaletteAction),
    CloseOverlays,
    FindQueryChanged(String),
    ReplaceQueryChanged(String),
    ToggleCaseSensitive,
    ToggleRegex,
    ToggleWholeWord,
    FindNext,
    FindPrev,
    ReplaceOne,
    ReplaceAll,
    ToggleBookmark,
    JumpBookmark(bool),
    CopyBookmarkedLines,
    DeleteBookmarkedLines,
    KeepOnlyBookmarkedLines,
    ClearBookmarks,
    StartCompareWith(usize),
    CloseCompare,
    CycleLineEnding,
    CycleEncoding,
    ZoomStep(i8),
    ApplyTransform(TransformKind),
    DismissNotice,
    KeyboardEvent(keyboard::Event),
    MouseWheel(iced::mouse::ScrollDelta),
}

#[derive(Debug, Clone)]
enum PaletteAction {
    NewTab,
    OpenFile,
    Save,
    SaveAs,
    SaveAll,
    Find,
    Replace,
    FindInAllTabs,
    GoToLine,
    ToggleBookmark,
    NextBookmark,
    CopyBookmarks,
    DeleteBookmarks,
    KeepOnlyBookmarks,
    ToggleWhitespace,
    ToggleTheme,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CycleEol,
    CycleEncoding,
    SetPlainText,
    SetAutoSyntax,
    SetLanguage(String),
    Transform(TransformKind),
    SwitchTab(usize),
    CompareTab(usize),
}

struct PaletteCommand {
    label: String,
    shortcut: String,
    action: PaletteAction,
}

struct CompareState {
    left_title: String,
    right_title: String,
    report: DiffReport,
}

struct ZpadApp {
    window_id: Option<window::Id>,
    last_title_click: Option<Instant>,
    tabs: Vec<Document>,
    tab_languages: Vec<SyntaxLanguage>,
    active_tab: usize,
    next_untitled_num: usize,
    theme_mode: ThemeMode,
    font_size: f32,
    show_whitespace: bool,
    editor_focused: bool,
    open_menu: Option<MenuKind>,
    session: Option<SessionStore>,
    highlight_cache: RefCell<HighlightCache>,
    show_find: bool,
    show_replace: bool,
    show_goto: bool,
    show_palette: bool,
    palette_query: String,
    palette_idx: usize,
    goto_input: String,
    find_query: String,
    replace_query: String,
    search_opts: SearchOptions,
    matches: Vec<SearchMatch>,
    active_match_idx: Option<usize>,
    search_results: Vec<TabSearchHit>,
    show_results_panel: bool,
    compare_view: Option<CompareState>,
    status_notice: Option<(String, bool)>,
    modifiers: keyboard::Modifiers,
    find_input_id: iced::widget::Id,
    goto_input_id: iced::widget::Id,
    palette_input_id: iced::widget::Id,
    emblem_handle: image::Handle,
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

        let tab_languages = vec![SyntaxLanguage::Auto; tabs.len()];

        let app = Self {
            window_id: None,
            last_title_click: None,
            tabs,
            tab_languages,
            active_tab,
            next_untitled_num,
            theme_mode,
            font_size: metrics::DEFAULT_EDITOR_FONT_SIZE,
            show_whitespace: false,
            editor_focused: true,
            open_menu: None,
            session,
            highlight_cache: RefCell::new(HighlightCache::new()),
            show_find: false,
            show_replace: false,
            show_goto: false,
            show_palette: false,
            palette_query: String::new(),
            palette_idx: 0,
            goto_input: String::new(),
            find_query: String::new(),
            replace_query: String::new(),
            search_opts: SearchOptions::default(),
            matches: Vec::new(),
            active_match_idx: None,
            search_results: Vec::new(),
            show_results_panel: false,
            compare_view: None,
            status_notice: notice,
            modifiers: keyboard::Modifiers::empty(),
            find_input_id: iced::widget::Id::unique(),
            goto_input_id: iced::widget::Id::unique(),
            palette_input_id: iced::widget::Id::unique(),
            emblem_handle: image::Handle::from_bytes(TITLE_EMBLEM_PNG),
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
            Message::Noop => {}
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
                    self.compare_view = None;
                    self.editor_focused = true;
                    self.persist_session();
                    if self.show_find && !self.find_query.is_empty() {
                        self.refresh_matches();
                    }
                }
            }
            Message::NewTab => {
                self.open_menu = None;
                self.compare_view = None;
                self.create_new_tab();
            }
            Message::CloseTab(idx) => {
                self.open_menu = None;
                self.compare_view = None;
                self.close_tab(idx);
            }
            Message::NextTab => {
                self.open_menu = None;
                if self.tabs.len() > 1 {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.compare_view = None;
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
                    self.compare_view = None;
                    self.persist_session();
                }
            }
            Message::OpenFileDialog => {
                self.open_menu = None;
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.compare_view = None;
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
            Message::ToggleWhitespace => {
                self.open_menu = None;
                self.show_whitespace = !self.show_whitespace;
            }
            Message::CycleLanguage => {
                self.open_menu = None;
                let presets = [
                    SyntaxLanguage::Auto,
                    SyntaxLanguage::PlainText,
                    SyntaxLanguage::Named("Rust".to_owned()),
                    SyntaxLanguage::Named("Python".to_owned()),
                    SyntaxLanguage::Named("JavaScript".to_owned()),
                    SyntaxLanguage::Named("JSON".to_owned()),
                    SyntaxLanguage::Named("Markdown".to_owned()),
                    SyntaxLanguage::Named("SQL".to_owned()),
                    SyntaxLanguage::Named("HTML".to_owned()),
                    SyntaxLanguage::Named("XML".to_owned()),
                ];
                let cur = &self.tab_languages[self.active_tab];
                let idx = presets.iter().position(|x| x == cur).unwrap_or(0);
                self.tab_languages[self.active_tab] = presets[(idx + 1) % presets.len()].clone();
            }
            Message::SetLanguage(lang) => {
                self.open_menu = None;
                self.tab_languages[self.active_tab] = lang;
            }
            Message::OpenFindBar(with_replace) => {
                self.open_menu = None;
                self.show_goto = false;
                self.show_palette = false;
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
            Message::FindAllInOpenTabs => {
                self.open_menu = None;
                self.run_find_in_all_tabs();
            }
            Message::JumpSearchResult(idx) => {
                if let Some(hit) = self.search_results.get(idx).cloned()
                    && hit.tab_idx < self.tabs.len()
                {
                    self.active_tab = hit.tab_idx;
                    self.compare_view = None;
                    self.tabs[hit.tab_idx].set_selection(hit.start_byte, hit.end_byte);
                    self.editor_focused = true;
                }
            }
            Message::CloseSearchResults => {
                self.show_results_panel = false;
                self.editor_focused = true;
            }
            Message::OpenGoToLine => {
                self.open_menu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_palette = false;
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
                    self.tabs[self.active_tab].goto_line(line);
                    self.show_goto = false;
                    self.editor_focused = true;
                    self.persist_session();
                }
            }
            Message::OpenCommandPalette => {
                self.open_menu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_goto = false;
                self.show_palette = true;
                self.palette_query.clear();
                self.palette_idx = 0;
                self.editor_focused = false;
                return operation::focus(self.palette_input_id.clone());
            }
            Message::PaletteQueryChanged(q) => {
                self.palette_query = q;
                self.palette_idx = 0;
            }
            Message::RunPaletteSelected => {
                let cmds = self.filtered_palette_commands();
                if let Some(cmd) = cmds.get(self.palette_idx) {
                    let action = cmd.action.clone();
                    self.show_palette = false;
                    self.editor_focused = true;
                    return self.execute_palette_action(action);
                }
            }
            Message::RunPaletteAction(action) => {
                self.show_palette = false;
                self.editor_focused = true;
                return self.execute_palette_action(action);
            }
            Message::CloseOverlays => {
                self.open_menu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_goto = false;
                self.show_palette = false;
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
            Message::ToggleBookmark => {
                self.open_menu = None;
                self.tabs[self.active_tab].toggle_bookmark_at_cursor();
            }
            Message::JumpBookmark(forward) => {
                self.open_menu = None;
                if !self.tabs[self.active_tab].jump_bookmark(forward) {
                    self.status_notice = Some(("No bookmarks in current tab".to_owned(), false));
                }
            }
            Message::CopyBookmarkedLines => {
                self.open_menu = None;
                let text = self.tabs[self.active_tab].copy_bookmarked_lines();
                if text.is_empty() {
                    self.status_notice = Some(("No bookmarked lines".to_owned(), false));
                } else {
                    let count = self.tabs[self.active_tab].bookmark_count();
                    self.status_notice =
                        Some((format!("Copied {count} bookmarked line(s)"), false));
                    return clipboard::write(text);
                }
            }
            Message::DeleteBookmarkedLines => {
                self.open_menu = None;
                let removed = self.tabs[self.active_tab].filter_bookmarked_lines(false);
                self.after_doc_edit();
                self.status_notice = Some((format!("Removed {removed} bookmarked line(s)"), false));
            }
            Message::KeepOnlyBookmarkedLines => {
                self.open_menu = None;
                let removed = self.tabs[self.active_tab].filter_bookmarked_lines(true);
                self.after_doc_edit();
                self.status_notice = Some((format!("Removed {removed} unmarked line(s)"), false));
            }
            Message::ClearBookmarks => {
                self.open_menu = None;
                self.tabs[self.active_tab].clear_bookmarks();
            }
            Message::StartCompareWith(other_idx) => {
                self.open_menu = None;
                if other_idx < self.tabs.len() && other_idx != self.active_tab {
                    let left = &self.tabs[self.active_tab];
                    let right = &self.tabs[other_idx];
                    let report = diff_texts(&left.text(), &right.text());
                    self.compare_view = Some(CompareState {
                        left_title: left.title().to_owned(),
                        right_title: right.title().to_owned(),
                        report,
                    });
                }
            }
            Message::CloseCompare => {
                self.compare_view = None;
                self.editor_focused = true;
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

                    if self.show_palette {
                        match key.as_ref() {
                            Key::Named(key::Named::ArrowDown) => {
                                let count = self.filtered_palette_commands().len();
                                if count > 0 {
                                    self.palette_idx = (self.palette_idx + 1) % count;
                                }
                                return Task::none();
                            }
                            Key::Named(key::Named::ArrowUp) => {
                                let count = self.filtered_palette_commands().len();
                                if count > 0 {
                                    self.palette_idx = if self.palette_idx == 0 {
                                        count - 1
                                    } else {
                                        self.palette_idx - 1
                                    };
                                }
                                return Task::none();
                            }
                            Key::Named(key::Named::Escape) => {
                                return self.update(Message::CloseOverlays);
                            }
                            _ => {}
                        }
                    }

                    if ctrl && !alt {
                        match key.as_ref() {
                            Key::Character("p") | Key::Character("P") if shift => {
                                return self.update(Message::OpenCommandPalette);
                            }
                            Key::Character("f") | Key::Character("F") if shift => {
                                if self.find_query.is_empty() {
                                    return self.update(Message::OpenFindBar(false));
                                }
                                return self.update(Message::FindAllInOpenTabs);
                            }
                            Key::Character("n") => {
                                self.open_menu = None;
                                self.compare_view = None;
                                self.create_new_tab();
                            }
                            Key::Character("o") => {
                                self.open_menu = None;
                                if let Some(path) = rfd::FileDialog::new().pick_file() {
                                    self.compare_view = None;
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
                                self.compare_view = None;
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
                            Key::Named(key::Named::F2) => {
                                return self.update(Message::ToggleBookmark);
                            }
                            _ => {}
                        }
                    } else if ctrl && alt {
                        match key.as_ref() {
                            Key::Character("s") => {
                                self.open_menu = None;
                                self.save_active(true);
                            }
                            Key::Character("c") if self.tabs.len() > 1 => {
                                let other = (self.active_tab + 1) % self.tabs.len();
                                return self.update(Message::StartCompareWith(other));
                            }
                            _ => {}
                        }
                    } else if alt && matches!(key.as_ref(), Key::Character("z")) {
                        return self.update(Message::ToggleWhitespace);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::Escape)) {
                        return self.update(Message::CloseOverlays);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F3)) {
                        self.jump_match(!shift);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F2)) {
                        return self.update(Message::JumpBookmark(!shift));
                    }
                }
                _ => {}
            },
        }
        Task::none()
    }

    fn execute_palette_action(&mut self, action: PaletteAction) -> Task<Message> {
        match action {
            PaletteAction::NewTab => self.update(Message::NewTab),
            PaletteAction::OpenFile => self.update(Message::OpenFileDialog),
            PaletteAction::Save => self.update(Message::SaveActiveTab),
            PaletteAction::SaveAs => self.update(Message::SaveActiveTabAs),
            PaletteAction::SaveAll => self.update(Message::SaveAllTabs),
            PaletteAction::Find => self.update(Message::OpenFindBar(false)),
            PaletteAction::Replace => self.update(Message::OpenFindBar(true)),
            PaletteAction::FindInAllTabs => self.update(Message::FindAllInOpenTabs),
            PaletteAction::GoToLine => self.update(Message::OpenGoToLine),
            PaletteAction::ToggleBookmark => self.update(Message::ToggleBookmark),
            PaletteAction::NextBookmark => self.update(Message::JumpBookmark(true)),
            PaletteAction::CopyBookmarks => self.update(Message::CopyBookmarkedLines),
            PaletteAction::DeleteBookmarks => self.update(Message::DeleteBookmarkedLines),
            PaletteAction::KeepOnlyBookmarks => self.update(Message::KeepOnlyBookmarkedLines),
            PaletteAction::ToggleWhitespace => self.update(Message::ToggleWhitespace),
            PaletteAction::ToggleTheme => self.update(Message::ToggleTheme),
            PaletteAction::ZoomIn => self.update(Message::ZoomStep(1)),
            PaletteAction::ZoomOut => self.update(Message::ZoomStep(-1)),
            PaletteAction::ZoomReset => self.update(Message::ZoomStep(0)),
            PaletteAction::CycleEol => self.update(Message::CycleLineEnding),
            PaletteAction::CycleEncoding => self.update(Message::CycleEncoding),
            PaletteAction::SetPlainText => {
                self.update(Message::SetLanguage(SyntaxLanguage::PlainText))
            }
            PaletteAction::SetAutoSyntax => self.update(Message::SetLanguage(SyntaxLanguage::Auto)),
            PaletteAction::SetLanguage(name) => {
                self.update(Message::SetLanguage(SyntaxLanguage::Named(name)))
            }
            PaletteAction::Transform(t) => self.update(Message::ApplyTransform(t)),
            PaletteAction::SwitchTab(idx) => self.update(Message::SelectTab(idx)),
            PaletteAction::CompareTab(idx) => self.update(Message::StartCompareWith(idx)),
        }
    }

    fn filtered_palette_commands(&self) -> Vec<PaletteCommand> {
        let mut cmds = vec![
            PaletteCommand {
                label: "File: New Tab".into(),
                shortcut: "Ctrl+N".into(),
                action: PaletteAction::NewTab,
            },
            PaletteCommand {
                label: "File: Open...".into(),
                shortcut: "Ctrl+O".into(),
                action: PaletteAction::OpenFile,
            },
            PaletteCommand {
                label: "File: Save".into(),
                shortcut: "Ctrl+S".into(),
                action: PaletteAction::Save,
            },
            PaletteCommand {
                label: "File: Save As...".into(),
                shortcut: "Ctrl+Alt+S".into(),
                action: PaletteAction::SaveAs,
            },
            PaletteCommand {
                label: "File: Save All".into(),
                shortcut: "Ctrl+Shift+S".into(),
                action: PaletteAction::SaveAll,
            },
            PaletteCommand {
                label: "Search: Find".into(),
                shortcut: "Ctrl+F".into(),
                action: PaletteAction::Find,
            },
            PaletteCommand {
                label: "Search: Replace".into(),
                shortcut: "Ctrl+H".into(),
                action: PaletteAction::Replace,
            },
            PaletteCommand {
                label: "Search: Find All in Open Tabs".into(),
                shortcut: "Ctrl+Shift+F".into(),
                action: PaletteAction::FindInAllTabs,
            },
            PaletteCommand {
                label: "Search: Go to Line".into(),
                shortcut: "Ctrl+G".into(),
                action: PaletteAction::GoToLine,
            },
            PaletteCommand {
                label: "Bookmark: Toggle Current Line".into(),
                shortcut: "Ctrl+F2".into(),
                action: PaletteAction::ToggleBookmark,
            },
            PaletteCommand {
                label: "Bookmark: Next Bookmark".into(),
                shortcut: "F2".into(),
                action: PaletteAction::NextBookmark,
            },
            PaletteCommand {
                label: "Bookmark: Copy Bookmarked Lines".into(),
                shortcut: String::new(),
                action: PaletteAction::CopyBookmarks,
            },
            PaletteCommand {
                label: "Bookmark: Delete Bookmarked Lines".into(),
                shortcut: String::new(),
                action: PaletteAction::DeleteBookmarks,
            },
            PaletteCommand {
                label: "Bookmark: Keep Only Bookmarked Lines".into(),
                shortcut: String::new(),
                action: PaletteAction::KeepOnlyBookmarks,
            },
            PaletteCommand {
                label: "View: Toggle Whitespace Markers".into(),
                shortcut: "Alt+Z".into(),
                action: PaletteAction::ToggleWhitespace,
            },
            PaletteCommand {
                label: "View: Toggle Dark / Light Theme".into(),
                shortcut: String::new(),
                action: PaletteAction::ToggleTheme,
            },
            PaletteCommand {
                label: "View: Zoom In / Out / Reset".into(),
                shortcut: "Ctrl++ / Ctrl+0".into(),
                action: PaletteAction::ZoomIn,
            },
            PaletteCommand {
                label: "View: Zoom Out".into(),
                shortcut: "Ctrl+-".into(),
                action: PaletteAction::ZoomOut,
            },
            PaletteCommand {
                label: "View: Reset Zoom (100%)".into(),
                shortcut: "Ctrl+0".into(),
                action: PaletteAction::ZoomReset,
            },
            PaletteCommand {
                label: "Document: Cycle Line Endings (CRLF/LF/CR)".into(),
                shortcut: String::new(),
                action: PaletteAction::CycleEol,
            },
            PaletteCommand {
                label: "Document: Cycle Encoding".into(),
                shortcut: String::new(),
                action: PaletteAction::CycleEncoding,
            },
            PaletteCommand {
                label: "Syntax: Auto-Detect".into(),
                shortcut: String::new(),
                action: PaletteAction::SetAutoSyntax,
            },
            PaletteCommand {
                label: "Syntax: Plain Text".into(),
                shortcut: String::new(),
                action: PaletteAction::SetPlainText,
            },
            PaletteCommand {
                label: "Transform: Sort Lines (A–Z)".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::SortLexAsc),
            },
            PaletteCommand {
                label: "Transform: Sort Lines (Numeric)".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::SortNumericAsc),
            },
            PaletteCommand {
                label: "Transform: Deduplicate Lines".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::DedupLines),
            },
            PaletteCommand {
                label: "Transform: Trim Whitespace".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::TrimLines),
            },
            PaletteCommand {
                label: "Transform: Remove Empty Lines".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::RemoveEmptyLines),
            },
            PaletteCommand {
                label: "Transform: Base64 Encode".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::Base64Encode),
            },
            PaletteCommand {
                label: "Transform: Base64 Decode".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::Base64Decode),
            },
            PaletteCommand {
                label: "Transform: URL Encode".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::UrlEncode),
            },
            PaletteCommand {
                label: "Transform: URL Decode".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::UrlDecode),
            },
            PaletteCommand {
                label: "Transform: JSON Pretty-Print".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::JsonPretty),
            },
            PaletteCommand {
                label: "Transform: JSON Minify".into(),
                shortcut: String::new(),
                action: PaletteAction::Transform(TransformKind::JsonMinify),
            },
        ];

        for lang in [
            "Rust",
            "Python",
            "JavaScript",
            "JSON",
            "Markdown",
            "SQL",
            "HTML",
            "XML",
            "CSS",
        ] {
            cmds.push(PaletteCommand {
                label: format!("Syntax: {lang}"),
                shortcut: String::new(),
                action: PaletteAction::SetLanguage(lang.to_owned()),
            });
        }
        for (i, doc) in self.tabs.iter().enumerate() {
            cmds.push(PaletteCommand {
                label: format!("Tab: Switch to {}", doc.title()),
                shortcut: String::new(),
                action: PaletteAction::SwitchTab(i),
            });
            if i != self.active_tab {
                cmds.push(PaletteCommand {
                    label: format!("Compare: Diff Active Tab with {}", doc.title()),
                    shortcut: String::new(),
                    action: PaletteAction::CompareTab(i),
                });
            }
        }

        let q = self.palette_query.trim().to_lowercase();
        if q.is_empty() {
            return cmds;
        }
        cmds.into_iter()
            .filter(|c| c.label.to_lowercase().contains(&q))
            .collect()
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
            EditorEvent::ToggleBookmark(line_idx) => {
                self.editor_focused = true;
                doc.toggle_bookmark(line_idx);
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
        let dark_mode = self.theme_mode == ThemeMode::SlateDark;
        let active_doc = &self.tabs[self.active_tab];
        let active_lang = &self.tab_languages[self.active_tab];

        // 1. Custom Integrated Windows Title Bar (34 px)
        let menus = row![
            menu_btn("File", MenuKind::File, self.open_menu, p),
            menu_btn("Edit", MenuKind::Edit, self.open_menu, p),
            menu_btn("Search", MenuKind::Search, self.open_menu, p),
            menu_btn("View", MenuKind::View, self.open_menu, p),
            menu_btn("Tools", MenuKind::Tools, self.open_menu, p),
            menu_btn("Compare", MenuKind::Compare, self.open_menu, p),
        ]
        .spacing(1)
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
                container(chrome_icon(
                    ChromeIconKind::Minimize,
                    p.text_secondary,
                    12.0,
                    12.0,
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fixed(46.0))
            .height(Length::Fixed(metrics::TITLE_BAR_HEIGHT))
            .style(window_control_style(p, false))
            .on_press(Message::MinimizeWindow),
            button(
                container(chrome_icon(
                    ChromeIconKind::Maximize,
                    p.text_secondary,
                    12.0,
                    12.0,
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fixed(46.0))
            .height(Length::Fixed(metrics::TITLE_BAR_HEIGHT))
            .style(window_control_style(p, false))
            .on_press(Message::ToggleMaximizeWindow),
            button(
                container(chrome_icon(
                    ChromeIconKind::Close,
                    p.text_primary,
                    12.0,
                    12.0
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fixed(46.0))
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

        // 2. Seamless Tab Strip (32 px): active tab melts into `bg.canvas` (no bottom rule!)
        let mut tab_strip = row![].spacing(0).align_y(Alignment::End);
        for (idx, doc) in self.tabs.iter().enumerate() {
            let is_active = idx == self.active_tab;

            let dirty_dot: Element<'_, Message> = if doc.is_dirty() {
                container(container(space().width(6.0).height(6.0)).style(move |_| {
                    container::Style {
                        background: Some(iced::Background::Color(p.status_dirty)),
                        border: iced::Border {
                            radius: iced::border::Radius::from(3.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }))
                .width(Length::Fixed(10.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .into()
            } else {
                space().width(4.0).into()
            };

            let close_tab_btn = button(
                container(chrome_icon(
                    ChromeIconKind::TabClose,
                    if is_active {
                        p.text_secondary
                    } else {
                        p.text_muted
                    },
                    14.0,
                    14.0,
                ))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(18.0))
            .style(ghost_button_style(p))
            .on_press(Message::CloseTab(idx));

            let tab_btn = button(
                row![
                    text(doc.title()).size(metrics::UI_FONT_SIZE),
                    dirty_dot,
                    close_tab_btn,
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([0, 10])
            .height(Length::Fixed(if is_active {
                metrics::TAB_BAR_HEIGHT - 2.0
            } else {
                metrics::TAB_BAR_HEIGHT - 1.0
            }))
            .style(tab_button_style(p, is_active))
            .on_press(Message::SelectTab(idx));

            let cell: Element<'_, Message> = if is_active {
                column![
                    container(space().width(Length::Fill).height(2.0)).style(accent_rule_style(p)),
                    tab_btn,
                ]
                .into()
            } else {
                column![
                    tab_btn,
                    container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                ]
                .into()
            };

            tab_strip = tab_strip.push(cell);
            if !is_active {
                tab_strip = tab_strip.push(column![
                    container(space().width(1.0).height(metrics::TAB_BAR_HEIGHT - 1.0))
                        .style(chrome_bar_style(p)),
                    container(space().width(1.0).height(1.0)).style(divider_style(p)),
                ]);
            }
        }

        let new_tab_cell = column![
            container(
                button(
                    container(chrome_icon(
                        ChromeIconKind::Plus,
                        p.text_secondary,
                        14.0,
                        14.0
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fixed(26.0))
                .height(Length::Fixed(26.0))
                .style(ghost_button_style(p))
                .on_press(Message::NewTab),
            )
            .padding([2, 6])
            .height(Length::Fixed(metrics::TAB_BAR_HEIGHT - 1.0))
            .width(Length::Fill)
            .align_y(Alignment::Center)
            .style(chrome_bar_style(p)),
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
        ]
        .width(Length::Fill);

        let tab_bar = container(
            row![
                scrollable(tab_strip).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                )),
                new_tab_cell,
            ]
            .align_y(Alignment::End),
        )
        .height(metrics::TAB_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let mut main_col = column![
            title_bar,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            tab_bar,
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
                button(text("Find All Tabs").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, self.show_results_panel))
                    .on_press(Message::FindAllInOpenTabs),
                text(match_badge)
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                space().width(Length::Fill),
                button(
                    container(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0
                    ))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding([3, 5])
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
                button(
                    container(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0
                    ))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding([3, 5])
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

        // 4. Primary Workspace: Side-by-Side Diff OR Virtualized EditorView
        if let Some(ref cmp) = self.compare_view {
            main_col = main_col.push(self.build_compare_view(cmp, p));
        } else {
            let editor_widget: Element<'_, Message> = EditorView::new(
                active_doc,
                p,
                dark_mode,
                self.font_size,
                self.editor_focused
                    && self.open_menu.is_none()
                    && !self.show_palette
                    && !self.show_find
                    && !self.show_goto,
                self.show_whitespace,
                active_lang,
                &self.highlight_cache,
                if self.show_find { &self.matches } else { &[] },
                self.active_match_idx,
                Message::Editor,
            )
            .into();
            main_col = main_col.push(editor_widget);
        }

        // 5. Optional Dockable Bottom "Search Results" Panel
        if self.show_results_panel {
            main_col = main_col
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(self.build_results_panel(p));
        }

        // 6. Rich Status Bar (24 px)
        let pos = active_doc.cursor_position();
        let sel_len = active_doc.selection_char_len();
        let total_lines = active_doc.line_count();
        let byte_label = format_bytes(active_doc.byte_len());
        let zoom_pct =
            ((self.font_size / metrics::DEFAULT_EDITOR_FONT_SIZE) * 100.0).round() as u32;
        let lang_label = active_lang.label(active_doc.path());
        let bm_count = active_doc.bookmark_count();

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

        if bm_count > 0 {
            left_status = left_status.push(
                text(format!("Bookmarks: {bm_count}"))
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.accent_primary),
            );
        }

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
            button(text(lang_label).size(metrics::CAPTION_FONT_SIZE))
                .padding([1, 6])
                .style(ghost_button_style(p))
                .on_press(Message::CycleLanguage),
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

        let framed_ui: Element<'_, Message> = container(
            main_col
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(status_bar),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(window_frame_style(p))
        .into();

        // 7. Non-intrusive edge resize handles (never cover Close button or menu triggers)
        let resize_overlay = column![
            space().height(metrics::TITLE_BAR_HEIGHT),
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
            mouse_area(space().width(Length::Fill).height(4.0))
                .on_press(Message::StartResize(Direction::South))
                .interaction(iced::mouse::Interaction::ResizingVertically),
        ];

        // 8. Layered overlays: Dropdown menu OR Command Palette
        if let Some(menu_kind) = self.open_menu {
            let left_offset = match menu_kind {
                MenuKind::File => 34.0,
                MenuKind::Edit => 72.0,
                MenuKind::Search => 112.0,
                MenuKind::View => 170.0,
                MenuKind::Tools => 214.0,
                MenuKind::Compare => 262.0,
            };
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseMenu);
            let popup = mouse_area(self.build_menu_popup(menu_kind, p)).on_press(Message::Noop);
            let positioned = column![
                space().height(metrics::TITLE_BAR_HEIGHT - 1.0),
                row![space().width(left_offset), popup],
            ];
            stack![framed_ui, resize_overlay, backdrop, positioned].into()
        } else if self.show_palette {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let palette_card = mouse_area(self.build_command_palette(p)).on_press(Message::Noop);
            let centered = column![
                space().height(metrics::TITLE_BAR_HEIGHT + 18.0),
                container(palette_card)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            ];
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else {
            stack![framed_ui, resize_overlay].into()
        }
    }

    fn build_results_panel(&self, p: ZpadPalette) -> Element<'_, Message> {
        let header = container(
            row![
                text(format!(
                    "Search Results — {} match(es) for \"{}\"",
                    self.search_results.len(),
                    self.find_query
                ))
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_primary),
                space().width(Length::Fill),
                button(
                    container(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0
                    ))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding([2, 6])
                .style(ghost_button_style(p))
                .on_press(Message::CloseSearchResults),
            ]
            .padding([4, 12])
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let mut list = column![].spacing(1);
        for (idx, hit) in self.search_results.iter().take(400).enumerate() {
            list = list.push(
                button(
                    row![
                        text(format!("{} : Ln {}", hit.tab_title, hit.line_1based))
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.accent_primary)
                            .width(Length::Fixed(210.0)),
                        text(hit.preview.as_str())
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_primary),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding([3, 12])
                .width(Length::Fill)
                .style(menu_item_style(p))
                .on_press(Message::JumpSearchResult(idx)),
            );
        }

        container(column![
            header,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(list).height(Length::Fill),
        ])
        .height(Length::Fixed(metrics::SEARCH_RESULTS_HEIGHT))
        .width(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_compare_view<'a>(
        &'a self,
        cmp: &'a CompareState,
        p: ZpadPalette,
    ) -> Element<'a, Message> {
        let header = container(
            row![
                text(format!(
                    "Compare:  {}   ↔   {}",
                    cmp.left_title, cmp.right_title
                ))
                .size(metrics::UI_FONT_SIZE)
                .color(p.text_primary),
                text(format!(
                    "+{} / -{}",
                    cmp.report.inserted_lines, cmp.report.deleted_lines
                ))
                .font(Font::MONOSPACE)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.accent_primary),
                space().width(Length::Fill),
                button(text("Close Compare").size(metrics::CAPTION_FONT_SIZE))
                    .padding([3, 10])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::CloseCompare),
            ]
            .spacing(14)
            .padding([6, 12])
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let mut rows_col = column![].spacing(0);
        for r in cmp.report.rows.iter().take(2_500) {
            let (left_bg, right_bg) = match r.tag {
                DiffTag::Equal => (p.bg_canvas, p.bg_canvas),
                DiffTag::Delete => (p.diff_removed_bg, p.bg_canvas),
                DiffTag::Insert => (p.bg_canvas, p.diff_added_bg),
                DiffTag::Replace => (p.diff_removed_bg, p.diff_added_bg),
            };
            let ln_l = r
                .left_line
                .map_or_else(|| "    ".to_owned(), |n| format!("{n:>4}"));
            let ln_r = r
                .right_line
                .map_or_else(|| "    ".to_owned(), |n| format!("{n:>4}"));

            let left_cell = container(
                row![
                    text(ln_l)
                        .font(Font::MONOSPACE)
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                    text(r.left_text.as_str())
                        .font(Font::MONOSPACE)
                        .size(metrics::DEFAULT_EDITOR_FONT_SIZE - 1.0)
                        .color(p.text_primary),
                ]
                .spacing(10),
            )
            .padding([2, 8])
            .width(Length::FillPortion(1))
            .style(diff_row_style(left_bg));

            let right_cell = container(
                row![
                    text(ln_r)
                        .font(Font::MONOSPACE)
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                    text(r.right_text.as_str())
                        .font(Font::MONOSPACE)
                        .size(metrics::DEFAULT_EDITOR_FONT_SIZE - 1.0)
                        .color(p.text_primary),
                ]
                .spacing(10),
            )
            .padding([2, 8])
            .width(Length::FillPortion(1))
            .style(diff_row_style(right_bg));

            rows_col = rows_col.push(row![
                left_cell,
                container(space().width(1.0).height(20.0)).style(divider_style(p)),
                right_cell,
            ]);
        }

        container(column![
            header,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(rows_col).height(Length::Fill),
        ])
        .height(Length::Fill)
        .width(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_command_palette(&self, p: ZpadPalette) -> Element<'_, Message> {
        let cmds = self.filtered_palette_commands();
        let mut list = column![].spacing(2);
        for (idx, cmd) in cmds.iter().take(12).enumerate() {
            let selected = idx == self.palette_idx;
            list = list.push(
                button(
                    row![
                        text(cmd.label.clone()).size(metrics::UI_FONT_SIZE),
                        space().width(Length::Fill),
                        text(cmd.shortcut.clone())
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_muted),
                    ]
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .style(palette_row_style(p, selected))
                .on_press(Message::RunPaletteAction(cmd.action.clone())),
            );
        }

        container(
            column![
                text_input(
                    "Type a command, transform, syntax, or tab...",
                    &self.palette_query
                )
                .id(self.palette_input_id.clone())
                .on_input(Message::PaletteQueryChanged)
                .on_submit(Message::RunPaletteSelected)
                .size(metrics::UI_FONT_SIZE)
                .padding([7, 10])
                .width(Length::Fill)
                .style(input_style(p)),
                scrollable(list).height(Length::Shrink),
            ]
            .spacing(6),
        )
        .padding(8)
        .width(Length::Fixed(500.0))
        .max_height(380.0)
        .style(menu_popup_style(p))
        .into()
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
            MenuKind::Edit => column![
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
            .spacing(2)
            .into(),
            MenuKind::Search => column![
                menu_item("Find...", "Ctrl+F", Message::OpenFindBar(false), p),
                menu_item("Replace...", "Ctrl+H", Message::OpenFindBar(true), p),
                menu_item(
                    "Find All in Open Tabs",
                    "Ctrl+Shift+F",
                    Message::FindAllInOpenTabs,
                    p,
                ),
                menu_item("Find Next", "F3", Message::FindNext, p),
                menu_item("Find Previous", "Shift+F3", Message::FindPrev, p),
                menu_sep(p),
                menu_item("Go to Line...", "Ctrl+G", Message::OpenGoToLine, p),
                menu_sep(p),
                menu_item("Toggle Bookmark", "Ctrl+F2", Message::ToggleBookmark, p),
                menu_item("Next Bookmark", "F2", Message::JumpBookmark(true), p),
                menu_item(
                    "Previous Bookmark",
                    "Shift+F2",
                    Message::JumpBookmark(false),
                    p,
                ),
                menu_item("Copy Bookmarked Lines", "", Message::CopyBookmarkedLines, p,),
                menu_item(
                    "Delete Bookmarked Lines",
                    "",
                    Message::DeleteBookmarkedLines,
                    p,
                ),
                menu_item(
                    "Keep Only Bookmarked Lines",
                    "",
                    Message::KeepOnlyBookmarkedLines,
                    p,
                ),
                menu_item("Clear All Bookmarks", "", Message::ClearBookmarks, p),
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
                menu_item(
                    if self.show_whitespace {
                        "✓ Show Whitespace"
                    } else {
                        "Show Whitespace"
                    },
                    "Alt+Z",
                    Message::ToggleWhitespace,
                    p,
                ),
                menu_item("Cycle Syntax Language", "", Message::CycleLanguage, p),
                menu_item(
                    "Command Palette...",
                    "Ctrl+Shift+P",
                    Message::OpenCommandPalette,
                    p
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
            MenuKind::Compare => {
                let mut col = column![].spacing(2);
                if self.tabs.len() < 2 {
                    col = col.push(
                        container(
                            text("Open at least 2 tabs to compare")
                                .size(metrics::CAPTION_FONT_SIZE)
                                .color(p.text_muted),
                        )
                        .padding([6, 10]),
                    );
                } else {
                    for (idx, doc) in self.tabs.iter().enumerate() {
                        if idx != self.active_tab {
                            col = col.push(menu_item(
                                format!("Compare with {}", doc.title()),
                                "",
                                Message::StartCompareWith(idx),
                                p,
                            ));
                        }
                    }
                    if self.compare_view.is_some() {
                        col = col.push(menu_sep(p)).push(menu_item(
                            "Close Compare View",
                            "",
                            Message::CloseCompare,
                            p,
                        ));
                    }
                }
                col.into()
            }
        };

        container(content)
            .padding(6)
            .width(Length::Fixed(265.0))
            .style(menu_popup_style(p))
            .into()
    }

    fn create_new_tab(&mut self) {
        let id = fresh_tab_id(self.next_untitled_num);
        let title = format!("Untitled {}", self.next_untitled_num);
        self.next_untitled_num += 1;
        self.tabs.push(Document::new_untitled(id, title));
        self.tab_languages.push(SyntaxLanguage::Auto);
        self.active_tab = self.tabs.len() - 1;
        self.editor_focused = true;
        self.persist_session();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        self.tab_languages.remove(idx);
        if self.tabs.is_empty() {
            let id = fresh_tab_id(self.next_untitled_num);
            let title = format!("Untitled {}", self.next_untitled_num);
            self.next_untitled_num += 1;
            self.tabs.push(Document::new_untitled(id, title));
            self.tab_languages.push(SyntaxLanguage::Auto);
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
                    self.tab_languages[0] = SyntaxLanguage::Auto;
                    self.active_tab = 0;
                } else {
                    self.tabs.push(doc);
                    self.tab_languages.push(SyntaxLanguage::Auto);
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

    fn run_find_in_all_tabs(&mut self) {
        if self.find_query.is_empty() {
            self.status_notice = Some(("Enter a search query first".to_owned(), true));
            return;
        }
        let mut all_hits = Vec::new();
        for (tab_idx, doc) in self.tabs.iter().enumerate() {
            match doc.find_all(&self.find_query, &self.search_opts) {
                Ok(hits) => {
                    for m in hits {
                        let line_idx = doc.line_of_byte(m.start);
                        let preview = doc
                            .line_text(line_idx)
                            .unwrap_or_default()
                            .trim()
                            .chars()
                            .take(120)
                            .collect();
                        all_hits.push(TabSearchHit {
                            tab_idx,
                            tab_title: doc.title().to_owned(),
                            line_1based: line_idx + 1,
                            start_byte: m.start,
                            end_byte: m.end,
                            preview,
                        });
                    }
                }
                Err(err) => {
                    self.status_notice = Some((err.to_string(), true));
                    return;
                }
            }
        }
        self.search_results = all_hits;
        self.show_results_panel = true;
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
        .padding([4, 8])
        .style(menu_trigger_style(p, open_menu == Some(kind)))
        .on_press(Message::ToggleMenu(kind))
        .into()
}

fn menu_item<'a>(
    label: impl Into<String>,
    shortcut: &'a str,
    msg: Message,
    p: ZpadPalette,
) -> Element<'a, Message> {
    button(
        row![
            text(label.into()).size(metrics::UI_FONT_SIZE),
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
