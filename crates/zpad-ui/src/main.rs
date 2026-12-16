//! Zpad — Fast, zero-bloat native Rust text editor & scratchpad.

mod editor_widget;
mod hex_view;
mod icons;
mod platform;
mod theme;

use editor_widget::{EDITOR_FONT_FAMILIES, EditorEvent, EditorView, MoveKind, resolve_editor_font};
use hex_view::HexView;
use iced::keyboard::{self, Key, key};
use iced::widget::{
    button, column, container, image, mouse_area, operation, row, scrollable, space, stack, text,
    text_input,
};
use iced::window::{self, Direction, Level, Mode};
use iced::{
    Alignment, Element, Font, Length, Padding, Point, Size, Subscription, Task, Theme, clipboard,
};
use icons::{ChromeIconKind, chrome_icon};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use theme::{
    ThemeRegistry, ZpadPalette, ZpadTheme, accent_rule_style, canvas_surface_style,
    chrome_bar_style, diff_row_style, divider_style, ghost_button_style, input_style,
    menu_item_style, menu_popup_style, menu_trigger_style, metrics, muted_rule_style,
    palette_row_style, subtle_button_style, swatch_style, tab_button_style, window_control_style,
    window_frame_style,
};
use zpad_core::search::{
    ReplaceInFilesReport, SearchOptions, decode_extended_escapes, find_in_files, find_next,
    find_prev, replace_in_files, word_at_byte,
};
use zpad_core::transforms::{
    CaseMode, HashAlgorithm, SortMode, ascii_to_hex, base64_decode, base64_encode, compute_hash,
    convert_case, current_datetime_string, deduplicate_consecutive_lines, deduplicate_lines,
    eol_to_space, hex_to_ascii, join_lines, json_minify, json_pretty, leading_spaces_to_tabs,
    remove_empty_lines, reverse_lines, shuffle_lines, sort_lines, split_lines, summarize_text,
    tabs_to_spaces, trim_lines, url_decode, url_encode, xml_minify, xml_pretty,
};
use zpad_core::{
    ColumnEditorMode, ColumnNumberFormat, DiffReport, DiffTag, Document, LineEnding, SearchMatch,
    TextEncoding, diff_texts,
};
use zpad_highlight::{HighlightCache, SyntaxLanguage, available_languages};
use zpad_session::{AppConfig, SessionStore};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/zpad-64.png");
const TITLE_EMBLEM_PNG: &[u8] = include_bytes!("../../../assets/icons/zpad-32.png");

fn main() -> iced::Result {
    let new_window = std::env::args_os().skip(1).any(|a| a == "--new-window");
    if !new_window {
        let cli_paths: Vec<PathBuf> = std::env::args_os()
            .skip(1)
            .filter_map(|a| {
                if a.to_string_lossy().starts_with('-') {
                    None
                } else {
                    Some(PathBuf::from(a))
                }
            })
            .collect();
        if zpad_session::ipc::try_forward_to_running(&cli_paths) {
            return Ok(());
        }
    }

    let icon = iced::window::icon::from_file_data(APP_ICON_PNG, None).ok();
    let initial_cfg = SessionStore::new(SessionStore::default_root())
        .ok()
        .map(|s| s.load_config())
        .unwrap_or_default();
    let init_w = initial_cfg.window_width.clamp(660.0, 3840.0);
    let init_h = initial_cfg.window_height.clamp(420.0, 2160.0);

    iced::application(ZpadApp::boot, ZpadApp::update, ZpadApp::view)
        .title(ZpadApp::title)
        .theme(ZpadApp::theme)
        .subscription(ZpadApp::subscription)
        .window(window::Settings {
            icon,
            decorations: false,
            size: Size::new(init_w, init_h),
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
    Theme,
    Language,
    TabContext,
    EditorContext,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubmenuKind {
    RecentFiles,
    ConvertCase,
    CopyPath,
    Bookmarks,
    ColorTheme,
    SyntaxLanguage,
    SortLines,
    LineCleanup,
    EncodeDecode,
    Format,
    Hashes,
    Compare,
    Macro,
    Folding,
}

#[derive(Debug, Clone)]
enum MacroAction {
    Editor(EditorEvent),
    Transform(TransformKind),
    InsertDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TransformKind {
    CaseUpper,
    CaseLower,
    CaseTitle,
    CaseSentence,
    CaseInvert,
    SortLexAsc,
    SortLexDesc,
    SortCaseInsensitive,
    SortNumericAsc,
    SortNumericDesc,
    SortLengthAsc,
    SortNaturalAsc,
    ShuffleLines,
    ReverseLines,
    DedupLines,
    DedupConsecutive,
    TrimLines,
    RemoveEmptyLines,
    EolToSpace,
    JoinLines,
    SplitLines,
    TabsToSpaces,
    SpacesToTabs,
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
    AsciiToHex,
    HexToAscii,
    JsonPretty,
    JsonMinify,
    XmlPretty,
    XmlMinify,
    HashMd5,
    HashSha1,
    HashSha256,
    HashSha512,
}

#[derive(Debug, Clone)]
struct SearchResultHit {
    tab_idx: Option<usize>,
    path: Option<PathBuf>,
    label: String,
    line_1based: usize,
    start_byte: usize,
    end_byte: usize,
    preview: String,
}

#[derive(Debug, Clone)]
struct ClosedTabSnapshot {
    title: String,
    path: Option<PathBuf>,
    text_lf: String,
    encoding: TextEncoding,
    line_ending: LineEnding,
    cursor_byte: usize,
    language: SyntaxLanguage,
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
    HoverMenu(MenuKind),
    OpenSubmenu(Option<SubmenuKind>),
    CloseMenu,
    WindowFocused,
    WindowResized(Size),
    FileDropped(PathBuf),
    IgnoreExternalChange,
    Editor(EditorEvent),
    SplitPaneEditor(bool, EditorEvent),
    InsertDateTime,
    OpenColumnEditor,
    ToggleHexView,
    ToggleSplitView,
    FocusSplitPane(bool),
    IpcOpenPaths(Vec<PathBuf>),
    TriggerMenuPaste,
    PasteClipboard(Option<String>),
    SelectTab(usize),
    NewTab,
    RequestCloseTab(usize),
    ConfirmCloseSave(usize),
    ConfirmCloseDiscard(usize),
    CancelCloseTab,
    OpenTabMenu(usize),
    CloseTabsToRight(usize),
    CloseTabsToLeft(usize),
    MoveTabToSplit(usize),
    TabDragStart(usize),
    TabDragOver(usize),
    TabDragEnd,
    TogglePinTab(usize),
    EmptyTabBarClick,
    CloseOtherTabs,
    CloseAllTabs,
    ReopenClosedTab,
    NextTab,
    PrevTab,
    OpenFileDialog,
    OpenRecentPath(PathBuf),
    ClearRecentFiles,
    ReloadActiveTab,
    SaveActiveTab,
    SaveActiveTabAs,
    SaveCopyAs,
    SaveAllTabs,
    PrintActiveDoc,
    ExportHtmlDoc,
    OpenRenameFile,
    RenameInputChanged(String),
    SubmitRenameFile,
    RequestRecycleBin,
    ConfirmRecycleBin,
    OpenContainingFolder,
    CopyPathInfo(u8),
    ToggleReadOnly,
    BeginEndSelect,
    ToggleIndentGuides,
    ToggleAutoCloseBrackets,
    ToggleDocMap,
    ToggleFunctionList,
    ToggleClipboardHistory,
    ToggleCharacterPanel,
    FoldAll,
    UnfoldAll,
    ToggleFoldAtCursor,
    JumpDocLine(usize),
    InsertTextLiteral(String),
    OpenAutoComplete,
    ApplyAutoComplete(String),
    SetTheme(String),
    TogglePreferences,
    SetTabWidth(usize),
    SetFontFamily(String),
    ToggleWordWrap,
    ToggleAutoIndent,
    ToggleDefaultLineEnding,
    OpenShortcutMapper,
    ShortcutFilterChanged(String),
    StartRebindShortcut(String),
    ResetCustomShortcuts,
    ToggleExtendedSearch,
    CountFindMatches,
    ColSetNumberMode(bool),
    ColTextChanged(String),
    ColInitialChanged(String),
    ColStepChanged(String),
    ColRepeatChanged(String),
    ColToggleZeros,
    ColToggleHex,
    ApplyColumnEditor,
    ToggleWhitespace,
    ToggleEolSymbols,
    ToggleAlwaysOnTop,
    ToggleFullscreen,
    ToggleDistractionFree,
    ToggleTailMonitoring,
    TailTick,
    ShowSummary,
    CopySummary(String),
    SetLanguage(SyntaxLanguage),
    OpenFindBar(bool),
    OpenIncrementalSearch,
    IncrementalQueryChanged(String),
    IncrementalStep(bool),
    OpenFindInFilesBar,
    FindInFilesDirChanged(String),
    FindInFilesExtChanged(String),
    BrowseFindInFilesDir,
    RunFindInFiles,
    RequestReplaceInFiles,
    ConfirmReplaceInFiles,
    FindAllInOpenTabs,
    MarkAllMatches,
    ClearAllMarks,
    ToggleMacroRecording,
    PlayMacroOnce,
    OpenRunMacroModal,
    MacroCountChanged(String),
    MacroUntilEofToggle,
    RunMacroMultiple,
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
    VolatileFind(bool),
    ReplaceOne,
    ReplaceAll,
    ToggleBookmark,
    JumpBookmark(bool),
    CopyBookmarkedLines,
    CutBookmarkedLines,
    DeleteBookmarkedLines,
    KeepOnlyBookmarkedLines,
    InverseBookmarks,
    ClearBookmarks,
    StartCompareWith(usize),
    CompareWithDiskFile,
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
    ReloadFile,
    Save,
    SaveAs,
    SaveCopyAs,
    SaveAll,
    ReopenClosedTab,
    CloseOtherTabs,
    OpenContainingFolder,
    Find,
    Replace,
    IncrementalSearch,
    FindInAllTabs,
    FindInFiles,
    MarkAll,
    ClearMarks,
    ToggleWordWrap,
    ToggleMacroRecord,
    PlayMacro,
    RunMacroMultiple,
    OpenShortcutMapper,
    RenameFile,
    MoveToRecycleBin,
    PrintDoc,
    ExportHtml,
    ToggleReadOnly,
    BeginEndSelect,
    ToggleIndentGuides,
    ToggleDocMap,
    ToggleFunctionList,
    ToggleClipboardHistory,
    ToggleCharacterPanel,
    FoldAll,
    UnfoldAll,
    AutoComplete,
    GoToLine,
    MatchingBrace,
    ToggleComment,
    ToggleBookmark,
    NextBookmark,
    InverseBookmarks,
    CopyBookmarks,
    DeleteBookmarks,
    KeepOnlyBookmarks,
    ToggleWhitespace,
    ToggleEol,
    ToggleAlwaysOnTop,
    ToggleFullscreen,
    ToggleDistractionFree,
    ToggleTail,
    ShowSummary,
    SetTheme(String),
    OpenPreferences,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CycleEol,
    CycleEncoding,
    InsertDateTime,
    OpenColumnEditor,
    ToggleHexView,
    ToggleSplitView,
    SetPlainText,
    SetAutoSyntax,
    SetLanguage(String),
    Transform(TransformKind),
    SwitchTab(usize),
    CompareTab(usize),
    CompareDiskFile,
    OpenRecent(PathBuf),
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
    is_maximized: bool,
    last_title_click: Option<Instant>,
    tabs: Vec<Document>,
    tab_languages: Vec<SyntaxLanguage>,
    pinned_tabs: HashSet<String>,
    dragging_tab: Option<usize>,
    last_tab_bar_click: Option<Instant>,
    closed_tabs: Vec<ClosedTabSnapshot>,
    active_tab: usize,
    next_untitled_num: usize,
    theme_registry: ThemeRegistry,
    active_theme_id: String,
    font_size: f32,
    word_wrap: bool,
    show_whitespace: bool,
    show_eol: bool,
    show_indent_guides: bool,
    auto_close_brackets: bool,
    show_doc_map: bool,
    show_function_list: bool,
    show_clipboard_panel: bool,
    clipboard_history: Vec<String>,
    show_char_panel: bool,
    begin_select_anchor: Option<usize>,
    show_autocomplete: bool,
    autocomplete_candidates: Vec<String>,
    autocomplete_prefix_start: usize,
    editor_context_pos: Point,
    context_url: Option<String>,
    rebinding_command: Option<String>,
    always_on_top: bool,
    is_fullscreen: bool,
    distraction_free: bool,
    tail_monitoring: bool,
    last_tail_len: u64,
    last_tail_check: Instant,
    editor_focused: bool,
    open_menu: Option<MenuKind>,
    open_submenu: Option<SubmenuKind>,
    session: Option<SessionStore>,
    highlight_cache: RefCell<HighlightCache>,
    show_find: bool,
    show_replace: bool,
    show_find_in_files: bool,
    find_in_files_dir: String,
    find_in_files_ext: String,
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
    marked_ranges: HashMap<String, Vec<(usize, usize, u8)>>,
    next_mark_slot: u8,
    show_incremental: bool,
    inc_query: String,
    inc_origin_byte: usize,
    search_results: Vec<SearchResultHit>,
    show_results_panel: bool,
    pending_replace_files: Option<ReplaceInFilesReport>,
    compare_view: Option<CompareState>,
    hex_mode: bool,
    hex_bytes_cache: Vec<u8>,
    split_tab: Option<usize>,
    secondary_focused: bool,
    context_tab: Option<usize>,
    confirm_close_tab: Option<usize>,
    confirm_recycle_tab: Option<usize>,
    external_change_tab: Option<usize>,
    show_settings: bool,
    show_summary: bool,
    show_shortcuts: bool,
    shortcut_filter: String,
    show_rename_modal: bool,
    rename_input: String,
    show_column_editor: bool,
    macro_recording: bool,
    recorded_macro: Vec<MacroAction>,
    show_macro_modal: bool,
    macro_repeat_input: String,
    macro_until_eof: bool,
    col_mode_numbers: bool,
    col_text: String,
    col_initial: String,
    col_step: String,
    col_repeat: String,
    col_leading_zeros: bool,
    col_hex: bool,
    config: AppConfig,
    status_notice: Option<(String, bool)>,
    modifiers: keyboard::Modifiers,
    find_input_id: iced::widget::Id,
    inc_input_id: iced::widget::Id,
    goto_input_id: iced::widget::Id,
    palette_input_id: iced::widget::Id,
    col_input_id: iced::widget::Id,
    rename_input_id: iced::widget::Id,
    macro_input_id: iced::widget::Id,
    shortcut_input_id: iced::widget::Id,
    emblem_handle: image::Handle,
}

impl ZpadApp {
    fn boot() -> (Self, Task<Message>) {
        let session = SessionStore::new(SessionStore::default_root()).ok();
        let config = session
            .as_ref()
            .map(SessionStore::load_config)
            .unwrap_or_default();
        let themes_dir = session.as_ref().map(SessionStore::themes_dir);
        let theme_registry = ThemeRegistry::load(themes_dir.as_deref());
        let mut tabs = Vec::new();
        let mut active_tab = 0usize;
        let mut next_untitled_num = 1usize;
        let mut active_theme_id = "slate-dark".to_owned();
        let mut notice = None;

        if let Some(ref store) = session
            && let Ok(Some((manifest, restored_docs))) = store.load_workspace()
        {
            active_theme_id = theme_registry
                .resolve_initial(manifest.theme_id.as_deref(), manifest.theme)
                .id
                .clone();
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
            let mut doc = Document::new_untitled(id, title);
            doc.set_line_ending(config.default_line_ending);
            tabs.push(doc);
            active_tab = 0;
        } else {
            active_tab = active_tab.min(tabs.len() - 1);
        }

        let tab_languages = vec![SyntaxLanguage::Auto; tabs.len()];
        let default_dir = std::env::current_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| ".".to_owned());

        let app = Self {
            window_id: None,
            is_maximized: false,
            last_title_click: None,
            tabs,
            tab_languages,
            pinned_tabs: HashSet::new(),
            dragging_tab: None,
            last_tab_bar_click: None,
            closed_tabs: Vec::new(),
            active_tab,
            next_untitled_num,
            theme_registry,
            active_theme_id,
            font_size: config.font_size.clamp(9.0, 36.0),
            word_wrap: config.word_wrap,
            show_whitespace: config.show_whitespace,
            show_eol: config.show_eol,
            show_indent_guides: config.show_indent_guides,
            auto_close_brackets: config.auto_close_brackets,
            show_doc_map: config.show_doc_map,
            show_function_list: config.show_function_list,
            show_clipboard_panel: false,
            clipboard_history: Vec::new(),
            show_char_panel: false,
            begin_select_anchor: None,
            show_autocomplete: false,
            autocomplete_candidates: Vec::new(),
            autocomplete_prefix_start: 0,
            editor_context_pos: Point::new(120.0, 120.0),
            context_url: None,
            rebinding_command: None,
            always_on_top: false,
            is_fullscreen: false,
            distraction_free: false,
            tail_monitoring: false,
            last_tail_len: 0,
            last_tail_check: Instant::now(),
            editor_focused: true,
            open_menu: None,
            open_submenu: None,
            session,
            highlight_cache: RefCell::new(HighlightCache::new()),
            show_find: false,
            show_replace: false,
            show_find_in_files: false,
            find_in_files_dir: default_dir,
            find_in_files_ext: String::new(),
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
            marked_ranges: HashMap::new(),
            next_mark_slot: 0,
            show_incremental: false,
            inc_query: String::new(),
            inc_origin_byte: 0,
            search_results: Vec::new(),
            show_results_panel: false,
            pending_replace_files: None,
            compare_view: None,
            hex_mode: false,
            hex_bytes_cache: Vec::new(),
            split_tab: None,
            secondary_focused: false,
            context_tab: None,
            confirm_close_tab: None,
            confirm_recycle_tab: None,
            external_change_tab: None,
            show_settings: false,
            show_summary: false,
            show_shortcuts: false,
            shortcut_filter: String::new(),
            show_rename_modal: false,
            rename_input: String::new(),
            show_column_editor: false,
            macro_recording: false,
            recorded_macro: Vec::new(),
            show_macro_modal: false,
            macro_repeat_input: "1".to_owned(),
            macro_until_eof: false,
            col_mode_numbers: false,
            col_text: String::new(),
            col_initial: "1".to_owned(),
            col_step: "1".to_owned(),
            col_repeat: "1".to_owned(),
            col_leading_zeros: false,
            col_hex: false,
            config,
            status_notice: notice,
            modifiers: keyboard::Modifiers::empty(),
            find_input_id: iced::widget::Id::unique(),
            inc_input_id: iced::widget::Id::unique(),
            goto_input_id: iced::widget::Id::unique(),
            palette_input_id: iced::widget::Id::unique(),
            col_input_id: iced::widget::Id::unique(),
            rename_input_id: iced::widget::Id::unique(),
            macro_input_id: iced::widget::Id::unique(),
            shortcut_input_id: iced::widget::Id::unique(),
            emblem_handle: image::Handle::from_bytes(TITLE_EMBLEM_PNG),
        };
        app.persist_session();
        (app, window::oldest().map(Message::WindowIdResolved))
    }

    fn title(&self) -> String {
        let doc = &self.tabs[self.active_tab];
        let dirty = if doc.is_dirty() { " •" } else { "" };
        let ro = if doc.is_read_only() { " [RO]" } else { "" };
        let tail = if self.tail_monitoring { " [TAIL]" } else { "" };
        format!("{}{}{}{} — Zpad", doc.title(), dirty, ro, tail)
    }

    fn active_theme(&self) -> &ZpadTheme {
        self.theme_registry.get(&self.active_theme_id)
    }

    fn theme(&self) -> Theme {
        let t = self.active_theme();
        t.palette.iced_theme(&t.name)
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            keyboard::listen().map(Message::KeyboardEvent),
            iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Mouse(iced::mouse::Event::WheelScrolled { delta }) => {
                    Some(Message::MouseWheel(delta))
                }
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )) => Some(Message::TabDragEnd),
                iced::Event::Window(window::Event::Focused) => Some(Message::WindowFocused),
                iced::Event::Window(window::Event::Resized(sz)) => Some(Message::WindowResized(sz)),
                iced::Event::Window(window::Event::FileDropped(path)) => {
                    Some(Message::FileDropped(path))
                }
                _ => None,
            }),
            Subscription::run(ipc_subscription),
        ];
        if self.tail_monitoring {
            subs.push(window::frames().map(|_| Message::TailTick));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Noop => {}
            Message::WindowIdResolved(id) => {
                self.window_id = id;
                return self.sync_window_chrome();
            }
            Message::TitleBarPressed => {
                self.open_menu = None;
                self.open_submenu = None;
                let now = Instant::now();
                let is_double = self
                    .last_title_click
                    .is_some_and(|prev| now.duration_since(prev).as_millis() < 350);
                self.last_title_click = Some(now);
                if let Some(id) = self.window_id {
                    if is_double {
                        self.last_title_click = None;
                        self.is_maximized = !self.is_maximized;
                        return Task::batch([
                            window::toggle_maximize(id),
                            self.sync_window_chrome(),
                        ]);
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
                    self.is_maximized = !self.is_maximized;
                    return Task::batch([window::toggle_maximize(id), self.sync_window_chrome()]);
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
                self.open_submenu = None;
                self.open_menu = if self.open_menu == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
            }
            Message::HoverMenu(kind) => {
                if matches!(
                    self.open_menu,
                    Some(
                        MenuKind::File
                            | MenuKind::Edit
                            | MenuKind::Search
                            | MenuKind::View
                            | MenuKind::Tools
                    )
                ) && self.open_menu != Some(kind)
                {
                    self.open_menu = Some(kind);
                    self.open_submenu = None;
                }
            }
            Message::OpenSubmenu(sub) => {
                if self.open_menu.is_some() {
                    self.open_submenu = sub;
                }
            }
            Message::CloseMenu => {
                self.open_menu = None;
                self.open_submenu = None;
                self.context_tab = None;
            }
            Message::WindowFocused => {
                if !self.tail_monitoring {
                    let idx = self.focused_tab_idx();
                    if self.tabs[idx].has_changed_on_disk() {
                        self.external_change_tab = Some(idx);
                    }
                }
            }
            Message::WindowResized(sz) => {
                if !self.is_maximized && !self.is_fullscreen {
                    self.config.window_width = sz.width.clamp(660.0, 3840.0);
                    self.config.window_height = sz.height.clamp(420.0, 2160.0);
                    self.persist_config();
                }
            }
            Message::FileDropped(path) => {
                if path.is_file() {
                    self.compare_view = None;
                    self.open_path(path);
                    if let Some(id) = self.window_id {
                        return window::gain_focus(id);
                    }
                }
            }
            Message::IgnoreExternalChange => {
                if let Some(idx) = self.external_change_tab.take()
                    && idx < self.tabs.len()
                {
                    self.tabs[idx].acknowledge_disk_state();
                }
            }
            Message::Editor(ev) => {
                self.open_menu = None;
                self.secondary_focused = false;
                return self.handle_editor_event(ev);
            }
            Message::SplitPaneEditor(is_sec, ev) => {
                self.open_menu = None;
                self.secondary_focused = is_sec;
                return self.handle_editor_event(ev);
            }
            Message::InsertDateTime => {
                self.open_menu = None;
                if self.macro_recording {
                    self.recorded_macro.push(MacroAction::InsertDateTime);
                }
                let stamp = current_datetime_string();
                let idx = self.focused_tab_idx();
                self.tabs[idx].insert_text(&stamp);
                self.after_doc_edit();
                self.status_notice = Some((format!("Inserted {stamp}"), false));
            }
            Message::ToggleHexView => {
                self.open_menu = None;
                self.compare_view = None;
                self.hex_mode = !self.hex_mode;
                if self.hex_mode {
                    self.refresh_hex_cache();
                    self.status_notice = Some(("Hex Viewer mode".to_owned(), false));
                } else {
                    self.editor_focused = true;
                    self.status_notice = Some(("Text Editor mode".to_owned(), false));
                }
            }
            Message::ToggleSplitView => {
                self.open_menu = None;
                self.compare_view = None;
                self.hex_mode = false;
                if self.split_tab.is_some() {
                    self.split_tab = None;
                    self.secondary_focused = false;
                    self.status_notice = Some(("Split view closed".to_owned(), false));
                } else {
                    let sec = if self.tabs.len() > 1 {
                        (self.active_tab + 1) % self.tabs.len()
                    } else {
                        self.active_tab
                    };
                    self.split_tab = Some(sec);
                    self.secondary_focused = false;
                    self.status_notice =
                        Some(("Split view opened (F8 to close)".to_owned(), false));
                }
            }
            Message::FocusSplitPane(is_sec) => {
                self.open_menu = None;
                if self.split_tab.is_some() {
                    self.secondary_focused = is_sec;
                    self.editor_focused = true;
                }
            }
            Message::IpcOpenPaths(paths) => {
                self.compare_view = None;
                self.hex_mode = false;
                for path in paths {
                    self.open_path(path);
                }
                if let Some(id) = self.window_id {
                    return window::gain_focus(id);
                }
            }
            Message::TriggerMenuPaste => {
                self.open_menu = None;
                return clipboard::read().map(Message::PasteClipboard);
            }
            Message::PasteClipboard(maybe_txt) => {
                if let Some(txt) = maybe_txt {
                    let normalized = txt.replace("\r\n", "\n").replace('\r', "\n");
                    let idx = self.focused_tab_idx();
                    self.tabs[idx].insert_text(&normalized);
                    self.after_doc_edit();
                }
            }
            Message::SelectTab(idx) => {
                self.open_menu = None;
                if idx < self.tabs.len() {
                    if self.split_tab.is_some() && self.secondary_focused {
                        self.split_tab = Some(idx);
                    } else {
                        self.active_tab = idx;
                    }
                    self.tail_monitoring = false;
                    self.compare_view = None;
                    self.editor_focused = true;
                    self.refresh_hex_cache();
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
            Message::RequestCloseTab(idx) => {
                self.open_menu = None;
                self.compare_view = None;
                if let Some(doc) = self.tabs.get(idx) {
                    if doc.path().is_some() && doc.is_dirty() {
                        self.active_tab = idx;
                        self.confirm_close_tab = Some(idx);
                    } else {
                        self.close_tab(idx);
                    }
                }
            }
            Message::ConfirmCloseSave(idx) => {
                self.confirm_close_tab = None;
                if idx < self.tabs.len() && self.save_tab_at(idx, false) {
                    self.close_tab(idx);
                }
            }
            Message::ConfirmCloseDiscard(idx) => {
                self.confirm_close_tab = None;
                self.close_tab(idx);
            }
            Message::CancelCloseTab => {
                self.confirm_close_tab = None;
                self.editor_focused = true;
            }
            Message::OpenTabMenu(idx) => {
                if idx < self.tabs.len() {
                    self.context_tab = Some(idx);
                    self.open_menu = Some(MenuKind::TabContext);
                }
            }
            Message::CloseTabsToRight(idx) => {
                self.open_menu = None;
                self.compare_view = None;
                for i in ((idx + 1)..self.tabs.len()).rev() {
                    if !self.is_tab_pinned(i)
                        && !(self.tabs[i].path().is_some() && self.tabs[i].is_dirty())
                    {
                        self.close_tab(i);
                    }
                }
            }
            Message::CloseTabsToLeft(idx) => {
                self.open_menu = None;
                self.compare_view = None;
                for i in (0..idx).rev() {
                    if !self.is_tab_pinned(i)
                        && !(self.tabs[i].path().is_some() && self.tabs[i].is_dirty())
                    {
                        self.close_tab(i);
                    }
                }
            }
            Message::MoveTabToSplit(idx) => {
                self.open_menu = None;
                self.compare_view = None;
                self.hex_mode = false;
                if idx < self.tabs.len() {
                    self.split_tab = Some(idx);
                    self.secondary_focused = true;
                    self.editor_focused = true;
                }
            }
            Message::TabDragStart(idx) => {
                self.dragging_tab = Some(idx);
                return self.update(Message::SelectTab(idx));
            }
            Message::TabDragOver(target) => {
                if let Some(from) = self.dragging_tab
                    && from != target
                    && from < self.tabs.len()
                    && target < self.tabs.len()
                {
                    // Keep pinned tabs grouped left and unpinned grouped right
                    if self.is_tab_pinned(from) == self.is_tab_pinned(target) {
                        self.reorder_tab(from, target);
                        self.dragging_tab = Some(target);
                    }
                }
            }
            Message::TabDragEnd => {
                self.dragging_tab = None;
            }
            Message::TogglePinTab(idx) => {
                self.open_menu = None;
                if idx < self.tabs.len() {
                    let id = self.tabs[idx].id().to_owned();
                    if self.pinned_tabs.remove(&id) {
                        // Move unpinned tab right after last remaining pinned tab
                        let pinned_end = self
                            .tabs
                            .iter()
                            .filter(|d| self.pinned_tabs.contains(d.id()))
                            .count();
                        if idx < pinned_end {
                            self.reorder_tab(idx, pinned_end.min(self.tabs.len() - 1));
                        }
                        self.status_notice = Some(("Unpinned tab".to_owned(), false));
                    } else {
                        let insert_at = self
                            .tabs
                            .iter()
                            .filter(|d| self.pinned_tabs.contains(d.id()))
                            .count();
                        self.pinned_tabs.insert(id);
                        if idx > insert_at {
                            self.reorder_tab(idx, insert_at);
                        }
                        self.status_notice = Some(("Pinned tab".to_owned(), false));
                    }
                }
            }
            Message::CloseOtherTabs => {
                self.open_menu = None;
                self.compare_view = None;
                let keep = self.context_tab.unwrap_or(self.active_tab);
                for i in (0..self.tabs.len()).rev() {
                    if i != keep
                        && !self.is_tab_pinned(i)
                        && !(self.tabs[i].path().is_some() && self.tabs[i].is_dirty())
                    {
                        self.close_tab(i);
                    }
                }
            }
            Message::CloseAllTabs => {
                self.open_menu = None;
                self.compare_view = None;
                while self.tabs.len() > 1 {
                    self.close_tab(self.tabs.len() - 1);
                }
                self.close_tab(0);
            }
            Message::ReopenClosedTab => {
                self.open_menu = None;
                if let Some(snap) = self.closed_tabs.pop() {
                    let id = fresh_tab_id(self.tabs.len() + 1);
                    let mut doc = Document::from_text(
                        id,
                        snap.title,
                        snap.path,
                        &snap.text_lf,
                        snap.encoding,
                        snap.line_ending,
                    );
                    doc.set_cursor_byte(snap.cursor_byte, false);
                    self.tabs.push(doc);
                    self.tab_languages.push(snap.language);
                    self.active_tab = self.tabs.len() - 1;
                    self.editor_focused = true;
                    self.persist_session();
                } else {
                    self.status_notice = Some(("No recently closed tabs".to_owned(), false));
                }
            }
            Message::NextTab => {
                self.open_menu = None;
                if self.tabs.len() > 1 {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    self.tail_monitoring = false;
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
                    self.tail_monitoring = false;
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
            Message::OpenRecentPath(path) => {
                self.open_menu = None;
                self.compare_view = None;
                self.open_path(path);
            }
            Message::ClearRecentFiles => {
                self.open_menu = None;
                self.config.clear_recent_files();
                self.persist_config();
                self.status_notice = Some(("Cleared recent files history".to_owned(), false));
            }
            Message::ReloadActiveTab => {
                self.open_menu = None;
                self.open_submenu = None;
                let idx = self.focused_tab_idx();
                let doc = &mut self.tabs[idx];
                match doc.reload_from_disk() {
                    Ok(true) => {
                        let title = doc.title().to_owned();
                        if self.external_change_tab == Some(idx) {
                            self.external_change_tab = None;
                        }
                        self.refresh_hex_cache();
                        self.persist_session();
                        self.status_notice = Some((format!("Reloaded {title}"), false));
                    }
                    Ok(false) => {
                        self.status_notice = Some(("Tab has no file on disk".to_owned(), true));
                    }
                    Err(err) => {
                        self.status_notice = Some((format!("Reload failed: {err}"), true));
                    }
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
            Message::SaveCopyAs => {
                self.open_menu = None;
                let doc = &self.tabs[self.active_tab];
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(doc.title())
                    .save_file()
                {
                    match std::fs::write(&path, doc.to_bytes()) {
                        Ok(()) => {
                            self.status_notice =
                                Some((format!("Saved copy to {}", path.display()), false));
                        }
                        Err(err) => {
                            self.status_notice = Some((format!("Save copy failed: {err}"), true));
                        }
                    }
                }
            }
            Message::SaveAllTabs => {
                self.open_menu = None;
                self.save_all();
            }
            Message::PrintActiveDoc => {
                self.open_menu = None;
                self.print_active_doc();
            }
            Message::ExportHtmlDoc => {
                self.open_menu = None;
                self.export_html_doc();
            }
            Message::EmptyTabBarClick => {
                let now = Instant::now();
                let is_double = self
                    .last_tab_bar_click
                    .is_some_and(|prev| now.duration_since(prev) < Duration::from_millis(400));
                if is_double {
                    self.last_tab_bar_click = None;
                    self.compare_view = None;
                    self.create_new_tab();
                } else {
                    self.last_tab_bar_click = Some(now);
                }
            }
            Message::ToggleReadOnly => {
                self.open_menu = None;
                let idx = self.focused_tab_idx();
                let next = !self.tabs[idx].is_read_only();
                self.tabs[idx].set_read_only(next);
                self.status_notice = Some((
                    if next {
                        "Tab set to Read-Only"
                    } else {
                        "Read-Only cleared"
                    }
                    .to_owned(),
                    false,
                ));
            }
            Message::BeginEndSelect => {
                self.open_menu = None;
                let idx = self.focused_tab_idx();
                let cur = self.tabs[idx].cursor_byte();
                if let Some(anchor) = self.begin_select_anchor.take() {
                    let a = anchor.min(self.tabs[idx].byte_len());
                    self.tabs[idx].set_selection(a, cur);
                    self.status_notice = Some(("Selection completed".to_owned(), false));
                } else {
                    self.begin_select_anchor = Some(cur);
                    self.status_notice = Some((
                        "Begin Select set — move cursor and trigger Begin/End Select again"
                            .to_owned(),
                        false,
                    ));
                }
            }
            Message::ToggleIndentGuides => {
                self.open_menu = None;
                self.show_indent_guides = !self.show_indent_guides;
                self.config.show_indent_guides = self.show_indent_guides;
                self.persist_config();
            }
            Message::ToggleAutoCloseBrackets => {
                self.auto_close_brackets = !self.auto_close_brackets;
                self.config.auto_close_brackets = self.auto_close_brackets;
                self.persist_config();
            }
            Message::ToggleDocMap => {
                self.open_menu = None;
                self.show_doc_map = !self.show_doc_map;
                self.config.show_doc_map = self.show_doc_map;
                self.persist_config();
            }
            Message::ToggleFunctionList => {
                self.open_menu = None;
                self.show_function_list = !self.show_function_list;
                self.config.show_function_list = self.show_function_list;
                self.persist_config();
            }
            Message::ToggleClipboardHistory => {
                self.open_menu = None;
                self.show_clipboard_panel = !self.show_clipboard_panel;
            }
            Message::ToggleCharacterPanel => {
                self.open_menu = None;
                self.show_char_panel = !self.show_char_panel;
            }
            Message::FoldAll => {
                self.open_menu = None;
                self.open_submenu = None;
                let idx = self.focused_tab_idx();
                self.tabs[idx].fold_all();
            }
            Message::UnfoldAll => {
                self.open_menu = None;
                self.open_submenu = None;
                let idx = self.focused_tab_idx();
                self.tabs[idx].unfold_all();
            }
            Message::ToggleFoldAtCursor => {
                self.open_menu = None;
                self.open_submenu = None;
                let idx = self.focused_tab_idx();
                let line_idx = self.tabs[idx].cursor_position().line - 1;
                if !self.tabs[idx].toggle_fold(line_idx) {
                    self.status_notice =
                        Some(("Current line has no foldable block".to_owned(), false));
                }
            }
            Message::JumpDocLine(line_1based) => {
                let idx = self.focused_tab_idx();
                self.tabs[idx].goto_line(line_1based.max(1));
                self.editor_focused = true;
            }
            Message::InsertTextLiteral(txt) => {
                let idx = self.focused_tab_idx();
                self.tabs[idx].insert_text(&txt);
                self.after_doc_edit();
                self.editor_focused = true;
            }
            Message::OpenAutoComplete => {
                self.open_menu = None;
                let idx = self.focused_tab_idx();
                let (prefix_start, prefix) = self.tabs[idx].word_prefix_at_cursor();
                let cands = self.tabs[idx].complete_word_candidates(&prefix, 12);
                if cands.is_empty() {
                    self.show_autocomplete = false;
                    self.status_notice = Some(("No completion matches".to_owned(), false));
                } else if cands.len() == 1 {
                    let word = cands[0].clone();
                    let cur = self.tabs[idx].cursor_byte();
                    self.tabs[idx].set_selection(prefix_start, cur);
                    self.tabs[idx].insert_text(&word);
                    self.after_doc_edit();
                } else {
                    self.autocomplete_prefix_start = prefix_start;
                    self.autocomplete_candidates = cands;
                    self.show_autocomplete = true;
                }
            }
            Message::ApplyAutoComplete(word) => {
                self.show_autocomplete = false;
                let idx = self.focused_tab_idx();
                let cur = self.tabs[idx].cursor_byte();
                let start = self.autocomplete_prefix_start.min(cur);
                self.tabs[idx].set_selection(start, cur);
                self.tabs[idx].insert_text(&word);
                self.after_doc_edit();
                self.editor_focused = true;
            }
            Message::StartRebindShortcut(cmd_id) => {
                self.rebinding_command = Some(cmd_id);
            }
            Message::ResetCustomShortcuts => {
                self.config.custom_shortcuts.clear();
                self.rebinding_command = None;
                self.persist_config();
                self.status_notice = Some(("Custom shortcuts reset to defaults".to_owned(), false));
            }
            Message::ToggleExtendedSearch => {
                self.search_opts.extended = !self.search_opts.extended;
                self.refresh_matches();
            }
            Message::CountFindMatches => {
                self.refresh_matches();
                self.status_notice = Some((
                    format!("Count: {} match(es) in active tab", self.matches.len()),
                    false,
                ));
            }
            Message::OpenRenameFile => {
                self.open_menu = None;
                let idx = self
                    .context_tab
                    .take()
                    .unwrap_or_else(|| self.focused_tab_idx())
                    .min(self.tabs.len() - 1);
                if self.tabs[idx].path().is_some() {
                    self.active_tab = idx;
                    self.rename_input = self.tabs[idx].title().to_owned();
                    self.show_rename_modal = true;
                    self.editor_focused = false;
                    return operation::focus(self.rename_input_id.clone());
                }
                self.status_notice =
                    Some(("Save the file to disk before renaming it".to_owned(), true));
            }
            Message::RenameInputChanged(val) => {
                self.rename_input = val;
            }
            Message::SubmitRenameFile => {
                self.submit_rename_file();
            }
            Message::RequestRecycleBin => {
                self.open_menu = None;
                let idx = self
                    .context_tab
                    .take()
                    .unwrap_or_else(|| self.focused_tab_idx())
                    .min(self.tabs.len() - 1);
                if self.tabs[idx].path().is_some() {
                    self.confirm_recycle_tab = Some(idx);
                    self.editor_focused = false;
                } else {
                    self.status_notice = Some((
                        "Tab has no file on disk to move to Recycle Bin".to_owned(),
                        true,
                    ));
                }
            }
            Message::ConfirmRecycleBin => {
                if let Some(idx) = self.confirm_recycle_tab.take() {
                    self.execute_recycle_bin(idx);
                }
            }
            Message::OpenContainingFolder => {
                self.open_menu = None;
                let idx = self
                    .context_tab
                    .take()
                    .unwrap_or_else(|| self.focused_tab_idx())
                    .min(self.tabs.len() - 1);
                if let Some(path) = self.tabs[idx].path() {
                    open_in_file_manager(path);
                } else {
                    self.status_notice = Some(("Tab is not saved on disk yet".to_owned(), true));
                }
            }
            Message::CopyPathInfo(kind) => {
                self.open_menu = None;
                let idx = self
                    .context_tab
                    .take()
                    .unwrap_or_else(|| self.focused_tab_idx())
                    .min(self.tabs.len() - 1);
                let doc = &self.tabs[idx];
                let value = match (kind, doc.path()) {
                    (0, Some(p)) => p.to_string_lossy().into_owned(),
                    (1, Some(p)) => p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| doc.title().to_owned()),
                    (2, Some(p)) => p
                        .parent()
                        .map(|d| d.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    (_, _) => doc.title().to_owned(),
                };
                self.status_notice = Some((format!("Copied: {value}"), false));
                return clipboard::write(value);
            }
            Message::SetTheme(theme_id) => {
                self.open_menu = None;
                self.open_submenu = None;
                let resolved = self.theme_registry.get(&theme_id).id.clone();
                self.active_theme_id = resolved;
                let name = self.active_theme().name.clone();
                self.persist_session();
                self.status_notice = Some((format!("Theme: {name}"), false));
                return self.sync_window_chrome();
            }
            Message::TogglePreferences => {
                self.open_menu = None;
                self.show_find = false;
                self.show_goto = false;
                self.show_palette = false;
                self.confirm_close_tab = None;
                self.show_settings = !self.show_settings;
                self.editor_focused = !self.show_settings;
            }
            Message::SetTabWidth(w) => {
                self.config.tab_width = w.clamp(1, 16);
                self.persist_config();
            }
            Message::SetFontFamily(family) => {
                self.config.font_family = family;
                self.persist_config();
            }
            Message::ToggleWordWrap => {
                self.open_menu = None;
                self.word_wrap = !self.word_wrap;
                self.config.word_wrap = self.word_wrap;
                self.persist_config();
                self.status_notice = Some((
                    if self.word_wrap {
                        "Word Wrap enabled"
                    } else {
                        "Word Wrap disabled"
                    }
                    .to_owned(),
                    false,
                ));
            }
            Message::ToggleAutoIndent => {
                self.config.auto_indent = !self.config.auto_indent;
                self.persist_config();
            }
            Message::ToggleDefaultLineEnding => {
                self.config.default_line_ending = match self.config.default_line_ending {
                    LineEnding::Crlf => LineEnding::Lf,
                    _ => LineEnding::Crlf,
                };
                self.persist_config();
            }
            Message::OpenShortcutMapper => {
                self.open_menu = None;
                self.open_submenu = None;
                self.show_settings = false;
                self.show_summary = false;
                self.show_column_editor = false;
                self.show_macro_modal = false;
                self.show_rename_modal = false;
                self.shortcut_filter.clear();
                self.show_shortcuts = true;
                self.editor_focused = false;
                return operation::focus(self.shortcut_input_id.clone());
            }
            Message::ShortcutFilterChanged(q) => {
                self.shortcut_filter = q;
            }
            Message::OpenColumnEditor => {
                self.open_menu = None;
                self.open_submenu = None;
                self.show_find = false;
                self.show_goto = false;
                self.show_palette = false;
                self.show_settings = false;
                self.show_summary = false;
                self.confirm_close_tab = None;
                self.show_column_editor = true;
                self.editor_focused = false;
                return operation::focus(self.col_input_id.clone());
            }
            Message::ColSetNumberMode(is_num) => {
                self.col_mode_numbers = is_num;
            }
            Message::ColTextChanged(val) => {
                self.col_text = val;
            }
            Message::ColInitialChanged(val) => {
                self.col_initial = val
                    .chars()
                    .enumerate()
                    .filter(|&(i, c)| c.is_ascii_digit() || (i == 0 && c == '-'))
                    .map(|(_, c)| c)
                    .collect();
            }
            Message::ColStepChanged(val) => {
                self.col_step = val
                    .chars()
                    .enumerate()
                    .filter(|&(i, c)| c.is_ascii_digit() || (i == 0 && c == '-'))
                    .map(|(_, c)| c)
                    .collect();
            }
            Message::ColRepeatChanged(val) => {
                self.col_repeat = val.chars().filter(|c| c.is_ascii_digit()).collect();
            }
            Message::ColToggleZeros => {
                self.col_leading_zeros = !self.col_leading_zeros;
            }
            Message::ColToggleHex => {
                self.col_hex = !self.col_hex;
            }
            Message::ApplyColumnEditor => {
                let mode = if self.col_mode_numbers {
                    ColumnEditorMode::Numbers {
                        initial: self.col_initial.parse().unwrap_or(1),
                        step: self.col_step.parse().unwrap_or(1),
                        repeat: self.col_repeat.parse().unwrap_or(1).max(1),
                        leading_zeros: self.col_leading_zeros,
                        format: if self.col_hex {
                            ColumnNumberFormat::Hexadecimal
                        } else {
                            ColumnNumberFormat::Decimal
                        },
                    }
                } else {
                    ColumnEditorMode::Text(self.col_text.clone())
                };
                let idx = self.focused_tab_idx();
                self.tabs[idx].apply_column_editor(&mode);
                self.after_doc_edit();
                self.show_column_editor = false;
                self.editor_focused = true;
                self.status_notice = Some(("Column edit applied".to_owned(), false));
            }
            Message::ToggleWhitespace => {
                self.open_menu = None;
                self.show_whitespace = !self.show_whitespace;
                self.config.show_whitespace = self.show_whitespace;
                self.persist_config();
            }
            Message::ToggleEolSymbols => {
                self.open_menu = None;
                self.show_eol = !self.show_eol;
                self.config.show_eol = self.show_eol;
                self.persist_config();
            }
            Message::ToggleAlwaysOnTop => {
                self.open_menu = None;
                self.always_on_top = !self.always_on_top;
                if let Some(id) = self.window_id {
                    return window::set_level(
                        id,
                        if self.always_on_top {
                            Level::AlwaysOnTop
                        } else {
                            Level::Normal
                        },
                    );
                }
            }
            Message::ToggleFullscreen => {
                self.open_menu = None;
                self.is_fullscreen = !self.is_fullscreen;
                if let Some(id) = self.window_id {
                    return Task::batch([
                        window::set_mode(
                            id,
                            if self.is_fullscreen {
                                Mode::Fullscreen
                            } else {
                                Mode::Windowed
                            },
                        ),
                        self.sync_window_chrome(),
                    ]);
                }
            }
            Message::ToggleDistractionFree => {
                self.open_menu = None;
                self.distraction_free = !self.distraction_free;
                self.editor_focused = true;
            }
            Message::ToggleTailMonitoring => {
                self.open_menu = None;
                if let Some(path) = self.tabs[self.active_tab].path() {
                    self.tail_monitoring = !self.tail_monitoring;
                    if self.tail_monitoring {
                        self.last_tail_len = std::fs::metadata(path).map_or(0, |m| m.len());
                        self.tabs[self.active_tab].move_doc_end(false);
                        self.status_notice = Some(("Tail -f monitoring enabled".to_owned(), false));
                    } else {
                        self.status_notice = Some(("Tail -f monitoring stopped".to_owned(), false));
                    }
                } else {
                    self.status_notice =
                        Some(("Tail -f requires a saved file on disk".to_owned(), true));
                }
            }
            Message::TailTick => {
                if self.tail_monitoring
                    && self.last_tail_check.elapsed() >= Duration::from_millis(500)
                {
                    self.last_tail_check = Instant::now();
                    if let Some(path) = self.tabs[self.active_tab].path().map(PathBuf::from)
                        && let Ok(meta) = std::fs::metadata(&path)
                    {
                        let len = meta.len();
                        if len != self.last_tail_len {
                            self.last_tail_len = len;
                            if self.tabs[self.active_tab].reload_from_disk().is_ok() {
                                self.tabs[self.active_tab].move_doc_end(false);
                            }
                        }
                    }
                }
            }
            Message::ShowSummary => {
                self.open_menu = None;
                self.open_submenu = None;
                self.show_settings = false;
                self.show_palette = false;
                self.confirm_close_tab = None;
                self.show_summary = true;
                self.editor_focused = false;
            }
            Message::CopySummary(text) => {
                self.show_summary = false;
                self.editor_focused = true;
                self.status_notice = Some(("Document summary copied".to_owned(), false));
                return clipboard::write(text);
            }
            Message::SetLanguage(lang) => {
                self.open_menu = None;
                self.open_submenu = None;
                let idx = self.focused_tab_idx();
                self.tab_languages[idx] = lang;
            }
            Message::OpenFindBar(with_replace) => {
                self.open_menu = None;
                self.show_goto = false;
                self.show_palette = false;
                self.show_incremental = false;
                self.show_find_in_files = false;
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
            Message::OpenIncrementalSearch => {
                self.open_menu = None;
                self.show_find = false;
                self.show_goto = false;
                self.show_palette = false;
                self.show_incremental = true;
                self.inc_origin_byte = self.tabs[self.active_tab].cursor_byte();
                self.editor_focused = false;
                return operation::focus(self.inc_input_id.clone());
            }
            Message::IncrementalQueryChanged(q) => {
                self.inc_query = q.clone();
                if q.is_empty() {
                    self.tabs[self.active_tab].set_cursor_byte(self.inc_origin_byte, false);
                } else if let Ok(hits) = self.tabs[self.active_tab].find_all(&q, &self.search_opts)
                    && let Some((_, m)) = find_next(&hits, self.inc_origin_byte)
                {
                    self.tabs[self.active_tab].set_selection(m.start, m.end);
                }
            }
            Message::IncrementalStep(forward) => {
                if !self.inc_query.is_empty()
                    && let Ok(hits) =
                        self.tabs[self.active_tab].find_all(&self.inc_query, &self.search_opts)
                {
                    let doc = &mut self.tabs[self.active_tab];
                    let chosen = if forward {
                        find_next(&hits, doc.cursor_byte() + 1)
                    } else {
                        find_prev(&hits, doc.cursor_byte())
                    };
                    if let Some((_, m)) = chosen {
                        doc.set_selection(m.start, m.end);
                    }
                }
            }
            Message::OpenFindInFilesBar => {
                self.open_menu = None;
                self.show_goto = false;
                self.show_palette = false;
                self.show_replace = false;
                self.show_find = true;
                self.show_find_in_files = true;
                self.editor_focused = false;
                if let Some(dir) = self.tabs[self.active_tab]
                    .path()
                    .and_then(|p| p.parent())
                    .map(|p| p.to_string_lossy().into_owned())
                {
                    self.find_in_files_dir = dir;
                }
                return operation::focus(self.find_input_id.clone());
            }
            Message::FindInFilesDirChanged(d) => {
                self.find_in_files_dir = d;
            }
            Message::FindInFilesExtChanged(e) => {
                self.find_in_files_ext = e;
            }
            Message::BrowseFindInFilesDir => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.find_in_files_dir = dir.to_string_lossy().into_owned();
                }
            }
            Message::RunFindInFiles => {
                self.run_find_in_files();
            }
            Message::RequestReplaceInFiles => {
                self.request_replace_in_files();
            }
            Message::ConfirmReplaceInFiles => {
                self.execute_replace_in_files();
            }
            Message::FindAllInOpenTabs => {
                self.open_menu = None;
                self.run_find_in_all_tabs();
            }
            Message::MarkAllMatches => {
                self.open_menu = None;
                self.mark_all_matches();
            }
            Message::ClearAllMarks => {
                self.open_menu = None;
                let id = self.tabs[self.focused_tab_idx()].id().to_owned();
                self.marked_ranges.remove(&id);
                self.status_notice = Some(("Cleared token marks".to_owned(), false));
            }
            Message::ToggleMacroRecording => {
                self.open_menu = None;
                self.open_submenu = None;
                if self.macro_recording {
                    self.macro_recording = false;
                    self.status_notice = Some((
                        format!("Macro recorded ({} step(s))", self.recorded_macro.len()),
                        false,
                    ));
                } else {
                    self.recorded_macro.clear();
                    self.macro_recording = true;
                    self.status_notice = Some((
                        "Recording macro... (Ctrl+Shift+R to stop)".to_owned(),
                        false,
                    ));
                }
            }
            Message::PlayMacroOnce => {
                self.open_menu = None;
                self.open_submenu = None;
                self.play_macro_steps(1, false);
            }
            Message::OpenRunMacroModal => {
                self.open_menu = None;
                self.open_submenu = None;
                self.show_macro_modal = true;
                self.editor_focused = false;
                return operation::focus(self.macro_input_id.clone());
            }
            Message::MacroCountChanged(v) => {
                self.macro_repeat_input = v.chars().filter(|c| c.is_ascii_digit()).collect();
            }
            Message::MacroUntilEofToggle => {
                self.macro_until_eof = !self.macro_until_eof;
            }
            Message::RunMacroMultiple => {
                let n = self
                    .macro_repeat_input
                    .parse::<usize>()
                    .unwrap_or(1)
                    .clamp(1, 5000);
                let until_eof = self.macro_until_eof;
                self.show_macro_modal = false;
                self.editor_focused = true;
                self.play_macro_steps(n, until_eof);
            }
            Message::JumpSearchResult(idx) => {
                if let Some(hit) = self.search_results.get(idx).cloned() {
                    if let Some(tab_idx) = hit.tab_idx {
                        if tab_idx < self.tabs.len() {
                            self.active_tab = tab_idx;
                            self.compare_view = None;
                            self.tabs[tab_idx].set_selection(hit.start_byte, hit.end_byte);
                            self.editor_focused = true;
                        }
                    } else if let Some(path) = hit.path {
                        self.compare_view = None;
                        self.open_path(path);
                        self.tabs[self.active_tab].set_selection(hit.start_byte, hit.end_byte);
                        self.editor_focused = true;
                    }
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
                self.show_find_in_files = false;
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
                self.show_find_in_files = false;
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
                let had_overlay = self.open_menu.is_some()
                    || self.show_find
                    || self.show_replace
                    || self.show_find_in_files
                    || self.show_incremental
                    || self.show_goto
                    || self.show_palette
                    || self.show_autocomplete
                    || self.show_settings
                    || self.show_summary
                    || self.show_shortcuts
                    || self.show_rename_modal
                    || self.show_column_editor
                    || self.show_macro_modal
                    || self.confirm_close_tab.is_some()
                    || self.confirm_recycle_tab.is_some()
                    || self.pending_replace_files.is_some()
                    || self.distraction_free;
                self.open_menu = None;
                self.open_submenu = None;
                self.show_find = false;
                self.show_replace = false;
                self.show_find_in_files = false;
                self.show_incremental = false;
                self.show_goto = false;
                self.show_palette = false;
                self.show_autocomplete = false;
                self.show_settings = false;
                self.show_summary = false;
                self.show_shortcuts = false;
                self.rebinding_command = None;
                self.show_rename_modal = false;
                self.show_column_editor = false;
                self.show_macro_modal = false;
                self.confirm_close_tab = None;
                self.confirm_recycle_tab = None;
                self.pending_replace_files = None;
                self.dragging_tab = None;
                self.distraction_free = false;
                self.editor_focused = true;
                self.status_notice = None;
                if !had_overlay {
                    let idx = self.focused_tab_idx();
                    self.tabs[idx].clear_extra_cursors();
                }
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
            Message::VolatileFind(forward) => {
                let doc = &self.tabs[self.active_tab];
                let q = doc
                    .selected_text()
                    .filter(|s| !s.is_empty() && !s.contains('\n'))
                    .or_else(|| word_at_byte(doc.rope(), doc.cursor_byte()));
                if let Some(word) = q {
                    self.find_query = word;
                    self.refresh_matches();
                    self.jump_match(forward);
                }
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
            Message::CutBookmarkedLines => {
                self.open_menu = None;
                let text = self.tabs[self.active_tab].copy_bookmarked_lines();
                if text.is_empty() {
                    self.status_notice = Some(("No bookmarked lines".to_owned(), false));
                } else {
                    let removed = self.tabs[self.active_tab].filter_bookmarked_lines(false);
                    self.after_doc_edit();
                    self.status_notice = Some((format!("Cut {removed} bookmarked line(s)"), false));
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
            Message::InverseBookmarks => {
                self.open_menu = None;
                self.tabs[self.active_tab].inverse_bookmarks();
            }
            Message::ClearBookmarks => {
                self.open_menu = None;
                self.tabs[self.active_tab].clear_bookmarks();
            }
            Message::StartCompareWith(other_idx) => {
                self.open_menu = None;
                self.open_submenu = None;
                let left_idx = self.focused_tab_idx();
                if other_idx < self.tabs.len() && other_idx != left_idx {
                    let left = &self.tabs[left_idx];
                    let right = &self.tabs[other_idx];
                    let report = diff_texts(&left.text(), &right.text());
                    self.compare_view = Some(CompareState {
                        left_title: left.title().to_owned(),
                        right_title: right.title().to_owned(),
                        report,
                    });
                }
            }
            Message::CompareWithDiskFile => {
                self.open_menu = None;
                self.open_submenu = None;
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    let left = &self.tabs[self.focused_tab_idx()];
                    match Document::load_from_path("cmp-disk", &path) {
                        Ok(disk_doc) => {
                            let report = diff_texts(&left.text(), &disk_doc.text());
                            self.compare_view = Some(CompareState {
                                left_title: left.title().to_owned(),
                                right_title: disk_doc.title().to_owned(),
                                report,
                            });
                        }
                        Err(err) => {
                            self.status_notice =
                                Some((format!("Could not read {}: {err}", path.display()), true));
                        }
                    }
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
                return self.apply_transform(kind);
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

                    if self.show_shortcuts
                        && let Some(ref target_cmd) = self.rebinding_command.clone()
                    {
                        if let Some(combo) = format_key_combo(ctrl, alt, shift, key.as_ref()) {
                            self.config
                                .custom_shortcuts
                                .insert(target_cmd.clone(), combo.clone());
                            self.rebinding_command = None;
                            self.persist_config();
                            self.status_notice =
                                Some((format!("Bound {target_cmd} -> {combo}"), false));
                            return Task::none();
                        }
                        if matches!(key.as_ref(), Key::Named(key::Named::Escape)) {
                            self.rebinding_command = None;
                            return Task::none();
                        }
                    }

                    if !self.config.custom_shortcuts.is_empty()
                        && let Some(combo) = format_key_combo(ctrl, alt, shift, key.as_ref())
                        && let Some((cmd_name, _)) = self
                            .config
                            .custom_shortcuts
                            .iter()
                            .find(|(_, v)| *v == &combo)
                        && let Some(task) = self.dispatch_rebound_command(cmd_name.clone())
                    {
                        return task;
                    }

                    if ctrl && !alt {
                        match key.as_ref() {
                            Key::Named(key::Named::Space) => {
                                return self.update(Message::OpenAutoComplete);
                            }
                            Key::Character("p") | Key::Character("P") if shift => {
                                return self.update(Message::OpenCommandPalette);
                            }
                            Key::Character("p") => {
                                return self.update(Message::PrintActiveDoc);
                            }
                            Key::Character("j") => {
                                return self
                                    .update(Message::ApplyTransform(TransformKind::JoinLines));
                            }
                            Key::Character("i") => {
                                return self
                                    .update(Message::ApplyTransform(TransformKind::SplitLines));
                            }
                            Key::Character("r") | Key::Character("R") if shift => {
                                return self.update(Message::ToggleMacroRecording);
                            }
                            Key::Character("t") | Key::Character("T") if shift => {
                                return self.update(Message::ReopenClosedTab);
                            }
                            Key::Character("f") | Key::Character("F") if shift => {
                                return self.update(Message::OpenFindInFilesBar);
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
                            Key::Character("r") => {
                                return self.update(Message::ReloadActiveTab);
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
                                return self
                                    .update(Message::RequestCloseTab(self.focused_tab_idx()));
                            }
                            Key::Character(",") => {
                                return self.update(Message::TogglePreferences);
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
                            Key::Named(key::Named::F3) => {
                                return self.update(Message::VolatileFind(!shift));
                            }
                            _ => {}
                        }
                    } else if ctrl && alt {
                        match key.as_ref() {
                            Key::Character("s") => {
                                self.open_menu = None;
                                self.save_active(true);
                            }
                            Key::Character("i") | Key::Character("I") => {
                                return self.update(Message::OpenIncrementalSearch);
                            }
                            Key::Character("f") => {
                                return self.update(Message::ToggleFoldAtCursor);
                            }
                            Key::Character("c") if self.tabs.len() > 1 => {
                                let other = (self.active_tab + 1) % self.tabs.len();
                                return self.update(Message::StartCompareWith(other));
                            }
                            _ => {}
                        }
                    } else if alt && matches!(key.as_ref(), Key::Character("z")) {
                        self.show_whitespace = !self.show_whitespace;
                        self.show_eol = self.show_whitespace;
                    } else if alt && matches!(key.as_ref(), Key::Character("w")) {
                        return self.update(Message::ToggleWordWrap);
                    } else if alt && matches!(key.as_ref(), Key::Character("c")) {
                        return self.update(Message::OpenColumnEditor);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F5))
                        && !ctrl
                        && !alt
                        && !shift
                    {
                        return self.update(Message::InsertDateTime);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F6)) && !ctrl && !alt {
                        return self.update(if shift {
                            Message::OpenRunMacroModal
                        } else {
                            Message::PlayMacroOnce
                        });
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F8))
                        && !ctrl
                        && !alt
                        && !shift
                    {
                        return self.update(Message::ToggleSplitView);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F11)) {
                        return self.update(Message::ToggleFullscreen);
                    } else if matches!(key.as_ref(), Key::Named(key::Named::F12)) {
                        return self.update(Message::ToggleDistractionFree);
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
            PaletteAction::ReloadFile => self.update(Message::ReloadActiveTab),
            PaletteAction::Save => self.update(Message::SaveActiveTab),
            PaletteAction::SaveAs => self.update(Message::SaveActiveTabAs),
            PaletteAction::SaveCopyAs => self.update(Message::SaveCopyAs),
            PaletteAction::SaveAll => self.update(Message::SaveAllTabs),
            PaletteAction::ReopenClosedTab => self.update(Message::ReopenClosedTab),
            PaletteAction::CloseOtherTabs => self.update(Message::CloseOtherTabs),
            PaletteAction::OpenContainingFolder => self.update(Message::OpenContainingFolder),
            PaletteAction::Find => self.update(Message::OpenFindBar(false)),
            PaletteAction::Replace => self.update(Message::OpenFindBar(true)),
            PaletteAction::IncrementalSearch => self.update(Message::OpenIncrementalSearch),
            PaletteAction::FindInAllTabs => self.update(Message::FindAllInOpenTabs),
            PaletteAction::FindInFiles => self.update(Message::OpenFindInFilesBar),
            PaletteAction::MarkAll => self.update(Message::MarkAllMatches),
            PaletteAction::ClearMarks => self.update(Message::ClearAllMarks),
            PaletteAction::ToggleWordWrap => self.update(Message::ToggleWordWrap),
            PaletteAction::ToggleMacroRecord => self.update(Message::ToggleMacroRecording),
            PaletteAction::PlayMacro => self.update(Message::PlayMacroOnce),
            PaletteAction::RunMacroMultiple => self.update(Message::OpenRunMacroModal),
            PaletteAction::OpenShortcutMapper => self.update(Message::OpenShortcutMapper),
            PaletteAction::RenameFile => self.update(Message::OpenRenameFile),
            PaletteAction::MoveToRecycleBin => self.update(Message::RequestRecycleBin),
            PaletteAction::PrintDoc => self.update(Message::PrintActiveDoc),
            PaletteAction::ExportHtml => self.update(Message::ExportHtmlDoc),
            PaletteAction::ToggleReadOnly => self.update(Message::ToggleReadOnly),
            PaletteAction::BeginEndSelect => self.update(Message::BeginEndSelect),
            PaletteAction::ToggleIndentGuides => self.update(Message::ToggleIndentGuides),
            PaletteAction::ToggleDocMap => self.update(Message::ToggleDocMap),
            PaletteAction::ToggleFunctionList => self.update(Message::ToggleFunctionList),
            PaletteAction::ToggleClipboardHistory => self.update(Message::ToggleClipboardHistory),
            PaletteAction::ToggleCharacterPanel => self.update(Message::ToggleCharacterPanel),
            PaletteAction::FoldAll => self.update(Message::FoldAll),
            PaletteAction::UnfoldAll => self.update(Message::UnfoldAll),
            PaletteAction::AutoComplete => self.update(Message::OpenAutoComplete),
            PaletteAction::GoToLine => self.update(Message::OpenGoToLine),
            PaletteAction::MatchingBrace => {
                self.update(Message::Editor(EditorEvent::GotoMatchingBrace))
            }
            PaletteAction::ToggleComment => {
                self.update(Message::Editor(EditorEvent::ToggleLineComment))
            }
            PaletteAction::ToggleBookmark => self.update(Message::ToggleBookmark),
            PaletteAction::NextBookmark => self.update(Message::JumpBookmark(true)),
            PaletteAction::InverseBookmarks => self.update(Message::InverseBookmarks),
            PaletteAction::CopyBookmarks => self.update(Message::CopyBookmarkedLines),
            PaletteAction::DeleteBookmarks => self.update(Message::DeleteBookmarkedLines),
            PaletteAction::KeepOnlyBookmarks => self.update(Message::KeepOnlyBookmarkedLines),
            PaletteAction::ToggleWhitespace => self.update(Message::ToggleWhitespace),
            PaletteAction::ToggleEol => self.update(Message::ToggleEolSymbols),
            PaletteAction::ToggleAlwaysOnTop => self.update(Message::ToggleAlwaysOnTop),
            PaletteAction::ToggleFullscreen => self.update(Message::ToggleFullscreen),
            PaletteAction::ToggleDistractionFree => self.update(Message::ToggleDistractionFree),
            PaletteAction::ToggleTail => self.update(Message::ToggleTailMonitoring),
            PaletteAction::ShowSummary => self.update(Message::ShowSummary),
            PaletteAction::SetTheme(id) => self.update(Message::SetTheme(id)),
            PaletteAction::OpenPreferences => self.update(Message::TogglePreferences),
            PaletteAction::ZoomIn => self.update(Message::ZoomStep(1)),
            PaletteAction::ZoomOut => self.update(Message::ZoomStep(-1)),
            PaletteAction::ZoomReset => self.update(Message::ZoomStep(0)),
            PaletteAction::CycleEol => self.update(Message::CycleLineEnding),
            PaletteAction::CycleEncoding => self.update(Message::CycleEncoding),
            PaletteAction::InsertDateTime => self.update(Message::InsertDateTime),
            PaletteAction::OpenColumnEditor => self.update(Message::OpenColumnEditor),
            PaletteAction::ToggleHexView => self.update(Message::ToggleHexView),
            PaletteAction::ToggleSplitView => self.update(Message::ToggleSplitView),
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
            PaletteAction::CompareDiskFile => self.update(Message::CompareWithDiskFile),
            PaletteAction::OpenRecent(path) => self.update(Message::OpenRecentPath(path)),
        }
    }

    fn filtered_palette_commands(&self) -> Vec<PaletteCommand> {
        let mut cmds = vec![
            cmd("File: New Tab", "Ctrl+N", PaletteAction::NewTab),
            cmd("File: Open...", "Ctrl+O", PaletteAction::OpenFile),
            cmd(
                "File: Reload from Disk",
                "Ctrl+R",
                PaletteAction::ReloadFile,
            ),
            cmd("File: Save", "Ctrl+S", PaletteAction::Save),
            cmd("File: Save As...", "Ctrl+Alt+S", PaletteAction::SaveAs),
            cmd("File: Save a Copy As...", "", PaletteAction::SaveCopyAs),
            cmd("File: Save All", "Ctrl+Shift+S", PaletteAction::SaveAll),
            cmd(
                "File: Reopen Closed Tab",
                "Ctrl+Shift+T",
                PaletteAction::ReopenClosedTab,
            ),
            cmd("File: Close Other Tabs", "", PaletteAction::CloseOtherTabs),
            cmd(
                "File: Open Containing Folder",
                "",
                PaletteAction::OpenContainingFolder,
            ),
            cmd(
                "Edit: Toggle Line Comment",
                "Ctrl+Q",
                PaletteAction::ToggleComment,
            ),
            cmd(
                "Edit: Insert Date / Time",
                "F5",
                PaletteAction::InsertDateTime,
            ),
            cmd(
                "Edit: Column Editor...",
                "Alt+C",
                PaletteAction::OpenColumnEditor,
            ),
            cmd(
                "Edit: UPPERCASE",
                "",
                PaletteAction::Transform(TransformKind::CaseUpper),
            ),
            cmd(
                "Edit: lowercase",
                "",
                PaletteAction::Transform(TransformKind::CaseLower),
            ),
            cmd(
                "Edit: Title Case",
                "",
                PaletteAction::Transform(TransformKind::CaseTitle),
            ),
            cmd(
                "Edit: Sentence case",
                "",
                PaletteAction::Transform(TransformKind::CaseSentence),
            ),
            cmd(
                "Edit: iNVERT cASE",
                "",
                PaletteAction::Transform(TransformKind::CaseInvert),
            ),
            cmd("Search: Find", "Ctrl+F", PaletteAction::Find),
            cmd("Search: Replace", "Ctrl+H", PaletteAction::Replace),
            cmd(
                "Search: Incremental Search",
                "Ctrl+Alt+I",
                PaletteAction::IncrementalSearch,
            ),
            cmd(
                "Search: Find in Files...",
                "Ctrl+Shift+F",
                PaletteAction::FindInFiles,
            ),
            cmd(
                "Search: Find All in Open Tabs",
                "",
                PaletteAction::FindInAllTabs,
            ),
            cmd("Search: Mark All Occurrences", "", PaletteAction::MarkAll),
            cmd("Search: Clear Token Marks", "", PaletteAction::ClearMarks),
            cmd(
                "File: Rename File on Disk...",
                "",
                PaletteAction::RenameFile,
            ),
            cmd(
                "File: Move Active File to Recycle Bin...",
                "",
                PaletteAction::MoveToRecycleBin,
            ),
            cmd("View: Word Wrap", "Alt+W", PaletteAction::ToggleWordWrap),
            cmd(
                "View: Shortcut Mapper...",
                "",
                PaletteAction::OpenShortcutMapper,
            ),
            cmd(
                "Macro: Start / Stop Recording",
                "Ctrl+Shift+R",
                PaletteAction::ToggleMacroRecord,
            ),
            cmd("Macro: Playback Once", "F6", PaletteAction::PlayMacro),
            cmd(
                "Macro: Run Multiple Times...",
                "Shift+F6",
                PaletteAction::RunMacroMultiple,
            ),
            cmd("File: Print...", "Ctrl+P", PaletteAction::PrintDoc),
            cmd("File: Export as HTML...", "", PaletteAction::ExportHtml),
            cmd(
                "Edit: Join Lines",
                "Ctrl+J",
                PaletteAction::Transform(TransformKind::JoinLines),
            ),
            cmd(
                "Edit: Split Lines",
                "Ctrl+I",
                PaletteAction::Transform(TransformKind::SplitLines),
            ),
            cmd(
                "Edit: Toggle Read-Only Mode",
                "",
                PaletteAction::ToggleReadOnly,
            ),
            cmd(
                "Edit: Begin / End Select",
                "",
                PaletteAction::BeginEndSelect,
            ),
            cmd(
                "Edit: Clipboard History",
                "",
                PaletteAction::ToggleClipboardHistory,
            ),
            cmd(
                "Edit: Character Panel",
                "",
                PaletteAction::ToggleCharacterPanel,
            ),
            cmd(
                "Edit: Auto-Complete Word",
                "Ctrl+Space",
                PaletteAction::AutoComplete,
            ),
            cmd(
                "View: Show Indent Guides",
                "",
                PaletteAction::ToggleIndentGuides,
            ),
            cmd("View: Document Map", "", PaletteAction::ToggleDocMap),
            cmd("View: Function List", "", PaletteAction::ToggleFunctionList),
            cmd("View: Fold All", "", PaletteAction::FoldAll),
            cmd("View: Unfold All", "", PaletteAction::UnfoldAll),
            cmd("Search: Go to Line", "Ctrl+G", PaletteAction::GoToLine),
            cmd(
                "Search: Go to Matching Brace",
                "Ctrl+B",
                PaletteAction::MatchingBrace,
            ),
            cmd(
                "Bookmark: Toggle Line",
                "Ctrl+F2",
                PaletteAction::ToggleBookmark,
            ),
            cmd("Bookmark: Next Bookmark", "F2", PaletteAction::NextBookmark),
            cmd(
                "Bookmark: Inverse Bookmarks",
                "",
                PaletteAction::InverseBookmarks,
            ),
            cmd(
                "Bookmark: Copy Bookmarked Lines",
                "",
                PaletteAction::CopyBookmarks,
            ),
            cmd(
                "Bookmark: Delete Bookmarked Lines",
                "",
                PaletteAction::DeleteBookmarks,
            ),
            cmd(
                "Bookmark: Keep Only Bookmarked Lines",
                "",
                PaletteAction::KeepOnlyBookmarks,
            ),
            cmd(
                "View: Toggle Whitespace Markers",
                "Alt+Z",
                PaletteAction::ToggleWhitespace,
            ),
            cmd(
                "View: Toggle End-of-Line Symbols",
                "",
                PaletteAction::ToggleEol,
            ),
            cmd("View: Always on Top", "", PaletteAction::ToggleAlwaysOnTop),
            cmd(
                "View: Toggle Full Screen",
                "F11",
                PaletteAction::ToggleFullscreen,
            ),
            cmd(
                "View: Distraction-Free / Post-It Mode",
                "F12",
                PaletteAction::ToggleDistractionFree,
            ),
            cmd("View: Monitoring (Tail -f)", "", PaletteAction::ToggleTail),
            cmd("View: Document Summary...", "", PaletteAction::ShowSummary),
            cmd("View: Toggle Hex Viewer", "", PaletteAction::ToggleHexView),
            cmd(
                "View: Toggle Split View",
                "F8",
                PaletteAction::ToggleSplitView,
            ),
            cmd(
                "Compare: Diff Active Tab with File on Disk...",
                "",
                PaletteAction::CompareDiskFile,
            ),
            cmd(
                "Settings: Preferences...",
                "Ctrl+,",
                PaletteAction::OpenPreferences,
            ),
            cmd("View: Zoom In", "Ctrl++", PaletteAction::ZoomIn),
            cmd("View: Zoom Out", "Ctrl+-", PaletteAction::ZoomOut),
            cmd(
                "View: Reset Zoom (100%)",
                "Ctrl+0",
                PaletteAction::ZoomReset,
            ),
            cmd(
                "Document: Cycle Line Endings (CRLF/LF/CR)",
                "",
                PaletteAction::CycleEol,
            ),
            cmd("Document: Cycle Encoding", "", PaletteAction::CycleEncoding),
            cmd("Syntax: Auto-Detect", "", PaletteAction::SetAutoSyntax),
            cmd("Syntax: Plain Text", "", PaletteAction::SetPlainText),
            cmd(
                "Tools: Sort Lines (A–Z)",
                "",
                PaletteAction::Transform(TransformKind::SortLexAsc),
            ),
            cmd(
                "Tools: Sort Lines (Z–A)",
                "",
                PaletteAction::Transform(TransformKind::SortLexDesc),
            ),
            cmd(
                "Tools: Sort Lines (Case-Insensitive)",
                "",
                PaletteAction::Transform(TransformKind::SortCaseInsensitive),
            ),
            cmd(
                "Tools: Sort Lines (Numeric Asc)",
                "",
                PaletteAction::Transform(TransformKind::SortNumericAsc),
            ),
            cmd(
                "Tools: Sort Lines (Numeric Desc)",
                "",
                PaletteAction::Transform(TransformKind::SortNumericDesc),
            ),
            cmd(
                "Tools: Sort Lines (By Length)",
                "",
                PaletteAction::Transform(TransformKind::SortLengthAsc),
            ),
            cmd(
                "Tools: Sort Lines (Natural Asc)",
                "",
                PaletteAction::Transform(TransformKind::SortNaturalAsc),
            ),
            cmd(
                "Tools: Shuffle / Randomize Lines",
                "",
                PaletteAction::Transform(TransformKind::ShuffleLines),
            ),
            cmd(
                "Tools: Reverse Lines",
                "",
                PaletteAction::Transform(TransformKind::ReverseLines),
            ),
            cmd(
                "Tools: Deduplicate Lines",
                "",
                PaletteAction::Transform(TransformKind::DedupLines),
            ),
            cmd(
                "Tools: Remove Consecutive Duplicates",
                "",
                PaletteAction::Transform(TransformKind::DedupConsecutive),
            ),
            cmd(
                "Tools: Trim Whitespace",
                "",
                PaletteAction::Transform(TransformKind::TrimLines),
            ),
            cmd(
                "Tools: Remove Empty Lines",
                "",
                PaletteAction::Transform(TransformKind::RemoveEmptyLines),
            ),
            cmd(
                "Tools: EOL to Space",
                "",
                PaletteAction::Transform(TransformKind::EolToSpace),
            ),
            cmd(
                "Tools: Tabs to Spaces",
                "",
                PaletteAction::Transform(TransformKind::TabsToSpaces),
            ),
            cmd(
                "Tools: Leading Spaces to Tabs",
                "",
                PaletteAction::Transform(TransformKind::SpacesToTabs),
            ),
            cmd(
                "Tools: Base64 Encode",
                "",
                PaletteAction::Transform(TransformKind::Base64Encode),
            ),
            cmd(
                "Tools: Base64 Decode",
                "",
                PaletteAction::Transform(TransformKind::Base64Decode),
            ),
            cmd(
                "Tools: URL Encode",
                "",
                PaletteAction::Transform(TransformKind::UrlEncode),
            ),
            cmd(
                "Tools: URL Decode",
                "",
                PaletteAction::Transform(TransformKind::UrlDecode),
            ),
            cmd(
                "Tools: ASCII to Hex",
                "",
                PaletteAction::Transform(TransformKind::AsciiToHex),
            ),
            cmd(
                "Tools: Hex to ASCII",
                "",
                PaletteAction::Transform(TransformKind::HexToAscii),
            ),
            cmd(
                "Tools: JSON Pretty-Print",
                "",
                PaletteAction::Transform(TransformKind::JsonPretty),
            ),
            cmd(
                "Tools: JSON Minify",
                "",
                PaletteAction::Transform(TransformKind::JsonMinify),
            ),
            cmd(
                "Tools: XML Pretty-Print",
                "",
                PaletteAction::Transform(TransformKind::XmlPretty),
            ),
            cmd(
                "Tools: XML Minify",
                "",
                PaletteAction::Transform(TransformKind::XmlMinify),
            ),
            cmd(
                "Tools: Compute MD5 Hash",
                "",
                PaletteAction::Transform(TransformKind::HashMd5),
            ),
            cmd(
                "Tools: Compute SHA-1 Hash",
                "",
                PaletteAction::Transform(TransformKind::HashSha1),
            ),
            cmd(
                "Tools: Compute SHA-256 Hash",
                "",
                PaletteAction::Transform(TransformKind::HashSha256),
            ),
            cmd(
                "Tools: Compute SHA-512 Hash",
                "",
                PaletteAction::Transform(TransformKind::HashSha512),
            ),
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
            cmds.push(cmd(
                format!("Syntax: {lang}"),
                "",
                PaletteAction::SetLanguage(lang.to_owned()),
            ));
        }
        for (i, doc) in self.tabs.iter().enumerate() {
            cmds.push(cmd(
                format!("Tab: Switch to {}", doc.title()),
                "",
                PaletteAction::SwitchTab(i),
            ));
            if i != self.active_tab {
                cmds.push(cmd(
                    format!("Compare: Diff Active Tab with {}", doc.title()),
                    "",
                    PaletteAction::CompareTab(i),
                ));
            }
        }

        for t in self.theme_registry.all() {
            let tag = if t.id == self.active_theme_id {
                " [Active]"
            } else {
                ""
            };
            cmds.push(cmd(
                format!("Theme: {}{tag}", t.name),
                "",
                PaletteAction::SetTheme(t.id.clone()),
            ));
        }

        for path in &self.config.recent_files {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                cmds.push(cmd(
                    format!("Recent: {name}  ({})", path.display()),
                    "",
                    PaletteAction::OpenRecent(path.clone()),
                ));
            }
        }

        let q = self.palette_query.trim().to_lowercase();
        if q.is_empty() {
            return cmds;
        }
        let tokens: Vec<&str> = q.split_whitespace().collect();
        cmds.into_iter()
            .filter(|c| {
                let hay = c.label.to_lowercase();
                tokens.iter().all(|tok| hay.contains(tok))
            })
            .collect()
    }

    fn handle_editor_event(&mut self, ev: EditorEvent) -> Task<Message> {
        if self.macro_recording
            && !matches!(
                ev,
                EditorEvent::Focus
                    | EditorEvent::Zoom(_)
                    | EditorEvent::SetCursor { .. }
                    | EditorEvent::AddCursorAt(_)
                    | EditorEvent::SelectWordAt(_)
                    | EditorEvent::SelectLineAt(_)
                    | EditorEvent::SelectColumnBlock { .. }
                    | EditorEvent::ToggleFold(_)
                    | EditorEvent::ContextMenu { .. }
                    | EditorEvent::OpenUrl(_)
            )
        {
            self.recorded_macro.push(MacroAction::Editor(ev.clone()));
        }
        let tab_idx = self.focused_tab_idx();
        let auto_indent = self.config.auto_indent;
        let lang_prefix =
            comment_prefix_for(&self.tab_languages[tab_idx], self.tabs[tab_idx].path());
        let doc = &mut self.tabs[tab_idx];
        match ev {
            EditorEvent::Focus => {
                self.editor_focused = true;
            }
            EditorEvent::SetCursor { byte, extend } => {
                self.editor_focused = true;
                doc.set_cursor_byte(byte, extend);
            }
            EditorEvent::AddCursorAt(byte) => {
                self.editor_focused = true;
                doc.add_cursor_at(byte);
            }
            EditorEvent::AddCursorVertical { down } => {
                self.editor_focused = true;
                doc.add_cursor_vertical(down);
            }
            EditorEvent::AddNextOccurrence => {
                self.editor_focused = true;
                if !doc.add_next_occurrence() {
                    self.status_notice = Some(("No more matching occurrences".to_owned(), false));
                }
            }
            EditorEvent::ClearExtraCursors => {
                self.editor_focused = true;
                doc.clear_extra_cursors();
            }
            EditorEvent::SelectColumnBlock {
                start_line,
                start_col,
                end_line,
                end_col,
            } => {
                self.editor_focused = true;
                doc.select_column_block(start_line, start_col, end_line, end_col);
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
            EditorEvent::ToggleFold(line_idx) => {
                self.editor_focused = true;
                doc.toggle_fold(line_idx);
            }
            EditorEvent::ContextMenu { byte, position } => {
                self.editor_focused = true;
                let in_existing_sel = doc
                    .selection_range()
                    .is_some_and(|(a, b)| byte >= a && byte <= b);
                if !in_existing_sel {
                    doc.set_cursor_byte(byte, false);
                }
                let line_idx = doc.line_of_byte(byte);
                self.context_url = url_at_line_byte(doc, line_idx, byte);
                self.editor_context_pos = position;
                self.open_submenu = None;
                self.open_menu = Some(MenuKind::EditorContext);
            }
            EditorEvent::OpenUrl(url) => {
                platform::open_external(&url);
                self.status_notice = Some((format!("Opened {url}"), false));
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
                if doc.is_read_only() {
                    self.status_notice = Some(("Document is Read-Only".to_owned(), true));
                    return Task::none();
                }
                if self.auto_close_brackets && s.len() == 1 {
                    let ch = s.chars().next().unwrap_or_default();
                    if let Some(sel) = doc.selected_text()
                        && let Some(close) = matching_close_delim(ch)
                    {
                        doc.insert_text(&format!("{ch}{sel}{close}"));
                        self.after_doc_edit();
                        return Task::none();
                    }
                    let pos = doc.cursor_byte();
                    if is_closing_delim(ch) {
                        let next_byte = doc
                            .rope()
                            .byte_slice(pos..doc.byte_len().min(pos + 4))
                            .to_string();
                        if next_byte.starts_with(ch) {
                            doc.move_right(false);
                            return Task::none();
                        }
                    }
                    if let Some(close) = matching_close_delim(ch) {
                        doc.insert_text(&format!("{ch}{close}"));
                        doc.move_left(false);
                        self.after_doc_edit();
                        return Task::none();
                    }
                }
                doc.insert_text(&s);
                self.after_doc_edit();
            }
            EditorEvent::InsertNewline => {
                if auto_indent {
                    doc.insert_newline_auto_indent();
                } else {
                    doc.insert_text("\n");
                }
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
            EditorEvent::ToggleLineComment => {
                doc.toggle_line_comment(lang_prefix);
                self.after_doc_edit();
            }
            EditorEvent::GotoMatchingBrace => {
                if let Some(target) = doc.matching_brace_byte() {
                    doc.set_cursor_byte(target, false);
                } else {
                    self.status_notice = Some(("No matching brace under cursor".to_owned(), false));
                }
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
                    self.record_clipboard(&sel);
                    return clipboard::write(sel);
                }
            }
            EditorEvent::Cut => {
                if let Some(sel) = doc.selected_text() {
                    doc.backspace();
                    self.after_doc_edit();
                    self.record_clipboard(&sel);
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
        self.refresh_hex_cache();
        self.persist_session();
        if self.show_find && !self.find_query.is_empty() {
            self.refresh_matches();
        }
    }

    fn focused_tab_idx(&self) -> usize {
        if let Some(sec) = self.split_tab
            && self.secondary_focused
            && sec < self.tabs.len()
        {
            return sec;
        }
        self.active_tab.min(self.tabs.len().saturating_sub(1))
    }

    fn refresh_hex_cache(&mut self) {
        if self.hex_mode {
            let idx = self.focused_tab_idx();
            self.hex_bytes_cache = self.tabs[idx].to_bytes();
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
        self.config.font_size = self.font_size;
        self.persist_config();
    }

    fn view(&self) -> Element<'_, Message> {
        let active_theme = self.active_theme();
        let p = active_theme.palette;
        let syntax_theme = active_theme.syntax_theme.as_str();
        let focused_idx = self.focused_tab_idx();
        let active_doc = &self.tabs[focused_idx];
        let active_lang = &self.tab_languages[focused_idx];

        let mut main_col = column![];

        if !self.distraction_free {
            // 1. Custom Integrated Windows Title Bar (34 px)
            let menus = row![
                menu_btn("File", MenuKind::File, self.open_menu, p),
                menu_btn("Edit", MenuKind::Edit, self.open_menu, p),
                menu_btn("Search", MenuKind::Search, self.open_menu, p),
                menu_btn("View", MenuKind::View, self.open_menu, p),
                menu_btn("Tools", MenuKind::Tools, self.open_menu, p),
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

            let max_restore_icon = if self.is_maximized {
                ChromeIconKind::Restore
            } else {
                ChromeIconKind::Maximize
            };

            let title_quick_actions = row![
                button(
                    container(chrome_icon(
                        ChromeIconKind::Search,
                        if self.show_find {
                            p.accent_primary
                        } else {
                            p.text_secondary
                        },
                        13.0,
                        13.0,
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(26.0))
                .style(menu_trigger_style(p, self.show_find))
                .on_press(Message::OpenFindBar(false)),
                button(
                    container(chrome_icon(
                        ChromeIconKind::SplitPane,
                        if self.split_tab.is_some() {
                            p.accent_primary
                        } else {
                            p.text_secondary
                        },
                        13.0,
                        13.0,
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(26.0))
                .style(menu_trigger_style(p, self.split_tab.is_some()))
                .on_press(Message::ToggleSplitView),
                button(
                    container(chrome_icon(
                        ChromeIconKind::Command,
                        if self.show_palette {
                            p.accent_primary
                        } else {
                            p.text_secondary
                        },
                        13.0,
                        13.0,
                    ))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                )
                .padding(0)
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(26.0))
                .style(menu_trigger_style(p, self.show_palette))
                .on_press(Message::OpenCommandPalette),
            ]
            .spacing(2)
            .padding(Padding::from([0, 6]))
            .align_y(Alignment::Center);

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
                    container(chrome_icon(max_restore_icon, p.text_secondary, 12.0, 12.0,))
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
                    title_quick_actions,
                    window_controls,
                ]
                .align_y(Alignment::Center),
            )
            .height(metrics::TITLE_BAR_HEIGHT)
            .width(Length::Fill)
            .style(chrome_bar_style(p));

            // 2. Seamless Tab Strip (32 px)
            let mut tab_strip = row![].spacing(0).align_y(Alignment::End);
            for (idx, doc) in self.tabs.iter().enumerate() {
                let is_active = idx == self.active_tab;
                let is_split_secondary = !is_active && self.split_tab == Some(idx);

                let is_pinned = self.pinned_tabs.contains(doc.id());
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

                let pin_mark: Element<'_, Message> = if is_pinned {
                    container(container(space().width(5.0).height(5.0)).style(move |_| {
                        container::Style {
                            background: Some(iced::Background::Color(p.accent_primary)),
                            border: iced::Border {
                                radius: iced::border::Radius::from(1.0),
                                ..Default::default()
                            },
                            ..Default::default()
                        }
                    }))
                    .width(Length::Fixed(8.0))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center)
                    .into()
                } else {
                    space().width(0.0).into()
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
                .on_press(Message::RequestCloseTab(idx));

                let tab_btn = button(
                    row![
                        pin_mark,
                        text(doc.title()).size(metrics::UI_FONT_SIZE),
                        dirty_dot,
                        close_tab_btn,
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([0, 10])
                .height(Length::Fixed(if is_active || is_split_secondary {
                    metrics::TAB_BAR_HEIGHT - 2.0
                } else {
                    metrics::TAB_BAR_HEIGHT - 1.0
                }))
                .style(tab_button_style(p, is_active))
                .on_press(Message::SelectTab(idx));

                let cell: Element<'_, Message> = if is_active {
                    column![
                        container(space().width(Length::Fill).height(2.0))
                            .style(accent_rule_style(p)),
                        tab_btn,
                    ]
                    .into()
                } else if is_split_secondary {
                    column![
                        container(space().width(Length::Fill).height(2.0))
                            .style(muted_rule_style(p)),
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

                let cell_interactive: Element<'_, Message> = mouse_area(cell)
                    .on_press(Message::TabDragStart(idx))
                    .on_enter(Message::TabDragOver(idx))
                    .on_release(Message::TabDragEnd)
                    .on_middle_press(Message::RequestCloseTab(idx))
                    .on_right_press(Message::OpenTabMenu(idx))
                    .into();

                tab_strip = tab_strip.push(cell_interactive);
                if is_active {
                    tab_strip = tab_strip.push(
                        container(space().width(1.0).height(metrics::TAB_BAR_HEIGHT))
                            .style(divider_style(p)),
                    );
                } else {
                    tab_strip = tab_strip.push(column![
                        container(space().width(1.0).height(metrics::TAB_BAR_HEIGHT - 1.0))
                            .style(chrome_bar_style(p)),
                        container(space().width(1.0).height(1.0)).style(divider_style(p)),
                    ]);
                }
            }

            let new_tab_cell = column![
                mouse_area(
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
                )
                .on_press(Message::EmptyTabBarClick),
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

            main_col = main_col
                .push(title_bar)
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(tab_bar);
        }

        // 3. Optional Slim Find / Replace / Find-in-Files / Go-To-Line Strip
        if self.show_find {
            let match_badge = if self.find_query.is_empty() {
                "0 matches".to_owned()
            } else if let Some(idx) = self.active_match_idx {
                format!("{} / {}", idx + 1, self.matches.len())
            } else {
                format!("{} matches", self.matches.len())
            };

            let find_row = row![
                chrome_icon(ChromeIconKind::Search, p.text_muted, 14.0, 14.0),
                text_input("Find...", &self.find_query)
                    .id(self.find_input_id.clone())
                    .on_input(Message::FindQueryChanged)
                    .on_submit(if self.show_find_in_files {
                        Message::RunFindInFiles
                    } else {
                        Message::FindNext
                    })
                    .size(metrics::UI_FONT_SIZE)
                    .padding([4, 8])
                    .width(Length::Fixed(230.0))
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
                button(text("\\n").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, self.search_opts.extended))
                    .on_press(Message::ToggleExtendedSearch),
                button(
                    row![
                        chrome_icon(ChromeIconKind::ChevronUp, p.text_primary, 12.0, 12.0),
                        text("Prev").size(metrics::CAPTION_FONT_SIZE),
                    ]
                    .spacing(3)
                    .align_y(Alignment::Center),
                )
                .padding([4, 8])
                .style(subtle_button_style(p, false))
                .on_press(Message::FindPrev),
                button(
                    row![
                        chrome_icon(ChromeIconKind::ChevronDown, p.text_primary, 12.0, 12.0),
                        text("Next").size(metrics::CAPTION_FONT_SIZE),
                    ]
                    .spacing(3)
                    .align_y(Alignment::Center),
                )
                .padding([4, 8])
                .style(subtle_button_style(p, false))
                .on_press(Message::FindNext),
                button(text("Count").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::CountFindMatches),
                button(text("All Tabs").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::FindAllInOpenTabs),
                button(text("Mark All").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::MarkAllMatches),
                button(text("Clear Marks").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 8])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::ClearAllMarks),
                button(text("In Files").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, self.show_find_in_files))
                    .on_press(Message::OpenFindInFilesBar),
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
                        .width(Length::Fixed(230.0))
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
            if self.show_find_in_files {
                let files_row = row![
                    text_input("Directory...", &self.find_in_files_dir)
                        .on_input(Message::FindInFilesDirChanged)
                        .on_submit(Message::RunFindInFiles)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([4, 8])
                        .width(Length::Fixed(290.0))
                        .style(input_style(p)),
                    button(text("Browse...").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 9])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::BrowseFindInFilesDir),
                    text_input("Extensions (e.g. rs, toml)", &self.find_in_files_ext)
                        .on_input(Message::FindInFilesExtChanged)
                        .on_submit(Message::RunFindInFiles)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([4, 8])
                        .width(Length::Fixed(180.0))
                        .style(input_style(p)),
                    button(text("Search Files").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::RunFindInFiles),
                    text_input(
                        "Replace with (for Replace in Files)...",
                        &self.replace_query
                    )
                    .on_input(Message::ReplaceQueryChanged)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([4, 8])
                    .width(Length::Fixed(185.0))
                    .style(input_style(p)),
                    button(text("Replace in Files...").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::RequestReplaceInFiles),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                strip = strip.push(files_row);
            }

            main_col = main_col
                .push(
                    container(strip)
                        .padding([6, 12])
                        .width(Length::Fill)
                        .style(chrome_bar_style(p)),
                )
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        } else if self.show_incremental {
            let inc_row = row![
                text("Incremental search:")
                    .size(metrics::UI_FONT_SIZE)
                    .color(p.text_secondary),
                text_input("Type to jump...", &self.inc_query)
                    .id(self.inc_input_id.clone())
                    .on_input(Message::IncrementalQueryChanged)
                    .on_submit(Message::IncrementalStep(true))
                    .size(metrics::UI_FONT_SIZE)
                    .padding([4, 8])
                    .width(Length::Fixed(240.0))
                    .style(input_style(p)),
                button(text("Prev").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::IncrementalStep(false)),
                button(text("Next").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 9])
                    .style(subtle_button_style(p, true))
                    .on_press(Message::IncrementalStep(true)),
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
                    container(inc_row)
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

        // 3.5 External Disk Change Notification Banner
        if let Some(ext_idx) = self.external_change_tab.filter(|&i| i == focused_idx) {
            let fname = self.tabs[ext_idx].title();
            let notice_bar = container(
                row![
                    text(format!("'{fname}' was modified on disk outside Zpad."))
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.status_warning),
                    space().width(Length::Fill),
                    button(text("Reload from Disk").size(metrics::CAPTION_FONT_SIZE))
                        .padding([3, 10])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ReloadActiveTab),
                    button(text("Ignore").size(metrics::CAPTION_FONT_SIZE))
                        .padding([3, 10])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::IgnoreExternalChange),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([5, 12])
            .width(Length::Fill)
            .style(chrome_bar_style(p));
            main_col = main_col
                .push(notice_bar)
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)));
        }

        // 4. Primary Workspace: Side-by-Side Diff OR Hex Viewer OR Split View OR Single EditorView
        let canvas_focused = self.editor_focused
            && self.open_menu.is_none()
            && !self.show_palette
            && !self.show_find
            && !self.show_incremental
            && !self.show_goto
            && !self.show_settings
            && !self.show_summary
            && !self.show_shortcuts
            && !self.show_rename_modal
            && !self.show_column_editor
            && !self.show_macro_modal
            && self.confirm_close_tab.is_none()
            && self.confirm_recycle_tab.is_none()
            && self.pending_replace_files.is_none();
        if let Some(ref cmp) = self.compare_view {
            main_col = main_col.push(self.build_compare_view(cmp, p));
        } else if self.hex_mode {
            let hex_banner = container(
                row![
                    text(format!(
                        "HEX VIEWER — {} ({})",
                        active_doc.title(),
                        format_bytes(self.hex_bytes_cache.len())
                    ))
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(text("Back to Text Editor").size(metrics::CAPTION_FONT_SIZE))
                        .padding([2, 8])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ToggleHexView),
                ]
                .align_y(Alignment::Center),
            )
            .padding([5, 12])
            .width(Length::Fill)
            .style(chrome_bar_style(p));
            main_col = main_col
                .push(hex_banner)
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(HexView::new(&self.hex_bytes_cache, p, self.font_size));
        } else if let Some(sec_idx) = self.split_tab.filter(|&i| i < self.tabs.len()) {
            let primary_doc = &self.tabs[self.active_tab];
            let primary_lang = &self.tab_languages[self.active_tab];
            let sec_doc = &self.tabs[sec_idx];
            let sec_lang = &self.tab_languages[sec_idx];

            let primary_pane = self.build_split_pane(
                false,
                primary_doc,
                primary_lang,
                canvas_focused && !self.secondary_focused,
                syntax_theme,
                p,
            );
            let secondary_pane = self.build_split_pane(
                true,
                sec_doc,
                sec_lang,
                canvas_focused && self.secondary_focused,
                syntax_theme,
                p,
            );

            main_col = main_col.push(
                row![
                    primary_pane,
                    container(space().width(1.0).height(Length::Fill)).style(divider_style(p)),
                    secondary_pane,
                ]
                .width(Length::Fill)
                .height(Length::Fill),
            );
        } else {
            let marks = self
                .marked_ranges
                .get(active_doc.id())
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let smart_hi = compute_smart_highlights(active_doc);
            let editor_widget: Element<'_, Message> = EditorView::new(
                active_doc,
                p,
                syntax_theme,
                self.font_size,
                &self.config.font_family,
                self.config.tab_width,
                canvas_focused,
                self.word_wrap,
                self.show_whitespace,
                self.show_eol,
                self.show_indent_guides,
                active_lang,
                &self.highlight_cache,
                if self.show_find { &self.matches } else { &[] },
                self.active_match_idx,
                marks,
                smart_hi,
                Message::Editor,
            )
            .into();
            let mut workspace_row = row![editor_widget];
            if self.show_function_list {
                workspace_row = workspace_row
                    .push(
                        container(space().width(1.0).height(Length::Fill)).style(divider_style(p)),
                    )
                    .push(self.build_function_list_panel(active_doc, p));
            }
            if self.show_clipboard_panel {
                workspace_row = workspace_row
                    .push(
                        container(space().width(1.0).height(Length::Fill)).style(divider_style(p)),
                    )
                    .push(self.build_clipboard_panel(p));
            }
            if self.show_char_panel {
                workspace_row = workspace_row
                    .push(
                        container(space().width(1.0).height(Length::Fill)).style(divider_style(p)),
                    )
                    .push(self.build_character_panel(p));
            }
            if self.show_doc_map {
                workspace_row = workspace_row
                    .push(
                        container(space().width(1.0).height(Length::Fill)).style(divider_style(p)),
                    )
                    .push(self.build_doc_map_panel(active_doc, p));
            }
            main_col = main_col.push(workspace_row.width(Length::Fill).height(Length::Fill));
        }

        // 5. Optional Dockable Bottom "Search Results" Panel
        if self.show_results_panel {
            main_col = main_col
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(self.build_results_panel(p));
        }

        // 6. Rich Status Bar (24 px, hidden in distraction-free mode)
        if !self.distraction_free {
            let pos = active_doc.cursor_position();
            let sel_len = active_doc.selection_char_len();
            let total_lines = active_doc.line_count();
            let byte_label = format_bytes(active_doc.byte_len());
            let zoom_pct =
                ((self.font_size / metrics::DEFAULT_EDITOR_FONT_SIZE) * 100.0).round() as u32;
            let lang_label = active_lang.label(active_doc.path());
            let bm_count = active_doc.bookmark_count();

            let line_word = if total_lines == 1 { "line" } else { "lines" };
            let mut left_status = row![
                text(format!(
                    "Ln {}, Col {}   Sel {}",
                    pos.line, pos.column, sel_len
                ))
                .font(Font::MONOSPACE)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_secondary),
                text(format!("{total_lines} {line_word} · {byte_label}"))
                    .font(Font::MONOSPACE)
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_muted),
            ]
            .spacing(16)
            .align_y(Alignment::Center);

            if bm_count > 0 {
                left_status = left_status.push(
                    row![
                        chrome_icon(ChromeIconKind::Bookmark, p.accent_primary, 12.0, 12.0),
                        text(format!("Bookmarks: {bm_count}"))
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.accent_primary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                );
            }

            if active_doc.cursor_count() > 1 {
                left_status = left_status.push(
                    text(format!("{} cursors", active_doc.cursor_count()))
                        .font(Font::MONOSPACE)
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.accent_primary),
                );
            }

            if self.split_tab.is_some() {
                left_status = left_status.push(
                    button(
                        row![
                            chrome_icon(ChromeIconKind::SplitPane, p.accent_primary, 12.0, 12.0),
                            text("Split")
                                .font(Font::MONOSPACE)
                                .size(metrics::CAPTION_FONT_SIZE)
                                .color(p.accent_primary),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleSplitView),
                );
            }

            if self.hex_mode {
                left_status = left_status.push(
                    button(
                        row![
                            chrome_icon(ChromeIconKind::Hex, p.accent_primary, 12.0, 12.0),
                            text("HEX")
                                .font(Font::MONOSPACE)
                                .size(metrics::CAPTION_FONT_SIZE)
                                .color(p.accent_primary),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleHexView),
                );
            }

            if self.tail_monitoring {
                left_status = left_status.push(
                    text("TAIL")
                        .font(Font::MONOSPACE)
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.status_success),
                );
            }

            if self.macro_recording {
                left_status = left_status.push(
                    button(
                        text(format!("REC ● ({})", self.recorded_macro.len()))
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.status_error),
                    )
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleMacroRecording),
                );
            }

            if self.word_wrap {
                left_status = left_status.push(
                    button(
                        text("WRAP")
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.accent_primary),
                    )
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleWordWrap),
                );
            }

            if active_doc.is_read_only() {
                left_status = left_status.push(
                    button(
                        text("RO")
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.status_warning),
                    )
                    .padding([0, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleReadOnly),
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
                let fg = if is_err {
                    p.status_error
                } else {
                    p.status_success
                };
                left_status = left_status.push(
                    button(
                        row![
                            text(msg).size(metrics::CAPTION_FONT_SIZE).color(fg),
                            chrome_icon(ChromeIconKind::TabClose, fg, 11.0, 11.0),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .padding([0, 5])
                    .style(ghost_button_style(p))
                    .on_press(Message::DismissNotice),
                );
            }

            let right_status = row![
                button(
                    row![
                        chrome_icon(ChromeIconKind::Palette, p.text_secondary, 11.0, 11.0),
                        text(active_theme.name.as_str()).size(metrics::CAPTION_FONT_SIZE),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([1, 6])
                .style(ghost_button_style(p))
                .on_press(Message::ToggleMenu(MenuKind::Theme)),
                button(text(lang_label).size(metrics::CAPTION_FONT_SIZE))
                    .padding([1, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleMenu(MenuKind::Language)),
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

            main_col = main_col
                .push(container(space().width(Length::Fill).height(1.0)).style(divider_style(p)))
                .push(status_bar);
        }

        let rounded_frame = !self.is_maximized && !self.is_fullscreen;
        let framed_ui: Element<'_, Message> = container(main_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(window_frame_style(p, rounded_frame))
            .into();

        // 7. Non-intrusive edge resize handles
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

        if let Some(close_idx) = self.confirm_close_tab.filter(|&i| i < self.tabs.len()) {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CancelCloseTab);
            let card =
                mouse_area(self.build_confirm_close_modal(close_idx, p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if let Some(recycle_idx) = self.confirm_recycle_tab.filter(|&i| i < self.tabs.len())
        {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_recycle_modal(recycle_idx, p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if let Some(ref rep) = self.pending_replace_files {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_replace_files_modal(rep, p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_rename_modal {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_rename_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_macro_modal {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_macro_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_shortcuts {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_shortcut_mapper_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_settings {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_preferences_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_summary {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_summary_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if self.show_column_editor {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_column_editor_modal(p)).on_press(Message::Noop);
            let centered = container(card)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center);
            stack![framed_ui, resize_overlay, backdrop, centered].into()
        } else if let Some(menu_kind) = self.open_menu {
            let is_top_menu = matches!(
                menu_kind,
                MenuKind::File
                    | MenuKind::Edit
                    | MenuKind::Search
                    | MenuKind::View
                    | MenuKind::Tools
            );
            let backdrop: Element<'_, Message> = if is_top_menu {
                // Keep the 34 px title bar interactive so clicking or hovering directly across menus works in 1 action.
                column![
                    space().height(metrics::TITLE_BAR_HEIGHT),
                    mouse_area(space().width(Length::Fill).height(Length::Fill))
                        .on_press(Message::CloseMenu),
                ]
                .into()
            } else {
                mouse_area(space().width(Length::Fill).height(Length::Fill))
                    .on_press(Message::CloseMenu)
                    .into()
            };
            let popup = mouse_area(self.build_menu_popup(menu_kind, p)).on_press(Message::Noop);
            let positioned: Element<'_, Message> = match menu_kind {
                MenuKind::Theme => column![
                    space().height(Length::Fill),
                    row![space().width(Length::Fill), popup, space().width(240.0)],
                    space().height(metrics::STATUS_BAR_HEIGHT + 4.0),
                ]
                .into(),
                MenuKind::Language => column![
                    space().height(Length::Fill),
                    row![space().width(Length::Fill), popup, space().width(160.0)],
                    space().height(metrics::STATUS_BAR_HEIGHT + 4.0),
                ]
                .into(),
                MenuKind::TabContext => column![
                    space().height(metrics::TITLE_BAR_HEIGHT + metrics::TAB_BAR_HEIGHT),
                    row![
                        space().width(
                            (self.context_tab.unwrap_or(0) as f32 * 110.0 + 24.0).min(460.0)
                        ),
                        popup,
                    ],
                ]
                .into(),
                MenuKind::EditorContext => column![
                    space().height(
                        (self.editor_context_pos.y - 4.0).clamp(metrics::TITLE_BAR_HEIGHT, 420.0),
                    ),
                    row![
                        space().width((self.editor_context_pos.x - 4.0).clamp(12.0, 900.0),),
                        popup,
                    ],
                ]
                .into(),
                _ => {
                    let left_offset = match menu_kind {
                        MenuKind::File => 34.0,
                        MenuKind::Edit => 72.0,
                        MenuKind::Search => 112.0,
                        MenuKind::View => 170.0,
                        MenuKind::Tools => 214.0,
                        _ => 34.0,
                    };
                    column![
                        space().height(metrics::TITLE_BAR_HEIGHT - 1.0),
                        row![space().width(left_offset), popup],
                    ]
                    .into()
                }
            };
            stack![framed_ui, resize_overlay, backdrop, positioned].into()
        } else if self.show_autocomplete {
            let backdrop = mouse_area(space().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseOverlays);
            let card = mouse_area(self.build_autocomplete_card(p)).on_press(Message::Noop);
            let centered = column![
                space().height(metrics::TITLE_BAR_HEIGHT + 44.0),
                container(card)
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            ];
            stack![framed_ui, resize_overlay, backdrop, centered].into()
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
                        text(format!("{} : Ln {}", hit.label, hit.line_1based))
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.accent_primary)
                            .width(Length::Fixed(240.0)),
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
                text(format!("Compare:  {}", cmp.left_title))
                    .size(metrics::UI_FONT_SIZE)
                    .color(p.text_primary),
                chrome_icon(ChromeIconKind::Compare, p.accent_primary, 14.0, 14.0),
                text(cmp.right_title.as_str())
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

        let editor_font = resolve_editor_font(&self.config.font_family);
        let diff_seg_row =
            |segments: &'a [zpad_core::DiffSegment],
             fallback: &'a str,
             highlight_bg: iced::Color|
             -> Element<'a, Message> {
                if segments.is_empty() {
                    text(fallback)
                        .font(editor_font)
                        .size(metrics::DEFAULT_EDITOR_FONT_SIZE - 1.0)
                        .color(p.text_primary)
                        .into()
                } else {
                    let mut r = row![].spacing(0);
                    for seg in segments {
                        let t = text(seg.text.as_str())
                            .font(editor_font)
                            .size(metrics::DEFAULT_EDITOR_FONT_SIZE - 1.0)
                            .color(p.text_primary);
                        if seg.changed {
                            r = r.push(container(t).padding([0, 1]).style(move |_| {
                                container::Style {
                                    background: Some(iced::Background::Color(highlight_bg)),
                                    border: iced::Border {
                                        radius: iced::border::Radius::from(2.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                }
                            }));
                        } else {
                            r = r.push(t);
                        }
                    }
                    r.into()
                }
            };

        let left_seg_hi = iced::Color {
            a: (p.diff_removed_bg.a * 2.2).min(0.65),
            ..p.diff_removed_bg
        };
        let right_seg_hi = iced::Color {
            a: (p.diff_added_bg.a * 2.2).min(0.65),
            ..p.diff_added_bg
        };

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
                    diff_seg_row(&r.left_segments, &r.left_text, left_seg_hi),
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
                    diff_seg_row(&r.right_segments, &r.right_text, right_seg_hi),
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
        .width(Length::Fixed(520.0))
        .max_height(400.0)
        .style(menu_popup_style(p))
        .into()
    }

    fn build_menu_popup(&self, kind: MenuKind, p: ZpadPalette) -> Element<'_, Message> {
        let content: Element<'_, Message> = match kind {
            MenuKind::File => column![
                menu_item("New Tab", "Ctrl+N", Message::NewTab, p),
                menu_item("Open...", "Ctrl+O", Message::OpenFileDialog, p),
                menu_submenu_item(
                    format!("Open Recent ({})", self.config.recent_files.len()),
                    SubmenuKind::RecentFiles,
                    self.open_submenu,
                    p,
                ),
                menu_item("Reload from Disk", "Ctrl+R", Message::ReloadActiveTab, p),
                menu_sep(p),
                menu_item("Save", "Ctrl+S", Message::SaveActiveTab, p),
                menu_item("Save As...", "Ctrl+Alt+S", Message::SaveActiveTabAs, p),
                menu_item("Save a Copy As...", "", Message::SaveCopyAs, p),
                menu_item("Save All", "Ctrl+Shift+S", Message::SaveAllTabs, p),
                menu_item("Print...", "Ctrl+P", Message::PrintActiveDoc, p),
                menu_item("Export as HTML...", "", Message::ExportHtmlDoc, p),
                menu_item("Rename on Disk...", "", Message::OpenRenameFile, p),
                menu_item("Move to Recycle Bin...", "", Message::RequestRecycleBin, p),
                menu_item(
                    "Open Containing Folder",
                    "",
                    Message::OpenContainingFolder,
                    p
                ),
                menu_sep(p),
                menu_item(
                    "Close Tab",
                    "Ctrl+W",
                    Message::RequestCloseTab(self.focused_tab_idx()),
                    p
                ),
                menu_item("Close Other Tabs", "", Message::CloseOtherTabs, p),
                menu_item("Close All Tabs", "", Message::CloseAllTabs, p),
                menu_item(
                    "Reopen Closed Tab",
                    "Ctrl+Shift+T",
                    Message::ReopenClosedTab,
                    p
                ),
                menu_sep(p),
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
                    p
                ),
                menu_sep(p),
                menu_item(
                    "Duplicate Line",
                    "Ctrl+D",
                    Message::Editor(EditorEvent::DuplicateLine),
                    p
                ),
                menu_item(
                    "Delete Line",
                    "Ctrl+L",
                    Message::Editor(EditorEvent::DeleteLine),
                    p
                ),
                menu_item(
                    "Move Line Up",
                    "Ctrl+Shift+Up",
                    Message::Editor(EditorEvent::MoveLine { down: false }),
                    p
                ),
                menu_item(
                    "Move Line Down",
                    "Ctrl+Shift+Down",
                    Message::Editor(EditorEvent::MoveLine { down: true }),
                    p
                ),
                menu_item(
                    "Toggle Line Comment",
                    "Ctrl+Q",
                    Message::Editor(EditorEvent::ToggleLineComment),
                    p
                ),
                menu_item(
                    "Add Next Occurrence",
                    "Ctrl+Shift+D",
                    Message::Editor(EditorEvent::AddNextOccurrence),
                    p
                ),
                menu_item("Column Editor...", "Alt+C", Message::OpenColumnEditor, p),
                menu_item("Insert Date / Time", "F5", Message::InsertDateTime, p),
                menu_item(
                    "Auto-Complete Word",
                    "Ctrl+Space",
                    Message::OpenAutoComplete,
                    p
                ),
                menu_sep(p),
                menu_item(
                    "Join Lines",
                    "Ctrl+J",
                    Message::ApplyTransform(TransformKind::JoinLines),
                    p,
                ),
                menu_item(
                    "Split Lines",
                    "Ctrl+I",
                    Message::ApplyTransform(TransformKind::SplitLines),
                    p,
                ),
                menu_item_checkable(
                    "Read-Only Mode",
                    "",
                    self.tabs[self.focused_tab_idx()].is_read_only(),
                    Message::ToggleReadOnly,
                    p,
                ),
                menu_item_checkable(
                    if self.begin_select_anchor.is_some() {
                        "End Select (Complete Span)"
                    } else {
                        "Begin / End Select"
                    },
                    "",
                    self.begin_select_anchor.is_some(),
                    Message::BeginEndSelect,
                    p,
                ),
                menu_item_checkable(
                    "Clipboard History",
                    "",
                    self.show_clipboard_panel,
                    Message::ToggleClipboardHistory,
                    p,
                ),
                menu_item_checkable(
                    "Character Panel",
                    "",
                    self.show_char_panel,
                    Message::ToggleCharacterPanel,
                    p,
                ),
                menu_sep(p),
                menu_submenu_item(
                    "Convert Case",
                    SubmenuKind::ConvertCase,
                    self.open_submenu,
                    p,
                ),
                menu_submenu_item(
                    "Copy Path to Clipboard",
                    SubmenuKind::CopyPath,
                    self.open_submenu,
                    p,
                ),
                menu_sep(p),
                menu_item("Preferences...", "Ctrl+,", Message::TogglePreferences, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::Search => column![
                menu_item("Find...", "Ctrl+F", Message::OpenFindBar(false), p),
                menu_item("Replace...", "Ctrl+H", Message::OpenFindBar(true), p),
                menu_item(
                    "Incremental Search...",
                    "Ctrl+Alt+I",
                    Message::OpenIncrementalSearch,
                    p,
                ),
                menu_item(
                    "Find / Replace in Files...",
                    "Ctrl+Shift+F",
                    Message::OpenFindInFilesBar,
                    p
                ),
                menu_item("Find All in Open Tabs", "", Message::FindAllInOpenTabs, p),
                menu_item("Mark All Matches", "", Message::MarkAllMatches, p),
                menu_item("Clear All Token Marks", "", Message::ClearAllMarks, p),
                menu_sep(p),
                menu_item("Find Next", "F3", Message::FindNext, p),
                menu_item("Find Previous", "Shift+F3", Message::FindPrev, p),
                menu_item(
                    "Find Word at Cursor",
                    "Ctrl+F3",
                    Message::VolatileFind(true),
                    p
                ),
                menu_sep(p),
                menu_item("Go to Line...", "Ctrl+G", Message::OpenGoToLine, p),
                menu_item(
                    "Go to Matching Brace",
                    "Ctrl+B",
                    Message::Editor(EditorEvent::GotoMatchingBrace),
                    p
                ),
                menu_sep(p),
                menu_submenu_item("Bookmarks", SubmenuKind::Bookmarks, self.open_submenu, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::View => column![
                menu_item_checkable(
                    "Split View (Side-by-Side)",
                    "F8",
                    self.split_tab.is_some(),
                    Message::ToggleSplitView,
                    p,
                ),
                menu_item_checkable("Hex Viewer", "", self.hex_mode, Message::ToggleHexView, p,),
                menu_submenu_item(
                    "Syntax Language",
                    SubmenuKind::SyntaxLanguage,
                    self.open_submenu,
                    p,
                ),
                menu_submenu_item("Color Theme", SubmenuKind::ColorTheme, self.open_submenu, p,),
                menu_sep(p),
                menu_item_checkable(
                    "Word Wrap",
                    "Alt+W",
                    self.word_wrap,
                    Message::ToggleWordWrap,
                    p,
                ),
                menu_item_checkable(
                    "Document Map",
                    "",
                    self.show_doc_map,
                    Message::ToggleDocMap,
                    p,
                ),
                menu_item_checkable(
                    "Function List",
                    "",
                    self.show_function_list,
                    Message::ToggleFunctionList,
                    p,
                ),
                menu_submenu_item("Code Folding", SubmenuKind::Folding, self.open_submenu, p),
                menu_item_checkable(
                    "Show Indent Guides",
                    "",
                    self.show_indent_guides,
                    Message::ToggleIndentGuides,
                    p,
                ),
                menu_item_checkable(
                    "Show Whitespace",
                    "Alt+Z",
                    self.show_whitespace,
                    Message::ToggleWhitespace,
                    p,
                ),
                menu_item_checkable(
                    "Show End of Line",
                    "",
                    self.show_eol,
                    Message::ToggleEolSymbols,
                    p,
                ),
                menu_item_checkable(
                    "Always on Top",
                    "",
                    self.always_on_top,
                    Message::ToggleAlwaysOnTop,
                    p,
                ),
                menu_item_checkable(
                    "Monitoring (Tail -f)",
                    "",
                    self.tail_monitoring,
                    Message::ToggleTailMonitoring,
                    p,
                ),
                menu_sep(p),
                menu_item_checkable(
                    "Full Screen",
                    "F11",
                    self.is_fullscreen,
                    Message::ToggleFullscreen,
                    p,
                ),
                menu_item_checkable(
                    "Distraction-Free",
                    "F12",
                    self.distraction_free,
                    Message::ToggleDistractionFree,
                    p,
                ),
                menu_sep(p),
                menu_item("Zoom In", "Ctrl++", Message::ZoomStep(1), p),
                menu_item("Zoom Out", "Ctrl+-", Message::ZoomStep(-1), p),
                menu_item("Restore Default Zoom", "Ctrl+0", Message::ZoomStep(0), p),
                menu_sep(p),
                menu_item("Document Summary...", "", Message::ShowSummary, p),
                menu_item("Shortcut Mapper...", "", Message::OpenShortcutMapper, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::Tools => column![
                menu_submenu_item("Macro", SubmenuKind::Macro, self.open_submenu, p),
                menu_sep(p),
                menu_submenu_item("Sort Lines", SubmenuKind::SortLines, self.open_submenu, p),
                menu_submenu_item(
                    "Line & Whitespace Cleanup",
                    SubmenuKind::LineCleanup,
                    self.open_submenu,
                    p,
                ),
                menu_sep(p),
                menu_submenu_item(
                    "Encode / Decode",
                    SubmenuKind::EncodeDecode,
                    self.open_submenu,
                    p,
                ),
                menu_submenu_item(
                    "Format (JSON / XML)",
                    SubmenuKind::Format,
                    self.open_submenu,
                    p
                ),
                menu_submenu_item(
                    "Hash Digests (Copy)",
                    SubmenuKind::Hashes,
                    self.open_submenu,
                    p,
                ),
                menu_sep(p),
                menu_submenu_item("Compare", SubmenuKind::Compare, self.open_submenu, p),
            ]
            .spacing(2)
            .into(),
            MenuKind::Theme => self.build_submenu_content(SubmenuKind::ColorTheme, p),
            MenuKind::Language => self.build_submenu_content(SubmenuKind::SyntaxLanguage, p),
            MenuKind::TabContext => {
                let idx = self
                    .context_tab
                    .unwrap_or(self.active_tab)
                    .min(self.tabs.len() - 1);
                let mut col = column![
                    menu_item(
                        if self.is_tab_pinned(idx) {
                            "Unpin Tab"
                        } else {
                            "Pin Tab"
                        },
                        "",
                        Message::TogglePinTab(idx),
                        p,
                    ),
                    menu_sep(p),
                    menu_item("Close Tab", "Ctrl+W", Message::RequestCloseTab(idx), p),
                    menu_item("Close Others", "", Message::CloseOtherTabs, p),
                    menu_item(
                        "Close Tabs to the Right",
                        "",
                        Message::CloseTabsToRight(idx),
                        p
                    ),
                    menu_item(
                        "Close Tabs to the Left",
                        "",
                        Message::CloseTabsToLeft(idx),
                        p
                    ),
                    menu_sep(p),
                    menu_item("Open in Split Pane", "F8", Message::MoveTabToSplit(idx), p),
                ]
                .spacing(2);
                if self.tabs[idx].path().is_some() {
                    col = col
                        .push(menu_sep(p))
                        .push(menu_item(
                            "Rename on Disk...",
                            "",
                            Message::OpenRenameFile,
                            p,
                        ))
                        .push(menu_item(
                            "Copy Full File Path",
                            "",
                            Message::CopyPathInfo(0),
                            p,
                        ))
                        .push(menu_item(
                            "Open Containing Folder",
                            "",
                            Message::OpenContainingFolder,
                            p,
                        ));
                }
                col.into()
            }
            MenuKind::EditorContext => {
                let doc = &self.tabs[self.focused_tab_idx()];
                let mut col = column![].spacing(2);
                if let Some(ref url) = self.context_url {
                    col = col
                        .push(menu_item(
                            "Open URL in Browser",
                            "Ctrl+Click",
                            Message::Editor(EditorEvent::OpenUrl(url.clone())),
                            p,
                        ))
                        .push(menu_sep(p));
                }
                col = col
                    .push(menu_item(
                        "Undo",
                        "Ctrl+Z",
                        Message::Editor(EditorEvent::Undo),
                        p,
                    ))
                    .push(menu_item(
                        "Redo",
                        "Ctrl+Y",
                        Message::Editor(EditorEvent::Redo),
                        p,
                    ))
                    .push(menu_sep(p))
                    .push(menu_item(
                        "Cut",
                        "Ctrl+X",
                        Message::Editor(EditorEvent::Cut),
                        p,
                    ))
                    .push(menu_item(
                        "Copy",
                        "Ctrl+C",
                        Message::Editor(EditorEvent::Copy),
                        p,
                    ))
                    .push(menu_item("Paste", "Ctrl+V", Message::TriggerMenuPaste, p))
                    .push(menu_item(
                        "Delete",
                        "Del",
                        Message::Editor(EditorEvent::Delete { word: false }),
                        p,
                    ))
                    .push(menu_item(
                        "Select All",
                        "Ctrl+A",
                        Message::Editor(EditorEvent::SelectAll),
                        p,
                    ))
                    .push(menu_sep(p))
                    .push(menu_item(
                        "UPPERCASE",
                        "",
                        Message::ApplyTransform(TransformKind::CaseUpper),
                        p,
                    ))
                    .push(menu_item(
                        "lowercase",
                        "",
                        Message::ApplyTransform(TransformKind::CaseLower),
                        p,
                    ))
                    .push(menu_item(
                        "Toggle Line Comment",
                        "Ctrl+Q",
                        Message::Editor(EditorEvent::ToggleLineComment),
                        p,
                    ))
                    .push(menu_item(
                        "Toggle Bookmark",
                        "Ctrl+F2",
                        Message::ToggleBookmark,
                        p,
                    ))
                    .push(menu_item(
                        if self.begin_select_anchor.is_some() {
                            "End Select"
                        } else {
                            "Begin Select"
                        },
                        "",
                        Message::BeginEndSelect,
                        p,
                    ))
                    .push(menu_sep(p))
                    .push(menu_item(
                        "Base64 Encode",
                        "",
                        Message::ApplyTransform(TransformKind::Base64Encode),
                        p,
                    ))
                    .push(menu_item(
                        "Base64 Decode",
                        "",
                        Message::ApplyTransform(TransformKind::Base64Decode),
                        p,
                    ));
                if doc.path().is_some() {
                    col = col.push(menu_sep(p)).push(menu_item(
                        "Copy Full File Path",
                        "",
                        Message::CopyPathInfo(0),
                        p,
                    ));
                }
                col.into()
            }
        };

        let main_card = container(scrollable(content))
            .padding(6)
            .width(Length::Fixed(260.0))
            .max_height(560.0)
            .style(menu_popup_style(p));

        if let Some(sub) = self.open_submenu {
            let sub_card = container(scrollable(self.build_submenu_content(sub, p)))
                .padding(6)
                .width(Length::Fixed(255.0))
                .max_height(520.0)
                .style(menu_popup_style(p));
            row![main_card, sub_card]
                .spacing(4)
                .align_y(Alignment::Start)
                .into()
        } else {
            main_card.into()
        }
    }

    fn build_submenu_content(&self, sub: SubmenuKind, p: ZpadPalette) -> Element<'_, Message> {
        match sub {
            SubmenuKind::RecentFiles => {
                let mut col = column![menu_header("RECENT FILES", p)].spacing(2);
                if self.config.recent_files.is_empty() {
                    col = col.push(
                        container(
                            text("No recent files yet")
                                .size(metrics::CAPTION_FONT_SIZE)
                                .color(p.text_muted),
                        )
                        .padding([6, 10]),
                    );
                } else {
                    for path in &self.config.recent_files {
                        let fname = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        col = col.push(menu_item(
                            fname,
                            "",
                            Message::OpenRecentPath(path.clone()),
                            p,
                        ));
                    }
                    col = col.push(menu_sep(p)).push(menu_item(
                        "Clear Recent Files",
                        "",
                        Message::ClearRecentFiles,
                        p,
                    ));
                }
                col.into()
            }
            SubmenuKind::ConvertCase => column![
                menu_header("CONVERT CASE", p),
                menu_item(
                    "UPPERCASE",
                    "",
                    Message::ApplyTransform(TransformKind::CaseUpper),
                    p
                ),
                menu_item(
                    "lowercase",
                    "",
                    Message::ApplyTransform(TransformKind::CaseLower),
                    p
                ),
                menu_item(
                    "Title Case",
                    "",
                    Message::ApplyTransform(TransformKind::CaseTitle),
                    p
                ),
                menu_item(
                    "Sentence case",
                    "",
                    Message::ApplyTransform(TransformKind::CaseSentence),
                    p
                ),
                menu_item(
                    "iNVERT cASE",
                    "",
                    Message::ApplyTransform(TransformKind::CaseInvert),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::CopyPath => column![
                menu_header("COPY PATH", p),
                menu_item("Copy Full File Path", "", Message::CopyPathInfo(0), p),
                menu_item("Copy File Name", "", Message::CopyPathInfo(1), p),
                menu_item("Copy Directory Path", "", Message::CopyPathInfo(2), p),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::Bookmarks => column![
                menu_header("BOOKMARKS", p),
                menu_item("Toggle Bookmark", "Ctrl+F2", Message::ToggleBookmark, p),
                menu_item("Next Bookmark", "F2", Message::JumpBookmark(true), p),
                menu_item(
                    "Previous Bookmark",
                    "Shift+F2",
                    Message::JumpBookmark(false),
                    p
                ),
                menu_sep(p),
                menu_item("Copy Bookmarked Lines", "", Message::CopyBookmarkedLines, p),
                menu_item("Cut Bookmarked Lines", "", Message::CutBookmarkedLines, p),
                menu_item(
                    "Delete Bookmarked Lines",
                    "",
                    Message::DeleteBookmarkedLines,
                    p
                ),
                menu_item(
                    "Keep Only Bookmarked Lines",
                    "",
                    Message::KeepOnlyBookmarkedLines,
                    p
                ),
                menu_item("Inverse Bookmarks", "", Message::InverseBookmarks, p),
                menu_item("Clear All Bookmarks", "", Message::ClearBookmarks, p),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::ColorTheme => {
                let mut col = column![menu_header("COLOR THEME", p)].spacing(2);
                for theme in self.theme_registry.all() {
                    let is_active = theme.id == self.active_theme_id;
                    let check_slot: Element<'_, Message> = if is_active {
                        chrome_icon(ChromeIconKind::Check, p.accent_primary, 13.0, 13.0)
                    } else {
                        space().width(13.0).height(13.0).into()
                    };
                    let tp = theme.palette;
                    let swatch_pair = row![
                        container(space().width(10.0).height(10.0))
                            .style(swatch_style(tp.bg_canvas, tp.border_subtle)),
                        container(space().width(10.0).height(10.0))
                            .style(swatch_style(tp.accent_primary, tp.border_subtle)),
                    ]
                    .spacing(3)
                    .align_y(Alignment::Center);
                    let suffix = if theme.is_custom { "custom" } else { "" };

                    col = col.push(
                        button(
                            row![
                                check_slot,
                                swatch_pair,
                                text(theme.name.as_str()).size(metrics::UI_FONT_SIZE),
                                space().width(Length::Fill),
                                text(suffix)
                                    .size(metrics::CAPTION_FONT_SIZE)
                                    .color(p.text_muted),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .padding([5, 10])
                        .width(Length::Fill)
                        .style(menu_item_style(p))
                        .on_press(Message::SetTheme(theme.id.clone())),
                    );
                }
                col = col.push(menu_sep(p)).push(
                    container(
                        text("Custom: Zpad/themes/*.json")
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_muted),
                    )
                    .padding([4, 10]),
                );
                col.into()
            }
            SubmenuKind::SyntaxLanguage => {
                let cur_idx = self.focused_tab_idx();
                let cur_lang = &self.tab_languages[cur_idx];
                let mut col = column![
                    menu_header("SYNTAX HIGHLIGHTING", p),
                    menu_item_checkable(
                        "Auto-Detect",
                        "",
                        *cur_lang == SyntaxLanguage::Auto,
                        Message::SetLanguage(SyntaxLanguage::Auto),
                        p,
                    ),
                    menu_item_checkable(
                        "Plain Text",
                        "",
                        *cur_lang == SyntaxLanguage::PlainText,
                        Message::SetLanguage(SyntaxLanguage::PlainText),
                        p,
                    ),
                    menu_sep(p),
                ]
                .spacing(2);

                let curated = [
                    "Rust",
                    "Python",
                    "JavaScript",
                    "TypeScript",
                    "JSON",
                    "Markdown",
                    "HTML",
                    "CSS",
                    "XML",
                    "SQL",
                    "YAML",
                    "TOML",
                    "Bourne Again Shell (bash)",
                    "C",
                    "C++",
                    "Go",
                    "Java",
                ];
                let all_langs = available_languages();
                for name in curated {
                    if all_langs.iter().any(|l| l == name) {
                        let checked = *cur_lang == SyntaxLanguage::Named(name.to_owned());
                        col = col.push(menu_item_checkable(
                            name,
                            "",
                            checked,
                            Message::SetLanguage(SyntaxLanguage::Named(name.to_owned())),
                            p,
                        ));
                    }
                }
                col.into()
            }
            SubmenuKind::SortLines => column![
                menu_header("SORT & ORDER", p),
                menu_item(
                    "Sort A–Z",
                    "",
                    Message::ApplyTransform(TransformKind::SortLexAsc),
                    p
                ),
                menu_item(
                    "Sort Z–A",
                    "",
                    Message::ApplyTransform(TransformKind::SortLexDesc),
                    p
                ),
                menu_item(
                    "Sort Case-Insensitive",
                    "",
                    Message::ApplyTransform(TransformKind::SortCaseInsensitive),
                    p
                ),
                menu_item(
                    "Sort Natural (1, 2, 10)",
                    "",
                    Message::ApplyTransform(TransformKind::SortNaturalAsc),
                    p
                ),
                menu_item(
                    "Sort Numeric Asc",
                    "",
                    Message::ApplyTransform(TransformKind::SortNumericAsc),
                    p
                ),
                menu_item(
                    "Sort Numeric Desc",
                    "",
                    Message::ApplyTransform(TransformKind::SortNumericDesc),
                    p
                ),
                menu_item(
                    "Sort by Line Length",
                    "",
                    Message::ApplyTransform(TransformKind::SortLengthAsc),
                    p
                ),
                menu_sep(p),
                menu_item(
                    "Reverse Line Order",
                    "",
                    Message::ApplyTransform(TransformKind::ReverseLines),
                    p
                ),
                menu_item(
                    "Shuffle / Randomize Lines",
                    "",
                    Message::ApplyTransform(TransformKind::ShuffleLines),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::LineCleanup => column![
                menu_header("CLEANUP & WHITESPACE", p),
                menu_item(
                    "Trim Line Whitespace",
                    "",
                    Message::ApplyTransform(TransformKind::TrimLines),
                    p
                ),
                menu_item(
                    "Remove Empty Lines",
                    "",
                    Message::ApplyTransform(TransformKind::RemoveEmptyLines),
                    p
                ),
                menu_item(
                    "Deduplicate Lines",
                    "",
                    Message::ApplyTransform(TransformKind::DedupLines),
                    p
                ),
                menu_item(
                    "Remove Consecutive Duplicates",
                    "",
                    Message::ApplyTransform(TransformKind::DedupConsecutive),
                    p
                ),
                menu_sep(p),
                menu_item(
                    "Join Lines (EOL → Space)",
                    "",
                    Message::ApplyTransform(TransformKind::EolToSpace),
                    p
                ),
                menu_item(
                    "Tabs → Spaces",
                    "",
                    Message::ApplyTransform(TransformKind::TabsToSpaces),
                    p
                ),
                menu_item(
                    "Leading Spaces → Tabs",
                    "",
                    Message::ApplyTransform(TransformKind::SpacesToTabs),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::EncodeDecode => column![
                menu_header("ENCODE / DECODE", p),
                menu_item(
                    "Base64 Encode",
                    "",
                    Message::ApplyTransform(TransformKind::Base64Encode),
                    p
                ),
                menu_item(
                    "Base64 Decode",
                    "",
                    Message::ApplyTransform(TransformKind::Base64Decode),
                    p
                ),
                menu_sep(p),
                menu_item(
                    "URL Encode",
                    "",
                    Message::ApplyTransform(TransformKind::UrlEncode),
                    p
                ),
                menu_item(
                    "URL Decode",
                    "",
                    Message::ApplyTransform(TransformKind::UrlDecode),
                    p
                ),
                menu_sep(p),
                menu_item(
                    "ASCII → Hex",
                    "",
                    Message::ApplyTransform(TransformKind::AsciiToHex),
                    p
                ),
                menu_item(
                    "Hex → ASCII",
                    "",
                    Message::ApplyTransform(TransformKind::HexToAscii),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::Format => column![
                menu_header("FORMAT", p),
                menu_item(
                    "JSON Pretty-Print",
                    "",
                    Message::ApplyTransform(TransformKind::JsonPretty),
                    p
                ),
                menu_item(
                    "JSON Minify",
                    "",
                    Message::ApplyTransform(TransformKind::JsonMinify),
                    p
                ),
                menu_sep(p),
                menu_item(
                    "XML Pretty-Print",
                    "",
                    Message::ApplyTransform(TransformKind::XmlPretty),
                    p
                ),
                menu_item(
                    "XML Minify",
                    "",
                    Message::ApplyTransform(TransformKind::XmlMinify),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::Hashes => column![
                menu_header("COPY DIGEST TO CLIPBOARD", p),
                menu_item(
                    "MD5",
                    "",
                    Message::ApplyTransform(TransformKind::HashMd5),
                    p
                ),
                menu_item(
                    "SHA-1",
                    "",
                    Message::ApplyTransform(TransformKind::HashSha1),
                    p
                ),
                menu_item(
                    "SHA-256",
                    "",
                    Message::ApplyTransform(TransformKind::HashSha256),
                    p
                ),
                menu_item(
                    "SHA-512",
                    "",
                    Message::ApplyTransform(TransformKind::HashSha512),
                    p
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::Compare => {
                let mut col = column![
                    menu_header("COMPARE / DIFF", p),
                    menu_item(
                        "Compare with File on Disk...",
                        "",
                        Message::CompareWithDiskFile,
                        p,
                    ),
                ]
                .spacing(2);
                if self.tabs.len() > 1 {
                    col = col.push(menu_sep(p)).push(menu_header("OPEN TABS", p));
                    for (idx, doc) in self.tabs.iter().enumerate() {
                        if idx != self.active_tab {
                            col = col.push(menu_item(
                                format!("Diff with {}", doc.title()),
                                "",
                                Message::StartCompareWith(idx),
                                p,
                            ));
                        }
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
                col.into()
            }
            SubmenuKind::Macro => column![
                menu_header("MACRO", p),
                menu_item(
                    if self.macro_recording {
                        "Stop Recording"
                    } else {
                        "Start Recording"
                    },
                    "Ctrl+Shift+R",
                    Message::ToggleMacroRecording,
                    p,
                ),
                menu_item("Playback", "F6", Message::PlayMacroOnce, p),
                menu_item(
                    "Run a Macro Multiple Times...",
                    "Shift+F6",
                    Message::OpenRunMacroModal,
                    p,
                ),
            ]
            .spacing(2)
            .into(),
            SubmenuKind::Folding => column![
                menu_header("CODE FOLDING", p),
                menu_item(
                    "Toggle Fold at Cursor",
                    "Ctrl+Alt+F",
                    Message::ToggleFoldAtCursor,
                    p,
                ),
                menu_item("Fold All Blocks", "", Message::FoldAll, p),
                menu_item("Unfold All Blocks", "", Message::UnfoldAll, p),
            ]
            .spacing(2)
            .into(),
        }
    }

    fn create_new_tab(&mut self) {
        let id = fresh_tab_id(self.next_untitled_num);
        let title = format!("Untitled {}", self.next_untitled_num);
        self.next_untitled_num += 1;
        let mut doc = Document::new_untitled(id, title);
        doc.set_line_ending(self.config.default_line_ending);
        self.tabs.push(doc);
        self.tab_languages.push(SyntaxLanguage::Auto);
        self.active_tab = self.tabs.len() - 1;
        self.tail_monitoring = false;
        self.editor_focused = true;
        self.persist_session();
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(idx);
        let lang = self.tab_languages.remove(idx);
        if removed.byte_len() > 0 || removed.path().is_some() {
            self.closed_tabs.push(ClosedTabSnapshot {
                title: removed.title().to_owned(),
                path: removed.path().map(PathBuf::from),
                text_lf: removed.text(),
                encoding: removed.encoding(),
                line_ending: removed.line_ending(),
                cursor_byte: removed.cursor_byte(),
                language: lang,
            });
            if self.closed_tabs.len() > 20 {
                self.closed_tabs.remove(0);
            }
        }
        self.tail_monitoring = false;
        if self.tabs.is_empty() {
            let id = fresh_tab_id(self.next_untitled_num);
            let title = format!("Untitled {}", self.next_untitled_num);
            self.next_untitled_num += 1;
            self.tabs.push(Document::new_untitled(id, title));
            self.tab_languages.push(SyntaxLanguage::Auto);
            self.active_tab = 0;
            self.split_tab = None;
            self.secondary_focused = false;
        } else {
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            } else if self.active_tab > idx {
                self.active_tab -= 1;
            }
            if let Some(sec) = self.split_tab {
                if sec == idx {
                    self.split_tab = None;
                    self.secondary_focused = false;
                } else if sec > idx {
                    self.split_tab = Some(sec - 1);
                }
            }
        }
        self.refresh_hex_cache();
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
            self.tail_monitoring = false;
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
                self.tail_monitoring = false;
                self.editor_focused = true;
                self.refresh_hex_cache();
                self.config.record_recent_file(&path);
                self.persist_config();
                self.status_notice = Some((format!("Opened {}", path.display()), false));
                self.persist_session();
            }
            Err(err) => {
                self.status_notice = Some((format!("Open failed: {err}"), true));
            }
        }
    }

    fn save_active(&mut self, force_save_as: bool) {
        let idx = self.focused_tab_idx();
        let _ = self.save_tab_at(idx, force_save_as);
    }

    fn save_tab_at(&mut self, idx: usize, force_save_as: bool) -> bool {
        let doc = &mut self.tabs[idx];
        let target = if force_save_as || doc.path().is_none() {
            rfd::FileDialog::new()
                .set_file_name(doc.title())
                .save_file()
        } else {
            doc.path().map(PathBuf::from)
        };
        let Some(path) = target else {
            return false;
        };
        match doc.save_to_path(&path) {
            Ok(()) => {
                self.status_notice = Some((format!("Saved {}", doc.title()), false));
                self.config.record_recent_file(&path);
                self.persist_config();
                self.persist_session();
                true
            }
            Err(err) => {
                self.status_notice = Some((format!("Save failed: {err}"), true));
                false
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
                self.config.record_recent_file(&path);
                saved_count += 1;
            }
        }
        self.persist_config();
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
                        all_hits.push(SearchResultHit {
                            tab_idx: Some(tab_idx),
                            path: None,
                            label: doc.title().to_owned(),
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

    fn run_find_in_files(&mut self) {
        if self.find_query.is_empty() {
            self.status_notice = Some(("Enter a search query first".to_owned(), true));
            return;
        }
        let dir = PathBuf::from(&self.find_in_files_dir);
        let ext = if self.find_in_files_ext.trim().is_empty() {
            None
        } else {
            Some(self.find_in_files_ext.as_str())
        };
        match find_in_files(&dir, &self.find_query, ext, &self.search_opts, 500) {
            Ok(hits) => {
                self.search_results = hits
                    .into_iter()
                    .map(|h| {
                        let label = h
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| h.path.display().to_string());
                        SearchResultHit {
                            tab_idx: None,
                            path: Some(h.path),
                            label,
                            line_1based: h.line_1based,
                            start_byte: h.start_byte,
                            end_byte: h.end_byte,
                            preview: h.preview,
                        }
                    })
                    .collect();
                self.show_results_panel = true;
            }
            Err(err) => {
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
        let rep = if self.search_opts.extended && !self.search_opts.regex {
            decode_extended_escapes(&self.replace_query)
        } else {
            self.replace_query.clone()
        };
        let doc = &mut self.tabs[self.active_tab];
        doc.set_selection(m.start, m.end);
        doc.insert_text(&rep);
        self.persist_session();
        self.refresh_matches();
        self.jump_match(true);
    }

    fn replace_all_matches(&mut self) {
        if self.find_query.is_empty() {
            return;
        }
        let rep = if self.search_opts.extended && !self.search_opts.regex {
            decode_extended_escapes(&self.replace_query)
        } else {
            self.replace_query.clone()
        };
        let doc = &mut self.tabs[self.active_tab];
        match doc.replace_all(&self.find_query, &rep, &self.search_opts) {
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

    fn build_split_pane<'a>(
        &'a self,
        is_secondary: bool,
        doc: &'a Document,
        lang: &'a SyntaxLanguage,
        focused: bool,
        syntax_theme: &'a str,
        p: ZpadPalette,
    ) -> Element<'a, Message> {
        let top_rule: Element<'a, Message> = if focused {
            container(space().width(Length::Fill).height(2.0))
                .style(accent_rule_style(p))
                .into()
        } else {
            container(space().width(Length::Fill).height(1.0))
                .style(divider_style(p))
                .into()
        };

        let header = container(
            button(
                row![
                    text(doc.title())
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(if focused {
                            p.text_primary
                        } else {
                            p.text_muted
                        }),
                    space().width(Length::Fill),
                    text(if is_secondary { "View 2" } else { "View 1" })
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(if focused {
                            p.accent_primary
                        } else {
                            p.text_muted
                        }),
                ]
                .align_y(Alignment::Center),
            )
            .padding([3, 10])
            .width(Length::Fill)
            .style(ghost_button_style(p))
            .on_press(Message::FocusSplitPane(is_secondary)),
        )
        .width(Length::Fill)
        .style(chrome_bar_style(p));

        let marks = self
            .marked_ranges
            .get(doc.id())
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let smart_hi = compute_smart_highlights(doc);
        let editor: Element<'a, Message> = EditorView::new(
            doc,
            p,
            syntax_theme,
            self.font_size,
            &self.config.font_family,
            self.config.tab_width,
            focused,
            self.word_wrap,
            self.show_whitespace,
            self.show_eol,
            self.show_indent_guides,
            lang,
            &self.highlight_cache,
            if self.show_find { &self.matches } else { &[] },
            self.active_match_idx,
            marks,
            smart_hi,
            move |ev| Message::SplitPaneEditor(is_secondary, ev),
        )
        .into();

        column![top_rule, header, editor]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn build_confirm_close_modal<'a>(&'a self, idx: usize, p: ZpadPalette) -> Element<'a, Message> {
        let title = self.tabs[idx].title();
        container(
            column![
                text(format!("Save changes to \"{title}\"?"))
                    .size(metrics::UI_FONT_SIZE + 1.0)
                    .color(p.text_primary),
                text("Your edits to this file on disk have not been saved yet.")
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CancelCloseTab),
                    button(text("Don't Save").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ConfirmCloseDiscard(idx)),
                    button(text("Save").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ConfirmCloseSave(idx)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(400.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_preferences_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        let mut theme_chips = row![].spacing(6).align_y(Alignment::Center);
        for t in self.theme_registry.all() {
            let active = t.id == self.active_theme_id;
            let tp = t.palette;
            theme_chips = theme_chips.push(
                button(
                    row![
                        container(space().width(10.0).height(10.0))
                            .style(swatch_style(tp.bg_canvas, tp.border_subtle)),
                        container(space().width(10.0).height(10.0))
                            .style(swatch_style(tp.accent_primary, tp.border_subtle)),
                        text(t.name.as_str()).size(metrics::CAPTION_FONT_SIZE),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([4, 8])
                .style(subtle_button_style(p, active))
                .on_press(Message::SetTheme(t.id.clone())),
            );
        }

        container(
            column![
                row![
                    text("Preferences")
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0
                    ),)
                    .padding([4, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                row![
                    text("Editor Font Size")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(text("−").size(metrics::UI_FONT_SIZE))
                        .padding([3, 10])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ZoomStep(-1)),
                    text(format!("{:.0} px", self.font_size))
                        .font(Font::MONOSPACE)
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_primary),
                    button(text("+").size(metrics::UI_FONT_SIZE))
                        .padding([3, 10])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ZoomStep(1)),
                    button(text("Reset").size(metrics::CAPTION_FONT_SIZE))
                        .padding([3, 9])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ZoomStep(0)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                row![
                    text("Tab Width (Spaces)")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(text("2").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.config.tab_width == 2))
                        .on_press(Message::SetTabWidth(2)),
                    button(text("4").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.config.tab_width == 4))
                        .on_press(Message::SetTabWidth(4)),
                    button(text("8").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.config.tab_width == 8))
                        .on_press(Message::SetTabWidth(8)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Editor Font Family")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                ]
                .align_y(Alignment::Center),
                scrollable(
                    EDITOR_FONT_FAMILIES
                        .iter()
                        .fold(row![].spacing(6), |r, &fam| {
                            let active = self.config.font_family == fam;
                            r.push(
                                button(text(fam).size(metrics::CAPTION_FONT_SIZE))
                                    .padding([4, 9])
                                    .style(subtle_button_style(p, active))
                                    .on_press(Message::SetFontFamily(fam.to_owned())),
                            )
                        }),
                )
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::hidden(),
                )),
                row![
                    text("Word Wrap & Auto-Indent")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(text("Word Wrap").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.word_wrap))
                        .on_press(Message::ToggleWordWrap),
                    button(
                        text(if self.config.auto_indent {
                            "Auto-Indent On"
                        } else {
                            "Auto-Indent Off"
                        })
                        .size(metrics::CAPTION_FONT_SIZE),
                    )
                    .padding([4, 12])
                    .style(subtle_button_style(p, self.config.auto_indent))
                    .on_press(Message::ToggleAutoIndent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Default New-File EOL")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(
                        text(self.config.default_line_ending.label())
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE),
                    )
                    .padding([4, 12])
                    .style(subtle_button_style(p, false))
                    .on_press(Message::ToggleDefaultLineEnding),
                ]
                .align_y(Alignment::Center),
                row![
                    text("Markers & Guides")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(text("Auto-Close ()[]{}").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 9])
                        .style(subtle_button_style(p, self.auto_close_brackets))
                        .on_press(Message::ToggleAutoCloseBrackets),
                    button(text("Indent Guides").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 9])
                        .style(subtle_button_style(p, self.show_indent_guides))
                        .on_press(Message::ToggleIndentGuides),
                    button(text("Whitespace").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 9])
                        .style(subtle_button_style(p, self.show_whitespace))
                        .on_press(Message::ToggleWhitespace),
                    button(text("EOL").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 9])
                        .style(subtle_button_style(p, self.show_eol))
                        .on_press(Message::ToggleEolSymbols),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                column![
                    text("Color Theme")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary),
                    scrollable(theme_chips).direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::hidden(),
                    )),
                ]
                .spacing(6),
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                row![
                    text("Settings saved automatically to Zpad/config.json")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                    space().width(Length::Fill),
                    button(text("Done").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(520.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_summary_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        let doc = &self.tabs[self.focused_tab_idx()];
        let stats = summarize_text(&doc.text());
        let path_str = doc
            .path()
            .map(|pt| pt.display().to_string())
            .unwrap_or_else(|| "Unsaved Scratchpad".to_owned());
        let summary_copy = format!(
            "File: {}\nPath: {}\nLines: {}\nWords: {}\nCharacters: {}\nNon-space characters: {}\nSize: {} ({} bytes)\nEncoding: {}\nLine Ending: {}",
            doc.title(),
            path_str,
            stats.lines,
            stats.words,
            stats.chars,
            stats.chars_no_spaces,
            format_bytes(stats.bytes),
            stats.bytes,
            doc.encoding().label(),
            doc.line_ending().label(),
        );

        container(
            column![
                row![
                    text(format!("Document Summary — {}", doc.title()))
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0
                    ))
                    .padding([4, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                summary_row("Lines", stats.lines.to_string(), p),
                summary_row("Words", stats.words.to_string(), p),
                summary_row("Characters", stats.chars.to_string(), p),
                summary_row(
                    "Characters (excluding whitespace)",
                    stats.chars_no_spaces.to_string(),
                    p,
                ),
                summary_row(
                    "File Size",
                    format!("{} ({} bytes)", format_bytes(stats.bytes), stats.bytes),
                    p,
                ),
                summary_row("Encoding", doc.encoding().label().to_owned(), p),
                summary_row("Line Ending", doc.line_ending().label().to_owned(), p),
                summary_row("Path", path_str, p),
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                row![
                    space().width(Length::Fill),
                    button(text("Copy Summary").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CopySummary(summary_copy)),
                    button(text("Close").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::CloseOverlays),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(10),
        )
        .padding(18)
        .width(Length::Fixed(440.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_column_editor_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        let doc = &self.tabs[self.focused_tab_idx()];
        let caret_count = doc.all_carets().len().max(1);

        let mode_tabs = row![
            button(text("Text to Insert").size(metrics::CAPTION_FONT_SIZE))
                .padding([5, 12])
                .style(subtle_button_style(p, !self.col_mode_numbers))
                .on_press(Message::ColSetNumberMode(false)),
            button(text("Number Sequence").size(metrics::CAPTION_FONT_SIZE))
                .padding([5, 12])
                .style(subtle_button_style(p, self.col_mode_numbers))
                .on_press(Message::ColSetNumberMode(true)),
            space().width(Length::Fill),
            text(format!("{caret_count} cursor(s)"))
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_muted),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let body: Element<'a, Message> = if self.col_mode_numbers {
            column![
                row![
                    text("Initial number:")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary)
                        .width(Length::Fixed(130.0)),
                    text_input("1", &self.col_initial)
                        .id(self.col_input_id.clone())
                        .on_input(Message::ColInitialChanged)
                        .on_submit(Message::ApplyColumnEditor)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([5, 8])
                        .style(input_style(p)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    text("Increase by:")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary)
                        .width(Length::Fixed(130.0)),
                    text_input("1", &self.col_step)
                        .on_input(Message::ColStepChanged)
                        .on_submit(Message::ApplyColumnEditor)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([5, 8])
                        .style(input_style(p)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    text("Repeat:")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary)
                        .width(Length::Fixed(130.0)),
                    text_input("1", &self.col_repeat)
                        .on_input(Message::ColRepeatChanged)
                        .on_submit(Message::ApplyColumnEditor)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([5, 8])
                        .style(input_style(p)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
                row![
                    button(text("Leading zeros").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.col_leading_zeros))
                        .on_press(Message::ColToggleZeros),
                    button(text("Hexadecimal (0xFF)").size(metrics::CAPTION_FONT_SIZE))
                        .padding([4, 10])
                        .style(subtle_button_style(p, self.col_hex))
                        .on_press(Message::ColToggleHex),
                ]
                .spacing(8),
            ]
            .spacing(8)
            .into()
        } else {
            column![
                text("Inserts text at every cursor or selected line (Alt+Drag / Alt+Shift+Arrows for column blocks):")
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                text_input("Text to insert across lines / cursors", &self.col_text)
                    .id(self.col_input_id.clone())
                    .on_input(Message::ColTextChanged)
                    .on_submit(Message::ApplyColumnEditor)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([6, 10])
                    .style(input_style(p)),
            ]
            .spacing(8)
            .into()
        };

        container(
            column![
                row![
                    text("Column Editor")
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0,
                    ))
                    .padding([4, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                mode_tabs,
                body,
                container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CloseOverlays),
                    button(text("OK").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 16])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ApplyColumnEditor),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(430.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn apply_transform(&mut self, kind: TransformKind) -> Task<Message> {
        if self.macro_recording {
            self.recorded_macro.push(MacroAction::Transform(kind));
        }
        let idx = self.focused_tab_idx();
        let doc = &mut self.tabs[idx];
        let selected = doc.selected_text();
        let src = selected.clone().unwrap_or_else(|| doc.text());

        let hash_alg = match kind {
            TransformKind::HashMd5 => Some(("MD5", HashAlgorithm::Md5)),
            TransformKind::HashSha1 => Some(("SHA-1", HashAlgorithm::Sha1)),
            TransformKind::HashSha256 => Some(("SHA-256", HashAlgorithm::Sha256)),
            TransformKind::HashSha512 => Some(("SHA-512", HashAlgorithm::Sha512)),
            _ => None,
        };
        if let Some((label, alg)) = hash_alg {
            let digest = compute_hash(&src, alg);
            self.status_notice = Some((format!("{label}: {digest} (copied)"), false));
            return clipboard::write(digest);
        }

        let res: Result<String, String> = match kind {
            TransformKind::CaseUpper => Ok(convert_case(&src, CaseMode::Upper)),
            TransformKind::CaseLower => Ok(convert_case(&src, CaseMode::Lower)),
            TransformKind::CaseTitle => Ok(convert_case(&src, CaseMode::Title)),
            TransformKind::CaseSentence => Ok(convert_case(&src, CaseMode::Sentence)),
            TransformKind::CaseInvert => Ok(convert_case(&src, CaseMode::Invert)),
            TransformKind::SortLexAsc => Ok(sort_lines(&src, SortMode::LexAsc)),
            TransformKind::SortLexDesc => Ok(sort_lines(&src, SortMode::LexDesc)),
            TransformKind::SortCaseInsensitive => {
                Ok(sort_lines(&src, SortMode::CaseInsensitiveAsc))
            }
            TransformKind::SortNumericAsc => Ok(sort_lines(&src, SortMode::NumericAsc)),
            TransformKind::SortNumericDesc => Ok(sort_lines(&src, SortMode::NumericDesc)),
            TransformKind::SortLengthAsc => Ok(sort_lines(&src, SortMode::LengthAsc)),
            TransformKind::SortNaturalAsc => Ok(sort_lines(&src, SortMode::NaturalAsc)),
            TransformKind::ShuffleLines => Ok(shuffle_lines(&src)),
            TransformKind::ReverseLines => Ok(reverse_lines(&src)),
            TransformKind::DedupLines => Ok(deduplicate_lines(&src)),
            TransformKind::DedupConsecutive => Ok(deduplicate_consecutive_lines(&src)),
            TransformKind::TrimLines => Ok(trim_lines(&src, true, true)),
            TransformKind::RemoveEmptyLines => Ok(remove_empty_lines(&src, true)),
            TransformKind::EolToSpace => Ok(eol_to_space(&src)),
            TransformKind::JoinLines => Ok(join_lines(&src, " ")),
            TransformKind::SplitLines => Ok(split_lines(&src, ",")),
            TransformKind::TabsToSpaces => Ok(tabs_to_spaces(&src, 4)),
            TransformKind::SpacesToTabs => Ok(leading_spaces_to_tabs(&src, 4)),
            TransformKind::Base64Encode => Ok(base64_encode(&src)),
            TransformKind::Base64Decode => base64_decode(&src).map_err(|e| e.to_string()),
            TransformKind::UrlEncode => Ok(url_encode(&src)),
            TransformKind::UrlDecode => url_decode(&src).map_err(|e| e.to_string()),
            TransformKind::AsciiToHex => Ok(ascii_to_hex(&src)),
            TransformKind::HexToAscii => hex_to_ascii(&src).map_err(|e| e.to_string()),
            TransformKind::JsonPretty => json_pretty(&src).map_err(|e| e.to_string()),
            TransformKind::JsonMinify => json_minify(&src).map_err(|e| e.to_string()),
            TransformKind::XmlPretty => Ok(xml_pretty(&src)),
            TransformKind::XmlMinify => Ok(xml_minify(&src)),
            TransformKind::HashMd5
            | TransformKind::HashSha1
            | TransformKind::HashSha256
            | TransformKind::HashSha512 => unreachable!(),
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
        Task::none()
    }

    fn is_tab_pinned(&self, idx: usize) -> bool {
        self.tabs
            .get(idx)
            .is_some_and(|d| self.pinned_tabs.contains(d.id()))
    }

    fn reorder_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let doc = self.tabs.remove(from);
        self.tabs.insert(to, doc);
        let lang = self.tab_languages.remove(from);
        self.tab_languages.insert(to, lang);

        let remap = |idx: usize| -> usize {
            if idx == from {
                to
            } else if from < to && idx > from && idx <= to {
                idx - 1
            } else if to < from && idx >= to && idx < from {
                idx + 1
            } else {
                idx
            }
        };

        self.active_tab = remap(self.active_tab);
        if let Some(sec) = self.split_tab {
            self.split_tab = Some(remap(sec));
        }
        if let Some(ext) = self.external_change_tab {
            self.external_change_tab = Some(remap(ext));
        }
        if let Some(ctx) = self.context_tab {
            self.context_tab = Some(remap(ctx));
        }
        self.persist_session();
    }

    fn submit_rename_file(&mut self) {
        let new_name = self.rename_input.trim();
        if new_name.is_empty() || new_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            self.status_notice = Some(("Invalid filename".to_owned(), true));
            return;
        }
        let idx = self.focused_tab_idx();
        let Some(old_path) = self.tabs[idx].path().map(PathBuf::from) else {
            self.show_rename_modal = false;
            return;
        };
        let Some(parent) = old_path.parent() else {
            return;
        };
        let new_path = parent.join(new_name);
        if new_path == old_path {
            self.show_rename_modal = false;
            self.editor_focused = true;
            return;
        }
        if new_path.exists() {
            self.status_notice = Some(("Target filename already exists".to_owned(), true));
            return;
        }
        match std::fs::rename(&old_path, &new_path) {
            Ok(()) => {
                self.tabs[idx].set_path_on_rename(&new_path);
                self.config.record_recent_file(&new_path);
                self.persist_config();
                self.persist_session();
                self.show_rename_modal = false;
                self.editor_focused = true;
                self.status_notice = Some((format!("Renamed to {new_name}"), false));
            }
            Err(err) => {
                self.status_notice = Some((format!("Rename failed: {err}"), true));
            }
        }
    }

    fn execute_recycle_bin(&mut self, idx: usize) {
        let Some(path) = self.tabs.get(idx).and_then(|d| d.path()).map(PathBuf::from) else {
            return;
        };
        match platform::move_to_recycle_bin(&path) {
            Ok(()) => {
                let name = self.tabs[idx].title().to_owned();
                self.tabs[idx].detach_deleted_path();
                self.close_tab(idx);
                self.editor_focused = true;
                self.status_notice = Some((format!("Moved '{name}' to Recycle Bin"), false));
            }
            Err(err) => {
                self.status_notice = Some((format!("Recycle Bin failed: {err}"), true));
            }
        }
    }

    fn mark_all_matches(&mut self) {
        if self.find_query.is_empty() {
            self.status_notice = Some(("Enter a Find query first to mark".to_owned(), true));
            return;
        }
        let idx = self.focused_tab_idx();
        let doc = &self.tabs[idx];
        match doc.find_all(&self.find_query, &self.search_opts) {
            Ok(hits) => {
                let count = hits.len();
                let slot = self.next_mark_slot % 5;
                self.next_mark_slot = self.next_mark_slot.wrapping_add(1);
                let entry = self.marked_ranges.entry(doc.id().to_owned()).or_default();
                for m in hits {
                    entry.push((m.start, m.end, slot));
                }
                self.status_notice = Some((
                    format!("Marked {count} occurrence(s) in style {}", slot + 1),
                    false,
                ));
            }
            Err(err) => {
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn request_replace_in_files(&mut self) {
        if self.find_query.is_empty() {
            self.status_notice = Some(("Enter a Find query first".to_owned(), true));
            return;
        }
        let dir = PathBuf::from(&self.find_in_files_dir);
        let ext = if self.find_in_files_ext.trim().is_empty() {
            None
        } else {
            Some(self.find_in_files_ext.as_str())
        };
        match replace_in_files(
            &dir,
            &self.find_query,
            &self.replace_query,
            ext,
            &self.search_opts,
            true,
        ) {
            Ok(rep) => {
                if rep.replacements == 0 {
                    self.status_notice = Some(("No matching files found".to_owned(), false));
                } else {
                    self.pending_replace_files = Some(rep);
                    self.editor_focused = false;
                }
            }
            Err(err) => {
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn execute_replace_in_files(&mut self) {
        self.pending_replace_files = None;
        let dir = PathBuf::from(&self.find_in_files_dir);
        let ext = if self.find_in_files_ext.trim().is_empty() {
            None
        } else {
            Some(self.find_in_files_ext.as_str())
        };
        match replace_in_files(
            &dir,
            &self.find_query,
            &self.replace_query,
            ext,
            &self.search_opts,
            false,
        ) {
            Ok(rep) => {
                // Reload any already-open non-dirty matching tabs cleanly
                for tab in &mut self.tabs {
                    if let Some(p) = tab.path()
                        && !tab.is_dirty()
                        && rep.modified_paths.iter().any(|mp| mp == p)
                    {
                        let _ = tab.reload_from_disk();
                    }
                }
                self.refresh_hex_cache();
                self.persist_session();
                self.editor_focused = true;
                self.status_notice = Some((
                    format!(
                        "Replaced {} occurrence(s) across {} file(s)",
                        rep.replacements, rep.files_modified
                    ),
                    false,
                ));
            }
            Err(err) => {
                self.status_notice = Some((err.to_string(), true));
            }
        }
    }

    fn play_macro_steps(&mut self, count: usize, until_eof: bool) {
        if self.recorded_macro.is_empty() {
            self.status_notice = Some(("No macro recorded yet".to_owned(), false));
            return;
        }
        let was_rec = self.macro_recording;
        self.macro_recording = false;
        let steps = self.recorded_macro.clone();
        let max_runs = if until_eof { 2_000 } else { count.max(1) };
        let mut ran = 0usize;

        for _ in 0..max_runs {
            let idx = self.focused_tab_idx();
            let before_byte = self.tabs[idx].cursor_byte();
            let before_len = self.tabs[idx].byte_len();
            for step in &steps {
                match step {
                    MacroAction::Editor(ev) => {
                        let _ = self.handle_editor_event(ev.clone());
                    }
                    MacroAction::Transform(tk) => {
                        let _ = self.apply_transform(*tk);
                    }
                    MacroAction::InsertDateTime => {
                        let stamp = current_datetime_string();
                        let t = self.focused_tab_idx();
                        self.tabs[t].insert_text(&stamp);
                        self.after_doc_edit();
                    }
                }
            }
            ran += 1;
            if until_eof {
                let idx_after = self.focused_tab_idx();
                let doc = &self.tabs[idx_after];
                if doc.cursor_byte() >= doc.byte_len()
                    || (doc.cursor_byte() == before_byte && doc.byte_len() == before_len)
                {
                    break;
                }
            }
        }
        self.macro_recording = was_rec;
        self.status_notice = Some((format!("Played macro {ran} time(s)"), false));
    }

    fn build_rename_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        container(
            column![
                row![
                    text("Rename File on Disk")
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0,
                    ))
                    .padding([4, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
                text_input("New filename...", &self.rename_input)
                    .id(self.rename_input_id.clone())
                    .on_input(Message::RenameInputChanged)
                    .on_submit(Message::SubmitRenameFile)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([6, 10])
                    .style(input_style(p)),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CloseOverlays),
                    button(text("Rename").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 16])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::SubmitRenameFile),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(380.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_recycle_modal<'a>(&'a self, idx: usize, p: ZpadPalette) -> Element<'a, Message> {
        let name = self.tabs[idx].title();
        container(
            column![
                text(format!("Move \"{name}\" to Recycle Bin?"))
                    .size(metrics::UI_FONT_SIZE + 1.0)
                    .color(p.text_primary),
                text("This sends the file on disk to the Recycle Bin and closes its tab.")
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_secondary),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CloseOverlays),
                    button(text("Move to Recycle Bin").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ConfirmRecycleBin),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(420.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_replace_files_modal<'a>(
        &'a self,
        rep: &'a ReplaceInFilesReport,
        p: ZpadPalette,
    ) -> Element<'a, Message> {
        container(
            column![
                text("Confirm Replace in Files")
                    .size(metrics::UI_FONT_SIZE + 2.0)
                    .color(p.text_primary),
                text(format!(
                    "Replace {} occurrence(s) across {} file(s) under \"{}\"?",
                    rep.replacements, rep.files_modified, self.find_in_files_dir
                ))
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_secondary),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CloseOverlays),
                    button(text("Replace All on Disk").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::ConfirmReplaceInFiles),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(440.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_macro_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        container(
            column![
                row![
                    text("Run Macro Multiple Times")
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    text(format!("{} step(s)", self.recorded_macro.len()))
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                ]
                .align_y(Alignment::Center),
                row![
                    text("Run count:")
                        .size(metrics::UI_FONT_SIZE)
                        .color(p.text_secondary)
                        .width(Length::Fixed(100.0)),
                    text_input("1", &self.macro_repeat_input)
                        .id(self.macro_input_id.clone())
                        .on_input(Message::MacroCountChanged)
                        .on_submit(Message::RunMacroMultiple)
                        .size(metrics::UI_FONT_SIZE)
                        .padding([5, 8])
                        .style(input_style(p)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                button(text("Run until End of File").size(metrics::CAPTION_FONT_SIZE))
                    .padding([4, 10])
                    .style(subtle_button_style(p, self.macro_until_eof))
                    .on_press(Message::MacroUntilEofToggle),
                row![
                    space().width(Length::Fill),
                    button(text("Cancel").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::CloseOverlays),
                    button(text("Run").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 16])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::RunMacroMultiple),
                ]
                .spacing(8),
            ]
            .spacing(12),
        )
        .padding(18)
        .width(Length::Fixed(360.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn build_shortcut_mapper_modal<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        const BINDINGS: &[(&str, &str)] = &[
            ("Ctrl+N", "New Tab"),
            ("Ctrl+O", "Open File"),
            ("Ctrl+R", "Reload from Disk"),
            (
                "Ctrl+S / Ctrl+Alt+S / Ctrl+Shift+S",
                "Save / Save As / Save All",
            ),
            ("Ctrl+W / Ctrl+F4", "Close Active Tab"),
            ("Ctrl+Shift+T", "Reopen Closed Tab"),
            ("Ctrl+Tab / Ctrl+Shift+Tab", "Next / Previous Tab"),
            ("Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z", "Undo / Redo"),
            ("Ctrl+D / Ctrl+L", "Duplicate Line / Delete Line"),
            ("Ctrl+Shift+Up / Down", "Move Line Up / Down"),
            ("Ctrl+Q", "Toggle Line Comment"),
            ("Ctrl+Click / Ctrl+Alt+Up/Down", "Add Multi-Cursor"),
            ("Ctrl+Shift+D", "Add Next Occurrence"),
            ("Alt+Drag / Alt+Shift+Arrows", "Column Block Selection"),
            ("Alt+C", "Open Column Editor"),
            ("F5", "Insert Date / Time"),
            ("Ctrl+F / Ctrl+H", "Find / Replace"),
            ("Ctrl+Alt+I", "Incremental Search"),
            ("Ctrl+Shift+F", "Find / Replace in Files"),
            (
                "F3 / Shift+F3 / Ctrl+F3",
                "Find Next / Prev / Word at Cursor",
            ),
            ("Ctrl+G / Ctrl+B", "Go to Line / Matching Brace"),
            ("Ctrl+F2 / F2 / Shift+F2", "Toggle / Next / Prev Bookmark"),
            ("Alt+W", "Toggle Word Wrap"),
            ("Alt+Z", "Toggle Whitespace & EOL Markers"),
            (
                "Ctrl+Shift+R / F6 / Shift+F6",
                "Macro Record / Playback / Run N Times",
            ),
            ("Ctrl+Alt+C", "Side-by-Side Compare Tabs"),
            ("F8", "Toggle Split View"),
            ("F11 / F12", "Full Screen / Distraction-Free"),
            ("Ctrl+Shift+P", "Command Palette"),
            ("Ctrl+,", "Preferences"),
        ];

        let q = self.shortcut_filter.trim().to_lowercase();
        let mut list = column![].spacing(4);
        for &(keys, desc) in BINDINGS {
            let effective_key = self
                .config
                .custom_shortcuts
                .get(desc)
                .map(String::as_str)
                .unwrap_or(keys);
            if !q.is_empty()
                && !effective_key.to_lowercase().contains(&q)
                && !desc.to_lowercase().contains(&q)
            {
                continue;
            }
            let is_listening = self.rebinding_command.as_deref() == Some(desc);
            let badge_label = if is_listening {
                "Press key combo..."
            } else {
                effective_key
            };
            list = list.push(
                row![
                    text(desc).size(metrics::UI_FONT_SIZE).color(p.text_primary),
                    space().width(Length::Fill),
                    button(
                        text(badge_label)
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE),
                    )
                    .padding([2, 8])
                    .style(subtle_button_style(p, is_listening))
                    .on_press(Message::StartRebindShortcut(desc.to_owned())),
                ]
                .align_y(Alignment::Center),
            );
        }

        container(
            column![
                row![
                    text("Shortcut Mapper")
                        .size(metrics::UI_FONT_SIZE + 2.0)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        14.0,
                        14.0,
                    ))
                    .padding([4, 6])
                    .style(ghost_button_style(p))
                    .on_press(Message::CloseOverlays),
                ]
                .align_y(Alignment::Center),
                text("Click any shortcut chip, then press a new key combination (e.g. Ctrl+Alt+J) to rebind:")
                    .size(metrics::CAPTION_FONT_SIZE)
                    .color(p.text_muted),
                text_input("Filter shortcuts...", &self.shortcut_filter)
                    .id(self.shortcut_input_id.clone())
                    .on_input(Message::ShortcutFilterChanged)
                    .size(metrics::UI_FONT_SIZE)
                    .padding([5, 10])
                    .style(input_style(p)),
                scrollable(list).height(Length::Fixed(320.0)),
                row![
                    button(text("Reset Custom").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 12])
                        .style(subtle_button_style(p, false))
                        .on_press(Message::ResetCustomShortcuts),
                    space().width(Length::Fill),
                    button(text("Close").size(metrics::CAPTION_FONT_SIZE))
                        .padding([5, 14])
                        .style(subtle_button_style(p, true))
                        .on_press(Message::CloseOverlays),
                ],
            ]
            .spacing(10),
        )
        .padding(18)
        .width(Length::Fixed(560.0))
        .style(menu_popup_style(p))
        .into()
    }

    fn record_clipboard(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.clipboard_history.retain(|s| s != text);
        self.clipboard_history.insert(0, text.to_owned());
        if self.clipboard_history.len() > 24 {
            self.clipboard_history.truncate(24);
        }
    }

    fn print_active_doc(&mut self) {
        let doc = &self.tabs[self.focused_tab_idx()];
        let html = doc.to_printable_html("#FFFFFF", "#0F172A");
        let path = std::env::temp_dir().join("zpad-print-preview.html");
        match std::fs::write(&path, html) {
            Ok(()) => {
                platform::open_external(&path.display().to_string());
                self.status_notice = Some(("Opened print preview in browser".to_owned(), false));
            }
            Err(err) => {
                self.status_notice = Some((format!("Print preview failed: {err}"), true));
            }
        }
    }

    fn export_html_doc(&mut self) {
        let doc = &self.tabs[self.focused_tab_idx()];
        let default_name = format!("{}.html", doc.title());
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&default_name)
            .save_file()
        {
            let html = doc.to_printable_html("#111520", "#E6ECF5");
            match std::fs::write(&path, html) {
                Ok(()) => {
                    self.status_notice =
                        Some((format!("Exported HTML to {}", path.display()), false));
                }
                Err(err) => {
                    self.status_notice = Some((format!("HTML export failed: {err}"), true));
                }
            }
        }
    }

    fn dispatch_rebound_command(&mut self, desc: String) -> Option<Task<Message>> {
        let msg = match desc.as_str() {
            "New Tab" => Message::NewTab,
            "Open File" => Message::OpenFileDialog,
            "Reload from Disk" => Message::ReloadActiveTab,
            "Close Active Tab" => Message::RequestCloseTab(self.focused_tab_idx()),
            "Reopen Closed Tab" => Message::ReopenClosedTab,
            "Next / Previous Tab" => Message::NextTab,
            "Undo / Redo" => Message::Editor(EditorEvent::Undo),
            "Duplicate Line / Delete Line" => Message::Editor(EditorEvent::DuplicateLine),
            "Toggle Line Comment" => Message::Editor(EditorEvent::ToggleLineComment),
            "Open Column Editor" => Message::OpenColumnEditor,
            "Insert Date / Time" => Message::InsertDateTime,
            "Find / Replace" => Message::OpenFindBar(false),
            "Incremental Search" => Message::OpenIncrementalSearch,
            "Find / Replace in Files" => Message::OpenFindInFilesBar,
            "Go to Line / Matching Brace" => Message::OpenGoToLine,
            "Toggle / Next / Prev Bookmark" => Message::ToggleBookmark,
            "Toggle Word Wrap" => Message::ToggleWordWrap,
            "Toggle Whitespace & EOL Markers" => Message::ToggleWhitespace,
            "Toggle Split View" => Message::ToggleSplitView,
            "Full Screen / Distraction-Free" => Message::ToggleFullscreen,
            "Command Palette" => Message::OpenCommandPalette,
            "Preferences" => Message::TogglePreferences,
            _ => return None,
        };
        Some(self.update(msg))
    }

    fn build_doc_map_panel<'a>(
        &'a self,
        doc: &'a Document,
        p: ZpadPalette,
    ) -> Element<'a, Message> {
        let total_lines = doc.line_count().max(1);
        let active_line = doc.cursor_position().line.saturating_sub(1);
        let step = (total_lines / 140).max(1);
        let mut lines_col = column![].spacing(0);
        let editor_font = resolve_editor_font(&self.config.font_family);
        for li in (0..total_lines).step_by(step).take(140) {
            let is_cur = active_line >= li && active_line < li + step;
            let txt = doc.line_text(li).unwrap_or_default();
            let snippet: String = txt.chars().take(28).collect();
            lines_col = lines_col.push(
                button(
                    text(if snippet.is_empty() {
                        " ".to_owned()
                    } else {
                        snippet
                    })
                    .font(editor_font)
                    .size(4.5)
                    .color(if is_cur {
                        p.accent_primary
                    } else {
                        p.text_muted
                    }),
                )
                .padding([0, 4])
                .width(Length::Fill)
                .style(palette_row_style(p, is_cur))
                .on_press(Message::JumpDocLine(li + 1)),
            );
        }

        container(column![
            container(
                row![
                    text("Map")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_secondary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_muted,
                        11.0,
                        11.0
                    ))
                    .padding([2, 3])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleDocMap),
                ]
                .align_y(Alignment::Center),
            )
            .padding([3, 6])
            .width(Length::Fill)
            .style(chrome_bar_style(p)),
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(lines_col).height(Length::Fill),
        ])
        .width(Length::Fixed(116.0))
        .height(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_function_list_panel<'a>(
        &'a self,
        doc: &'a Document,
        p: ZpadPalette,
    ) -> Element<'a, Message> {
        let symbols = doc.extract_outline();
        let mut list = column![].spacing(2);
        if symbols.is_empty() {
            list = list.push(
                container(
                    text("No functions or headings detected")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                )
                .padding(8),
            );
        } else {
            for sym in symbols.into_iter().take(400) {
                list = list.push(
                    button(
                        row![
                            text(sym.kind)
                                .font(Font::MONOSPACE)
                                .size(10.0)
                                .color(p.accent_primary),
                            text(sym.name)
                                .size(metrics::CAPTION_FONT_SIZE)
                                .color(p.text_primary),
                            space().width(Length::Fill),
                            text(format!(":{}", sym.line_1based))
                                .font(Font::MONOSPACE)
                                .size(10.0)
                                .color(p.text_muted),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 8])
                    .width(Length::Fill)
                    .style(menu_item_style(p))
                    .on_press(Message::JumpDocLine(sym.line_1based)),
                );
            }
        }

        container(column![
            container(
                row![
                    text("Function List")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        12.0,
                        12.0,
                    ))
                    .padding([2, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleFunctionList),
                ]
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .style(chrome_bar_style(p)),
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(list).height(Length::Fill),
        ])
        .width(Length::Fixed(230.0))
        .height(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_clipboard_panel<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        if self.clipboard_history.is_empty() {
            list = list.push(
                container(
                    text("Copy or cut text to populate history")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_muted),
                )
                .padding(8),
            );
        } else {
            for clip in &self.clipboard_history {
                let preview: String = clip
                    .replace(['\r', '\n', '\t'], " ")
                    .chars()
                    .take(40)
                    .collect();
                list = list.push(
                    button(
                        text(preview)
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_primary),
                    )
                    .padding([4, 8])
                    .width(Length::Fill)
                    .style(menu_item_style(p))
                    .on_press(Message::InsertTextLiteral(clip.clone())),
                );
            }
        }

        container(column![
            container(
                row![
                    text("Clipboard History")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        12.0,
                        12.0,
                    ))
                    .padding([2, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleClipboardHistory),
                ]
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .style(chrome_bar_style(p)),
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(list).height(Length::Fill),
        ])
        .width(Length::Fixed(215.0))
        .height(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_character_panel<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        const SYMBOLS: &[(&str, &str)] = &[
            ("—", "Em Dash"),
            ("–", "En Dash"),
            ("•", "Bullet"),
            ("→", "Right Arrow"),
            ("←", "Left Arrow"),
            ("↔", "Bi Arrow"),
            ("✓", "Checkmark"),
            ("✗", "Cross"),
            ("±", "Plus-Minus"),
            ("°", "Degree"),
            ("©", "Copyright"),
            ("®", "Registered"),
            ("™", "Trademark"),
            ("€", "Euro"),
            ("£", "Pound"),
            ("§", "Section"),
            ("¶", "Pilcrow"),
            ("≈", "Approx"),
            ("≠", "Not Equal"),
            ("≤", "Less Equal"),
            ("≥", "Greater Equal"),
        ];
        let mut list = column![].spacing(1);
        for &(ch, name) in SYMBOLS {
            list = list.push(
                button(
                    row![
                        text(ch)
                            .font(Font::MONOSPACE)
                            .size(metrics::UI_FONT_SIZE)
                            .color(p.accent_primary)
                            .width(Length::Fixed(22.0)),
                        text(name)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_primary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([3, 8])
                .width(Length::Fill)
                .style(menu_item_style(p))
                .on_press(Message::InsertTextLiteral(ch.to_owned())),
            );
        }
        for code in 0x20u8..=0x7Eu8 {
            let s = (code as char).to_string();
            list = list.push(
                button(
                    row![
                        text(format!("0x{code:02X}"))
                            .font(Font::MONOSPACE)
                            .size(10.0)
                            .color(p.text_muted)
                            .width(Length::Fixed(36.0)),
                        text(format!("{code:>3}"))
                            .font(Font::MONOSPACE)
                            .size(10.0)
                            .color(p.text_secondary)
                            .width(Length::Fixed(28.0)),
                        text(s.clone())
                            .font(Font::MONOSPACE)
                            .size(metrics::CAPTION_FONT_SIZE)
                            .color(p.text_primary),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([2, 8])
                .width(Length::Fill)
                .style(menu_item_style(p))
                .on_press(Message::InsertTextLiteral(s)),
            );
        }

        container(column![
            container(
                row![
                    text("Character Panel")
                        .size(metrics::CAPTION_FONT_SIZE)
                        .color(p.text_primary),
                    space().width(Length::Fill),
                    button(chrome_icon(
                        ChromeIconKind::TabClose,
                        p.text_secondary,
                        12.0,
                        12.0,
                    ))
                    .padding([2, 4])
                    .style(ghost_button_style(p))
                    .on_press(Message::ToggleCharacterPanel),
                ]
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .width(Length::Fill)
            .style(chrome_bar_style(p)),
            container(space().width(Length::Fill).height(1.0)).style(divider_style(p)),
            scrollable(list).height(Length::Fill),
        ])
        .width(Length::Fixed(200.0))
        .height(Length::Fill)
        .style(canvas_surface_style(p))
        .into()
    }

    fn build_autocomplete_card<'a>(&'a self, p: ZpadPalette) -> Element<'a, Message> {
        let mut list = column![].spacing(2);
        for word in &self.autocomplete_candidates {
            list = list.push(
                button(
                    text(word.as_str())
                        .font(Font::MONOSPACE)
                        .size(metrics::UI_FONT_SIZE),
                )
                .padding([4, 10])
                .width(Length::Fill)
                .style(menu_item_style(p))
                .on_press(Message::ApplyAutoComplete(word.clone())),
            );
        }
        container(column![
            menu_header("AUTO-COMPLETE (CLICK TO INSERT)", p),
            scrollable(list).height(Length::Shrink),
        ])
        .padding(6)
        .width(Length::Fixed(280.0))
        .max_height(260.0)
        .style(menu_popup_style(p))
        .into()
    }

    fn sync_window_chrome(&self) -> Task<Message> {
        let Some(id) = self.window_id else {
            return Task::none();
        };
        let border = self.active_theme().palette.border_subtle;
        let rounded = !self.is_maximized && !self.is_fullscreen;
        window::run(id, move |w| {
            platform::apply_window_chrome(w, border, rounded)
        })
        .discard()
    }

    fn persist_config(&self) {
        if let Some(ref store) = self.session {
            let _ = store.save_config(&self.config);
        }
    }

    fn persist_session(&self) {
        let Some(ref store) = self.session else {
            return;
        };
        let t = self.active_theme();
        let _ = store.save_workspace_with_theme(
            &self.tabs,
            self.active_tab,
            self.next_untitled_num,
            t.appearance.to_session_mode(),
            Some(&self.active_theme_id),
        );
    }
}

fn cmd(
    label: impl Into<String>,
    shortcut: impl Into<String>,
    action: PaletteAction,
) -> PaletteCommand {
    PaletteCommand {
        label: label.into(),
        shortcut: shortcut.into(),
        action,
    }
}

fn comment_prefix_for(lang: &SyntaxLanguage, path: Option<&std::path::Path>) -> &'static str {
    let name = lang.label(path).to_lowercase();
    if name.contains("python")
        || name.contains("shell")
        || name.contains("bash")
        || name.contains("yaml")
        || name.contains("toml")
        || name.contains("powershell")
    {
        "# "
    } else if name.contains("sql") || name.contains("lua") {
        "-- "
    } else {
        "// "
    }
}

fn open_in_file_manager(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path.display()))
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open")
            .args(["-R", &path.to_string_lossy()])
            .spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = path.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

fn menu_btn<'a>(
    label: &'a str,
    kind: MenuKind,
    open_menu: Option<MenuKind>,
    p: ZpadPalette,
) -> Element<'a, Message> {
    let btn = button(text(label).size(metrics::UI_FONT_SIZE))
        .padding([4, 8])
        .style(menu_trigger_style(p, open_menu == Some(kind)))
        .on_press(Message::ToggleMenu(kind));
    mouse_area(btn).on_enter(Message::HoverMenu(kind)).into()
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

fn menu_item_checkable<'a>(
    label: impl Into<String>,
    shortcut: &'a str,
    checked: bool,
    msg: Message,
    p: ZpadPalette,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if checked {
        chrome_icon(ChromeIconKind::Check, p.accent_primary, 13.0, 13.0)
    } else {
        space().width(13.0).height(13.0).into()
    };
    button(
        row![
            mark,
            text(label.into()).size(metrics::UI_FONT_SIZE),
            space().width(Length::Fill),
            text(shortcut)
                .size(metrics::CAPTION_FONT_SIZE)
                .color(p.text_muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([5, 10])
    .width(Length::Fill)
    .style(menu_item_style(p))
    .on_press(msg)
    .into()
}

fn menu_submenu_item<'a>(
    label: impl Into<String>,
    sub: SubmenuKind,
    active: Option<SubmenuKind>,
    p: ZpadPalette,
) -> Element<'a, Message> {
    let is_open = active == Some(sub);
    let btn = button(
        row![
            text(label.into()).size(metrics::UI_FONT_SIZE),
            space().width(Length::Fill),
            chrome_icon(
                ChromeIconKind::ChevronRight,
                if is_open {
                    p.accent_primary
                } else {
                    p.text_muted
                },
                12.0,
                12.0,
            ),
        ]
        .align_y(Alignment::Center),
    )
    .padding([5, 10])
    .width(Length::Fill)
    .style(palette_row_style(p, is_open))
    .on_press(Message::OpenSubmenu(Some(sub)));
    mouse_area(btn)
        .on_enter(Message::OpenSubmenu(Some(sub)))
        .into()
}

fn summary_row<'a>(label: &'a str, value: String, p: ZpadPalette) -> Element<'a, Message> {
    row![
        text(label)
            .size(metrics::UI_FONT_SIZE)
            .color(p.text_secondary),
        space().width(Length::Fill),
        text(value)
            .font(Font::MONOSPACE)
            .size(metrics::UI_FONT_SIZE)
            .color(p.text_primary),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn menu_header<'a>(label: &'a str, p: ZpadPalette) -> Element<'a, Message> {
    container(text(label).size(10.0).color(p.text_muted))
        .padding(Padding {
            top: 5.0,
            right: 10.0,
            bottom: 2.0,
            left: 10.0,
        })
        .width(Length::Fill)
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

fn ipc_subscription() -> impl iced::futures::Stream<Item = Message> {
    iced::stream::channel(
        32,
        |mut output: iced::futures::channel::mpsc::Sender<Message>| async move {
            if let Some(rx) = zpad_session::ipc::spawn_ipc_listener() {
                std::thread::Builder::new()
                    .name("zpad-ipc-bridge".to_owned())
                    .spawn(move || {
                        while let Ok(paths) = rx.recv() {
                            while let Err(err) =
                                output.try_send(Message::IpcOpenPaths(paths.clone()))
                            {
                                if err.is_disconnected() {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(5));
                            }
                        }
                    })
                    .ok();
            }
            std::future::pending::<()>().await;
        },
    )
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

fn compute_smart_highlights(doc: &Document) -> Vec<(usize, usize)> {
    let Some((sel_a, sel_b)) = doc.selection_range() else {
        return Vec::new();
    };
    let Some(sel) = doc.selected_text() else {
        return Vec::new();
    };
    if sel.len() < 2
        || sel.len() > 64
        || sel.contains('\n')
        || !sel.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Vec::new();
    }
    let opts = SearchOptions {
        case_sensitive: true,
        regex: false,
        extended: false,
        whole_word: true,
    };
    doc.find_all(&sel, &opts)
        .unwrap_or_default()
        .into_iter()
        .filter(|m| !(m.start == sel_a && m.end == sel_b))
        .take(500)
        .map(|m| (m.start, m.end))
        .collect()
}

fn format_key_combo(
    ctrl: bool,
    alt: bool,
    shift: bool,
    key: keyboard::Key<&str>,
) -> Option<String> {
    let label = match key {
        Key::Character(s) => s.to_uppercase(),
        Key::Named(k) => match k {
            key::Named::F1 => "F1".to_owned(),
            key::Named::F2 => "F2".to_owned(),
            key::Named::F3 => "F3".to_owned(),
            key::Named::F4 => "F4".to_owned(),
            key::Named::F5 => "F5".to_owned(),
            key::Named::F6 => "F6".to_owned(),
            key::Named::F7 => "F7".to_owned(),
            key::Named::F8 => "F8".to_owned(),
            key::Named::F9 => "F9".to_owned(),
            key::Named::F10 => "F10".to_owned(),
            key::Named::F11 => "F11".to_owned(),
            key::Named::F12 => "F12".to_owned(),
            key::Named::Space => "Space".to_owned(),
            key::Named::Tab => "Tab".to_owned(),
            key::Named::Insert => "Insert".to_owned(),
            key::Named::Delete => "Delete".to_owned(),
            _ => return None,
        },
        _ => return None,
    };
    if !ctrl && !alt && !label.starts_with('F') {
        return None;
    }
    let mut parts = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(&label);
    Some(parts.join("+"))
}

fn matching_close_delim(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn is_closing_delim(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'')
}

fn url_at_line_byte(doc: &Document, line_idx: usize, byte: usize) -> Option<String> {
    let (la, lb) = doc.line_content_range(line_idx);
    let line = doc.rope().byte_slice(la..lb).to_string();
    let rel = byte.saturating_sub(la);
    let mut pos = 0usize;
    while pos < line.len() {
        let rest = &line[pos..];
        let next = rest
            .find("https://")
            .into_iter()
            .chain(rest.find("http://"))
            .min()?;
        let start = pos + next;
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
        if rel >= start && rel <= end && end > start + 8 {
            return Some(line[start..end].to_owned());
        }
        pos = end.max(start + 1);
    }
    None
}
