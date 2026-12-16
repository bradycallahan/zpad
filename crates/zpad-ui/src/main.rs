//! Zpad — Fast, zero-bloat native Rust text editor & scratchpad.

mod theme;

use iced::keyboard::{self, Key, key};
use iced::widget::{
    button, column, container, row, scrollable, space, text, text_editor, text_input,
};
use iced::{Alignment, Element, Font, Length, Padding, Size, Subscription, Task, Theme};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use theme::{
    ZpadPalette, accent_rule_style, chrome_bar_style, divider_style, editor_style,
    ghost_button_style, input_style, metrics, subtle_button_style, tab_button_style,
};
use zpad_core::encoding::normalize_to_lf;
use zpad_core::search::{SearchOptions, find_next, find_prev};
use zpad_core::transforms::{
    SortMode, base64_decode, base64_encode, deduplicate_lines, json_minify, json_pretty,
    remove_empty_lines, sort_lines, trim_lines, url_decode, url_encode,
};
use zpad_core::{Document, LineEnding, SearchMatch, TextEncoding};
use zpad_session::{SessionStore, ThemeMode};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/zpad-64.png");
const LARGE_WIDGET_PREVIEW_LIMIT: usize = 2 * 1024 * 1024; // 2 MB cap for Phase 1 stock widget responsiveness

fn main() -> iced::Result {
    let icon = iced::window::icon::from_file_data(APP_ICON_PNG, None).ok();

    iced::application(ZpadApp::boot, ZpadApp::update, ZpadApp::view)
        .title(ZpadApp::title)
        .theme(ZpadApp::theme)
        .subscription(ZpadApp::subscription)
        .window(iced::window::Settings {
            icon,
            size: Size::new(1120.0, 740.0),
            min_size: Some(Size::new(560.0, 380.0)),
            ..Default::default()
        })
        .run()
}

struct TabState {
    doc: Document,
    content: text_editor::Content,
    read_only_truncated: bool,
}

impl TabState {
    fn from_doc(doc: Document) -> Self {
        let raw_len = doc.byte_len();
        let (display_text, truncated) = if raw_len > LARGE_WIDGET_PREVIEW_LIMIT {
            let preview: String = doc
                .viewport_lines(0, 20_000, 4_096)
                .into_iter()
                .map(|(_, line, _)| line)
                .collect::<Vec<_>>()
                .join("\n");
            (preview, true)
        } else {
            (doc.text(), false)
        };
        let mut content = text_editor::Content::with_text(&display_text);
        let target = byte_offset_to_editor_position(&display_text, doc.cursor_byte());
        content.move_to(text_editor::Cursor {
            position: target,
            selection: None,
        });
        Self {
            doc,
            content,
            read_only_truncated: truncated,
        }
    }

    fn sync_from_editor(&mut self) {
        if self.read_only_truncated {
            return;
        }
        let editor_text = self.content.text();
        let normalized = normalize_to_lf(&editor_text);
        if normalized.as_ref() != self.doc.text() {
            self.doc.replace_all_text(normalized.as_ref());
        }
        let cursor = self.content.cursor();
        let byte_off = editor_position_to_byte_offset(normalized.as_ref(), cursor.position);
        self.doc.set_cursor_byte(byte_off, false);
    }

    fn apply_new_text(&mut self, new_text_lf: &str) {
        self.doc.replace_all_text(new_text_lf);
        self.content = text_editor::Content::with_text(new_text_lf);
        self.read_only_truncated = false;
    }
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
    EditorAction(text_editor::Action),
    SelectTab(usize),
    NewTab,
    CloseTab(usize),
    OpenFileDialog,
    SaveActiveTab,
    SaveActiveTabAs,
    ToggleTheme,
    ToggleFindBar(bool),
    ToggleToolsBar,
    FindQueryChanged(String),
    ReplaceQueryChanged(String),
    ToggleCaseSensitive,
    ToggleRegex,
    ToggleWholeWord,
    FindNext,
    FindPrev,
    ReplaceAll,
    CycleLineEnding,
    CycleEncoding,
    ApplyTransform(TransformKind),
    DismissNotice,
    KeyboardEvent(keyboard::Event),
}

struct ZpadApp {
    tabs: Vec<TabState>,
    active_tab: usize,
    next_untitled_num: usize,
    theme_mode: ThemeMode,
    session: Option<SessionStore>,
    show_find: bool,
    show_replace: bool,
    show_tools: bool,
    find_query: String,
    replace_query: String,
    search_opts: SearchOptions,
    matches: Vec<SearchMatch>,
    active_match_idx: Option<usize>,
    status_notice: Option<(String, bool)>,
    modifiers: keyboard::Modifiers,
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
            for doc in restored_docs {
                tabs.push(TabState::from_doc(doc));
            }
        }

        // Open any file paths passed via CLI arguments
        for arg in std::env::args_os().skip(1) {
            let path = PathBuf::from(&arg);
            if path.as_os_str().to_string_lossy().starts_with('-') {
                continue;
            }
            if let Some(existing_idx) = tabs
                .iter()
                .position(|t| t.doc.path().is_some_and(|p| p == path))
            {
                active_tab = existing_idx;
            } else {
                let id = fresh_tab_id(tabs.len() + 1);
                match Document::load_from_path(&id, &path) {
                    Ok(doc) => {
                        tabs.push(TabState::from_doc(doc));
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
            tabs.push(TabState::from_doc(Document::new_untitled(id, title)));
            active_tab = 0;
        } else {
            active_tab = active_tab.min(tabs.len() - 1);
        }

        let app = Self {
            tabs,
            active_tab,
            next_untitled_num,
            theme_mode,
            session,
            show_find: false,
            show_replace: false,
            show_tools: false,
            find_query: String::new(),
            replace_query: String::new(),
            search_opts: SearchOptions::default(),
            matches: Vec::new(),
            active_match_idx: None,
            status_notice: notice,
            modifiers: keyboard::Modifiers::empty(),
        };
        app.persist_session();
        (app, Task::none())
    }

    fn title(&self) -> String {
        let doc = &self.tabs[self.active_tab].doc;
        let dirty = if doc.is_dirty() { " •" } else { "" };
        format!("{}{} — Zpad", doc.title(), dirty)
    }

    fn theme(&self) -> Theme {
        ZpadPalette::for_mode(self.theme_mode).iced_theme(self.theme_mode)
    }

    fn subscription(&self) -> Subscription<Message> {
        keyboard::listen().map(Message::KeyboardEvent)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::EditorAction(action) => {
                let is_edit = action.is_edit();
                let tab = &mut self.tabs[self.active_tab];
                if tab.read_only_truncated && is_edit {
                    self.status_notice = Some((
                        "Large file (>2 MB) opened in read-only preview for Phase 1".to_owned(),
                        true,
                    ));
                    return Task::none();
                }
                tab.content.perform(action);
                if is_edit {
                    tab.sync_from_editor();
                    self.persist_session();
                    if self.show_find && !self.find_query.is_empty() {
                        self.refresh_matches();
                    }
                }
            }
            Message::SelectTab(idx) => {
                if idx < self.tabs.len() {
                    self.active_tab = idx;
                    self.persist_session();
                    if self.show_find && !self.find_query.is_empty() {
                        self.refresh_matches();
                    }
                }
            }
            Message::NewTab => {
                self.create_new_tab();
            }
            Message::CloseTab(idx) => {
                self.close_tab(idx);
            }
            Message::OpenFileDialog => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.open_path(path);
                }
            }
            Message::SaveActiveTab => {
                self.save_active(false);
            }
            Message::SaveActiveTabAs => {
                self.save_active(true);
            }
            Message::ToggleTheme => {
                self.theme_mode = match self.theme_mode {
                    ThemeMode::SlateDark => ThemeMode::PaperLight,
                    ThemeMode::PaperLight => ThemeMode::SlateDark,
                };
                self.persist_session();
            }
            Message::ToggleFindBar(with_replace) => {
                if self.show_find && self.show_replace == with_replace {
                    self.show_find = false;
                    self.show_replace = false;
                } else {
                    self.show_find = true;
                    self.show_replace = with_replace;
                    if let Some(sel) = self.tabs[self.active_tab].content.selection()
                        && !sel.contains('\n')
                        && !sel.is_empty()
                    {
                        self.find_query = sel;
                    }
                    self.refresh_matches();
                }
            }
            Message::ToggleToolsBar => {
                self.show_tools = !self.show_tools;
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
            Message::ReplaceAll => {
                self.replace_all_matches();
            }
            Message::CycleLineEnding => {
                let doc = &mut self.tabs[self.active_tab].doc;
                let next = match doc.line_ending() {
                    LineEnding::Crlf => LineEnding::Lf,
                    LineEnding::Lf => LineEnding::Cr,
                    LineEnding::Cr | LineEnding::Mixed => LineEnding::Crlf,
                };
                doc.set_line_ending(next);
                self.persist_session();
                self.status_notice = Some((format!("Line endings set to {}", next.label()), false));
            }
            Message::CycleEncoding => {
                let doc = &mut self.tabs[self.active_tab].doc;
                let all = TextEncoding::all();
                let pos = all.iter().position(|e| *e == doc.encoding()).unwrap_or(0);
                let next = all[(pos + 1) % all.len()];
                doc.set_encoding(next);
                self.persist_session();
                self.status_notice = Some((format!("Encoding set to {}", next.label()), false));
            }
            Message::ApplyTransform(kind) => {
                self.apply_transform(kind);
            }
            Message::DismissNotice => {
                self.status_notice = None;
            }
            Message::KeyboardEvent(event) => match event {
                keyboard::Event::ModifiersChanged(mods) => {
                    self.modifiers = mods;
                }
                keyboard::Event::KeyPressed { key, modifiers, .. } => {
                    let ctrl = modifiers.command() || self.modifiers.command();
                    let shift = modifiers.shift() || self.modifiers.shift();
                    if ctrl {
                        match key.as_ref() {
                            Key::Character("n") => self.create_new_tab(),
                            Key::Character("o") => {
                                if let Some(path) = rfd::FileDialog::new().pick_file() {
                                    self.open_path(path);
                                }
                            }
                            Key::Character("s") => self.save_active(shift),
                            Key::Character("w") => self.close_tab(self.active_tab),
                            Key::Character("f") => {
                                self.show_find = true;
                                self.show_replace = false;
                                self.refresh_matches();
                            }
                            Key::Character("h") => {
                                self.show_find = true;
                                self.show_replace = true;
                                self.refresh_matches();
                            }
                            _ => {}
                        }
                    } else if matches!(key.as_ref(), Key::Named(key::Named::Escape)) {
                        self.show_find = false;
                        self.show_replace = false;
                        self.show_tools = false;
                        self.status_notice = None;
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F3)) {
                        self.jump_match(!shift);
                    }
                }
                _ => {}
            },
        }
        Task::none()
    }

    fn view(&self) -> Element<'_, Message> {
        let p = ZpadPalette::for_mode(self.theme_mode);
        let active = &self.tabs[self.active_tab];

        // 1. Tab Bar + Compact Action Strip (36 px)
        let mut tab_strip = row![].spacing(4).align_y(Alignment::Center);
        for (idx, tab) in self.tabs.iter().enumerate() {
            let is_active = idx == self.active_tab;

            let mut tab_label_row = row![text(tab.doc.title()).size(metrics::UI_FONT_SIZE)]
                .spacing(5)
                .align_y(Alignment::Center);
            if tab.doc.is_dirty() {
                tab_label_row =
                    tab_label_row.push(text("•").size(metrics::UI_FONT_SIZE).color(p.status_dirty));
            }
            tab_label_row = tab_label_row.push(
                button(text("×").size(metrics::CAPTION_FONT_SIZE))
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseTab(idx)),
            );

            let tab_btn = button(tab_label_row)
                .padding([5, 10])
                .style(tab_button_style(p, is_active))
                .on_press(Message::SelectTab(idx));

            let tab_cell: Element<'_, Message> = if is_active {
                column![
                    container(space().width(Length::Fill).height(2.0)).style(accent_rule_style(p)),
                    tab_btn,
                ]
                .into()
            } else {
                column![space().height(2.0), tab_btn].into()
            };
            tab_strip = tab_strip.push(tab_cell);
        }

        let new_btn = button(text("+").size(15))
            .padding([4, 9])
            .style(ghost_button_style(p))
            .on_press(Message::NewTab);

        let right_actions = row![
            button(text("Open").size(metrics::CAPTION_FONT_SIZE))
                .padding([4, 9])
                .style(subtle_button_style(p, false))
                .on_press(Message::OpenFileDialog),
            button(text("Save").size(metrics::CAPTION_FONT_SIZE))
                .padding([4, 9])
                .style(subtle_button_style(p, false))
                .on_press(Message::SaveActiveTab),
            button(text("Save As").size(metrics::CAPTION_FONT_SIZE))
                .padding([4, 9])
                .style(subtle_button_style(p, false))
                .on_press(Message::SaveActiveTabAs),
            button(text("Find").size(metrics::CAPTION_FONT_SIZE))
                .padding([4, 9])
                .style(subtle_button_style(p, self.show_find))
                .on_press(Message::ToggleFindBar(false)),
            button(text("Tools").size(metrics::CAPTION_FONT_SIZE))
                .padding([4, 9])
                .style(subtle_button_style(p, self.show_tools))
                .on_press(Message::ToggleToolsBar),
            button(
                text(match self.theme_mode {
                    ThemeMode::SlateDark => "Paper",
                    ThemeMode::PaperLight => "Slate",
                })
                .size(metrics::CAPTION_FONT_SIZE),
            )
            .padding([4, 9])
            .style(subtle_button_style(p, false))
            .on_press(Message::ToggleTheme),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let tab_bar = container(
            row![
                scrollable(
                    row![tab_strip, new_btn]
                        .spacing(4)
                        .align_y(Alignment::Center)
                )
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden()
                ))
                .width(Length::Fill),
                right_actions,
            ]
            .spacing(8)
            .padding(Padding::from([0, 8]))
            .align_y(Alignment::Center),
        )
        .height(metrics::TAB_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let mut layout_col = column![
            tab_bar,
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
        ];

        // 2. Optional Find / Replace Strip
        if self.show_find {
            let match_badge = if self.find_query.is_empty() {
                "0 matches".to_owned()
            } else if let Some(idx) = self.active_match_idx {
                format!("{} / {}", idx + 1, self.matches.len())
            } else {
                format!("{} matches", self.matches.len())
            };

            let find_row = row![
                text_input("Find text or regex...", &self.find_query)
                    .on_input(Message::FindQueryChanged)
                    .on_submit(Message::FindNext)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([5, 8])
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
                button(text("×").size(metrics::UI_FONT_SIZE))
                    .padding([2, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleFindBar(self.show_replace)),
            ]
            .spacing(6)
            .align_y(Alignment::Center);

            let mut strip_col = column![find_row].spacing(6);
            if self.show_replace {
                let replace_row = row![
                    text_input("Replace with...", &self.replace_query)
                        .on_input(Message::ReplaceQueryChanged)
                        .on_submit(Message::ReplaceAll)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([5, 8])
                        .width(Length::Fixed(240.0))
                        .style(input_style(p)),
                    button(text("Replace All").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ReplaceAll),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                strip_col = strip_col.push(replace_row);
            }

            layout_col = layout_col
                .push(
                    container(strip_col)
                        .padding([6, 10])
                        .width(Length::Fill)
                        .style(chrome_bar_style(p)),
                )
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        }

        // 3. Optional Built-In Text Tools Bar
        if self.show_tools {
            let tools_row = row![
                tool_btn("Sort A-Z", TransformKind::SortLexAsc, p),
                tool_btn("Sort 1-9", TransformKind::SortNumericAsc, p),
                tool_btn("Dedup", TransformKind::DedupLines, p),
                tool_btn("Trim", TransformKind::TrimLines, p),
                tool_btn("Rm Empty", TransformKind::RemoveEmptyLines, p),
                tool_btn("B64 Enc", TransformKind::Base64Encode, p),
                tool_btn("B64 Dec", TransformKind::Base64Decode, p),
                tool_btn("URL Enc", TransformKind::UrlEncode, p),
                tool_btn("URL Dec", TransformKind::UrlDecode, p),
                tool_btn("JSON Pretty", TransformKind::JsonPretty, p),
                tool_btn("JSON Min", TransformKind::JsonMinify, p),
            ]
            .spacing(5)
            .align_y(Alignment::Center);

            layout_col = layout_col
                .push(
                    container(
                        scrollable(tools_row).direction(scrollable::Direction::Horizontal(
                            scrollable::Scrollbar::hidden(),
                        )),
                    )
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(chrome_bar_style(p)),
                )
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        }

        // 4. Primary Monospace Editor Canvas
        let editor = text_editor(&active.content)
            .placeholder("Start typing or drop notes here — scratchpads persist automatically.")
            .font(Font::MONOSPACE)
            .size(metrics::EDITOR_FONT_SIZE)
            .line_height(1.45)
            .padding(Padding::from([10, 14]))
            .height(Length::Fill)
            .on_action(Message::EditorAction)
            .style(editor_style(p));

        layout_col = layout_col.push(editor);

        // 5. Status Bar (24 px)
        let cursor = active.content.cursor();
        let line_1 = cursor.position.line + 1;
        let col_1 = cursor.position.column + 1;
        let total_lines = active.doc.line_count();
        let byte_label = format_bytes(active.doc.byte_len());

        let mut left_status = row![
            text(format!("Ln {line_1}, Col {col_1}"))
                .font(Font::MONOSPACE)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_secondary),
            text(format!("{total_lines} lines · {byte_label}"))
                .font(Font::MONOSPACE)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_muted),
        ]
        .spacing(14)
        .align_y(Alignment::Center);

        if active.doc.had_lossy_bytes() {
            left_status = left_status.push(
                text("Lossy decode detected")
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
                text(active.doc.line_ending().label())
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE),
            )
            .padding([1, 6])
            .style(ghost_button_style(p))
            .on_press(Message::CycleLineEnding),
            button(
                text(active.doc.encoding().label())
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
                .padding(Padding::from([0, 10]))
                .align_y(Alignment::Center),
        )
        .height(metrics::STATUS_BAR_HEIGHT)
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        layout_col
            .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
            .push(status_bar)
            .into()
    }

    fn create_new_tab(&mut self) {
        let id = fresh_tab_id(self.next_untitled_num);
        let title = format!("Untitled {}", self.next_untitled_num);
        self.next_untitled_num += 1;
        self.tabs
            .push(TabState::from_doc(Document::new_untitled(id, title)));
        self.active_tab = self.tabs.len() - 1;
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
            self.tabs
                .push(TabState::from_doc(Document::new_untitled(id, title)));
            self.active_tab = 0;
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if self.active_tab > idx {
            self.active_tab -= 1;
        }
        self.persist_session();
    }

    fn open_path(&mut self, path: PathBuf) {
        if let Some(existing) = self
            .tabs
            .iter()
            .position(|t| t.doc.path().is_some_and(|p| p == path))
        {
            self.active_tab = existing;
            self.persist_session();
            return;
        }
        let id = fresh_tab_id(self.tabs.len() + 1);
        match Document::load_from_path(id, &path) {
            Ok(doc) => {
                // Replace a single pristine empty Untitled tab cleanly on open
                if self.tabs.len() == 1
                    && self.tabs[0].doc.path().is_none()
                    && !self.tabs[0].doc.is_dirty()
                    && self.tabs[0].doc.byte_len() == 0
                {
                    self.tabs[0] = TabState::from_doc(doc);
                    self.active_tab = 0;
                } else {
                    self.tabs.push(TabState::from_doc(doc));
                    self.active_tab = self.tabs.len() - 1;
                }
                self.status_notice = Some((format!("Opened {}", path.display()), false));
                self.persist_session();
            }
            Err(err) => {
                self.status_notice = Some((format!("Open failed: {err}"), true));
            }
        }
    }

    fn save_active(&mut self, force_save_as: bool) {
        let tab = &mut self.tabs[self.active_tab];
        if tab.read_only_truncated {
            self.status_notice = Some((
                "Cannot save a truncated >2 MB preview buffer".to_owned(),
                true,
            ));
            return;
        }
        tab.sync_from_editor();

        let target = if force_save_as || tab.doc.path().is_none() {
            rfd::FileDialog::new()
                .set_file_name(tab.doc.title())
                .save_file()
        } else {
            tab.doc.path().map(PathBuf::from)
        };

        let Some(path) = target else {
            return;
        };

        match tab.doc.save_to_path(&path) {
            Ok(()) => {
                self.status_notice = Some((format!("Saved {}", tab.doc.title()), false));
                self.persist_session();
            }
            Err(err) => {
                self.status_notice = Some((format!("Save failed: {err}"), true));
            }
        }
    }

    fn refresh_matches(&mut self) {
        let tab = &mut self.tabs[self.active_tab];
        tab.sync_from_editor();
        if self.find_query.is_empty() {
            self.matches.clear();
            self.active_match_idx = None;
            return;
        }
        match tab.doc.find_all(&self.find_query, &self.search_opts) {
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
        let tab = &mut self.tabs[self.active_tab];
        let text = tab.doc.text();
        let cur_byte = editor_position_to_byte_offset(&text, tab.content.cursor().position);

        let chosen = if forward {
            find_next(&self.matches, cur_byte + 1)
        } else {
            find_prev(&self.matches, cur_byte)
        };

        if let Some((idx, m)) = chosen {
            self.active_match_idx = Some(idx);
            let start_pos = byte_offset_to_editor_position(&text, m.start);
            let end_pos = byte_offset_to_editor_position(&text, m.end);
            tab.content.move_to(text_editor::Cursor {
                position: end_pos,
                selection: Some(start_pos),
            });
            tab.doc.set_cursor_byte(m.end, false);
        }
    }

    fn replace_all_matches(&mut self) {
        let tab = &mut self.tabs[self.active_tab];
        if tab.read_only_truncated || self.find_query.is_empty() {
            return;
        }
        tab.sync_from_editor();
        match tab
            .doc
            .replace_all(&self.find_query, &self.replace_query, &self.search_opts)
        {
            Ok(count) => {
                let updated = tab.doc.text();
                tab.content = text_editor::Content::with_text(&updated);
                self.persist_session();
                self.refresh_matches();
                self.status_notice = Some((format!("Replaced {count} occurrence(s)"), false));
            }
            Err(err) => {
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn apply_transform(&mut self, kind: TransformKind) {
        let tab = &mut self.tabs[self.active_tab];
        if tab.read_only_truncated {
            return;
        }
        tab.sync_from_editor();
        let src = tab.doc.text();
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
                tab.apply_new_text(&out);
                self.persist_session();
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
        let docs: Vec<Document> = self
            .tabs
            .iter()
            .map(|t| {
                let mut d = Document::from_text(
                    t.doc.id(),
                    t.doc.title(),
                    t.doc.path().map(PathBuf::from),
                    &t.doc.text(),
                    t.doc.encoding(),
                    t.doc.line_ending(),
                );
                if t.doc.is_dirty() {
                    let s = d.text();
                    d.replace_all_text("");
                    d.replace_all_text(&s);
                }
                d.set_cursor_byte(t.doc.cursor_byte(), false);
                d
            })
            .collect();
        let _ = store.save_workspace(
            &docs,
            self.active_tab,
            self.next_untitled_num,
            self.theme_mode,
        );
    }
}

fn tool_btn<'a>(label: &'a str, kind: TransformKind, p: ZpadPalette) -> Element<'a, Message> {
    button(text(label).size(metrics::CAPTION_FONT_SIZE))
        .padding([4, 8])
        .style(subtle_button_style(p, false))
        .on_press(Message::ApplyTransform(kind))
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

fn byte_offset_to_editor_position(text: &str, byte_offset: usize) -> text_editor::Position {
    let clamped = byte_offset.min(text.len());
    let mut line = 0usize;
    let mut col = 0usize;
    for (idx, ch) in text.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += ch.len_utf8();
        }
    }
    text_editor::Position { line, column: col }
}

fn editor_position_to_byte_offset(text: &str, pos: text_editor::Position) -> usize {
    let mut cur_line = 0usize;
    let mut line_start = 0usize;
    for (idx, ch) in text.char_indices() {
        if cur_line == pos.line {
            break;
        }
        if ch == '\n' {
            cur_line += 1;
            line_start = idx + 1;
        }
    }
    if cur_line < pos.line {
        return text.len();
    }
    let rest = &text[line_start..];
    let line_end = rest.find('\n').unwrap_or(rest.len());
    line_start + pos.column.min(line_end)
}
