# Zpad Design System & Brand Identity

> Living specification for every visual, typographic, color, spacing, and interaction detail across Zpad. All UI work in `zpad-ui` (and future shell/installer assets) must consume these tokens rather than hardcoding ad-hoc colors or spacing.

---

## 1. Brand Identity

### Brand Personality
- **Crisp, immediate, utilitarian**: Opens instantly, gets out of your way, and surfaces raw text clarity without IDE chrome.
- **Tactile & honest**: Inspired by classic notepad utility (Notepad++) elevated with modern GPU-crisp typography, high-contrast legibility, and zero visual clutter.
- **Signature accent**: **Signal Rust (`#F97316`)** — a nod to the 100% Rust native engine and the active block cursor caret in the Zpad mark.

### Brand Mark & Iconography
- Primary app icon: [../assets/zpad.svg](../assets/zpad.svg) | Windows `.ico`: [../assets/zpad.ico](../assets/zpad.ico) | PNGs: [../assets/icons/](../assets/icons/)
- **Rules**:
  - Always preserve the dark obsidian squircle container on app badges/about dialogs so the mark retains contrast on both Windows 11 light and dark taskbars.
  - Do not stretch, add outer neon drop-shadows, or recolor the Rust-orange dog-ear/caret accent.
  - UI toolbar/tab icons must be **1.5 px stroke monochrome vector icons** matching the muted-slate text hierarchy (`text.secondary` / `text.primary`).

---

## 2. Color Tokens

Zpad ships with an extensible data-driven **Theme Engine** (`ThemeRegistry` + `ZpadThemeFile`) supporting 6 built-in themes (*Zpad Slate*, *Zpad Paper*, *Solarized Dark*, *Solarized Light*, *Zpad Mocha*, *Nord Frost*) plus zero-code custom user overrides (`<ZpadData>/themes/*.json` or `./data/themes/*.json` in portable mode).

### Built-In Palette & Semantic Tokens

Every UI surface, contrast foreground (`accent.fg`), overlay shadow (`shadow.color`), hover-reactive scrollbar thumb (`scrollbar.thumb` / `scrollbar.thumb_hover`), live brace-pair highlight (`bg.brace_match`), framed EOL pill (`bg.eol_pill`), close hover (`window.close_bg` / `window.close_fg`), and paired `syntect` syntax scheme flows from `ZpadTheme` / `ZpadPalette`.

### Dark Theme — *Zpad Slate* (Matches App Icon Palette)

| Token | Hex | Role |
| :--- | :--- | :--- |
| `bg.canvas` | `#111520` | Main editor text surface |
| `bg.chrome` | `#161B26` | Tab bar, top toolbar, status bar, find strip |
| `bg.elevated` | `#1E2636` | Active tab, popovers, command palette, menus |
| `bg.hover` | `#252F44` | Hover states on tabs, buttons, list rows |
| `bg.gutter` | `#131824` | Line-number & bookmark margin |
| `bg.active_line` | `#1B2233` | Subtle highlight behind the cursor's current line |
| `bg.selection` | `#264F78` (55% alpha) | Text selection highlight |
| `bg.match` | `#F97316` (28% alpha) | Non-active search match highlight |
| `bg.match_active` | `#F97316` (55% alpha) | Current active search match highlight |
| `diff.added` | `#22C55E` (14% alpha) | Added lines in side-by-side Tab Compare |
| `diff.removed` | `#EF4444` (15% alpha) | Removed / changed lines in side-by-side Tab Compare |
| `border.subtle` | `#263044` | 1 px dividers between chrome, gutter, and canvas |
| `border.focus` | `#F97316` | Focused input borders (Find/Replace, Command Palette) |
| `text.primary` | `#E6ECF5` | Primary editor & UI foreground |
| `text.secondary` | `#94A3B8` | Inactive tab labels, status bar metadata, placeholders |
| `text.muted` | `#55647D` | Line numbers, whitespace glyphs, disabled controls |
| `accent.primary` | `#F97316` | Active tab top/bottom rule, caret, primary action |
| `accent.hover` | `#FB923C` | Hovered primary CTA / active caret glow |
| `status.dirty` | `#FB923C` | Unsaved indicator dot on tabs |
| `status.success` | `#22C55E` | Saved / clean / valid JSON-XML confirmation |
| `status.warning` | `#EAB308` | Lossy encoding warning, large-file plain-text mode |
| `status.error` | `#EF4444` | Invalid regex, decode failure, save error |

### Light Theme — *Zpad Paper*

| Token | Hex | Role |
| :--- | :--- | :--- |
| `bg.canvas` | `#FAFBFD` | Main editor text surface |
| `bg.chrome` | `#EFF2F7` | Tab bar, toolbar, status bar, find strip |
| `bg.elevated` | `#FFFFFF` | Active tab, popovers, command palette |
| `bg.hover` | `#E2E8F0` | Hover states |
| `bg.gutter` | `#F4F6FA` | Line-number & bookmark margin |
| `bg.active_line` | `#F1F5FB` | Current line highlight |
| `bg.selection` | `#BFDBFE` (75% alpha) | Text selection highlight |
| `bg.match` | `#FDBA74` (45% alpha) | Non-active search match |
| `bg.match_active` | `#F97316` (45% alpha) | Active search match |
| `diff.added` | `#16A34A` (13% alpha) | Added lines in side-by-side Tab Compare |
| `diff.removed` | `#DC2626` (12% alpha) | Removed / changed lines in side-by-side Tab Compare |
| `border.subtle` | `#CBD5E1` | 1 px dividers |
| `border.focus` | `#EA580C` | Focused input borders |
| `text.primary` | `#0F172A` | Primary editor & UI foreground |
| `text.secondary` | `#475569` | Inactive tab labels, status bar metadata |
| `text.muted` | `#94A3B8` | Line numbers, whitespace glyphs |
| `accent.primary` | `#EA580C` | Slightly deeper Rust-orange for WCAG AA contrast on light surfaces |
| `accent.hover` | `#F97316` | Hover accent |
| `status.dirty` | `#EA580C` | Unsaved indicator dot |
| `status.success` | `#16A34A` | Confirmation |
| `status.warning` | `#CA8A04` | Warning |
| `status.error` | `#DC2626` | Error |

---

## 3. Typography & Layout Metrics

### Font Stacks
- **UI Sans**: System native UI font (`Segoe UI Variable` / `Segoe UI` on Windows, `Inter` / system sans on Linux/macOS).
- **Editor Monospace**: User-selectable monospace family in Preferences (`Cascadia Mono`, `Consolas`, `JetBrains Mono`, `Courier New`, or system default `Font::MONOSPACE`).
- **Line-Number Gutter**: Same monospace family as editor canvas, `tabular-nums`, muted color (`text.muted`), right-aligned with `12 px` right padding and `8 px` left bookmark margin.

### Type & Spacing Scale (4 px Base Grid)
- `UI Caption / Status Bar`: `12 px` (line-height `16 px`)
- `UI Body / Tabs / Inputs`: `13 px` (line-height `18 px`)
- `Editor Default`: `14 px` (line-height `1.45×` = ~`20 px`, user-zoomable `9 px`–`48 px`)
- **Chrome Heights & Integrated Layout (Compact Utility Density)**:
  - **Custom Integrated Title Bar (`34 px`)**: Frameless Windows 11-rounded (`DWMWCP_ROUND`, `Radius 8`) and theme-border-synced (`DWMWA_BORDER_COLOR`) window chrome hosting the `18×18` Zpad emblem, 5 flat menu triggers (`File`, `Edit`, `Search`, `View`, `Tools`) with seamless 1-click/hover switching, draggable centered title (`<file> — Zpad`), focused monochrome quick-actions (`Find`, `Split View`, `Command Palette`), and cached pixel-accurate vector caption buttons (`46×34`, `#C42B1C` close hover, dynamic `Maximize`/`Restore`).
  - **Cached 4x Symmetric SDF Chrome Icons (`icons.rs`)**: All chrome symbols (`Minimize`, `Maximize`, `Restore`, `Close`, `TabClose`, `Plus`, `Check`, `Search`, `ChevronUp`/`Down`/`Right`, `SplitPane`, `Palette`, `Bookmark`, `Command`, `Compare`, `Hex`) rasterize mathematically centered on `half` via 4x supersampled signed-distance functions and are cached per `(kind, color, size)` via `OnceLock`, guaranteeing identical arm lengths and zero fractional-DPI asymmetry.
  - **Seamless Tab Strip (`32 px`)**: Pure document tabs + Canvas `+` button (double-click empty tab bar for new tab, horizontal drag reordering, `Pin Tab`/`Unpin Tab` kept grouped on the left, `1 px` active right divider, `Middle-Click` to close with dirty disk-file confirmation, `Right-Click` for Tab Context Menu). Active tab uses `bg.canvas` with zero bottom border and a crisp `2 px` top bar in `accent.primary`; inactive secondary Split View tabs show a subtle `2 px` muted top bar; other tabs sit on `bg.chrome` with `1 px` bottom/side dividers and `status.dirty` (`●`) markers.
  - **Line-Number Gutter, Code Folding & Editor Canvas**: Synchronized dynamic-width gutter (`bg.gutter`, `1 px` `border.subtle` divider), bookmark ribbon tags, brace/indent code folding markers (`-` / `+` + `+N lines` summary pill), `2.5 px` active-line edge indicator, right-click **Editor Context Menu**, **Smart Highlighting** of selected word occurrences, **Vertical Indent Guides**, clickable underlined URLs (`Ctrl+Click`), Soft Word Wrap (`Alt+W`), 5-color persistent token marking (`Mark All`), auto-closing brackets/quotes, `Ctrl+Space` word completion, live matching-brace highlights (`bg.brace_match` + `accent.primary` outline), framed EOL pills (`bg.eol_pill`), configurable `tab_width` and `font_family`, `Shift+Wheel` horizontal scroll, and hover-reactive `10 px` scrollbar thumbs (`scrollbar.thumb` / `scrollbar.thumb_hover`).
  - **Side Inspection Panels**: Toggleable dockable **Function List**, **Document Map**, **Clipboard History**, and **Character Panel** right-edge utility drawers alongside `Find All` / `Find in Files` bottom drawer.
  - **Cascading Menus, Preferences (`Ctrl+,`), Column Editor (`Alt+C`), Shortcut Mapper, & Macros**: Compact top-level menus open crisp adjacent cascading submenus (`Open Recent`, `Convert Case`, `Copy Path`, `Bookmarks`, `Syntax Language`, `Color Theme`, `Macro`, `Sort Lines`, `Line & Whitespace Cleanup`, `Encode / Decode`, `Format`, `Hash Digests`, `Compare`) without gimmicks or multi-screen scroll walls; includes `Incremental Search` (`Ctrl+Alt+I`), `Replace in Files` with confirmation, disk `Rename` & Windows Recycle Bin (`SHFileOperationW`), an external-modification reload banner on focus, centered **Preferences** (`config.json`, including font family, word wrap, and window geometry), **Column Editor (`Alt+C`)**, **Run Macro Multiple Times (`Shift+F6`)**, **Shortcut Mapper** & **Document Summary** modals, drag-and-drop file opening, and multi-token Command Palette search (`Ctrl+Shift+P`).
  - **Dockable Search Results Drawer (`186 px`), Inline Character Diff Compare, Split View (`F8`) & Hex Viewer**: Bottom results list for `Find All in Open Tabs` (`Ctrl+Shift+F`) and `Find in Files`, locked synchronized side-by-side diff view with inline character-level highlights (`Tools -> Compare` / `Ctrl+Alt+C`), dual independent `Split View` panes separated by a `1 px` `border.subtle` divider with a `2 px` top `accent.primary` focus indicator + pane header (`View 1` / `View 2`), and virtualized `HexView` (`OFFSET  HEX BYTES  |ASCII|`).
  - **Status Bar (`24 px`)**: Monospace-aligned numeric segments (`Ln X, Col Y   Sel Z` | `N lines · Size` | `N cursors` when multi-cursor active | `HEX` badge when in Hex Viewer | `Bookmarks: N` | Syntax Language | Zoom `%` | `CRLF`/`LF` | `UTF-8`), clickable for quick mode, language, zoom, EOL, and encoding switching.
  - **Scrollbar**: `10 px` track with subtle thumb (`text.muted` at 45% alpha); no intrusive minimap by default.

---

## 4. Interaction & UX Principles

1. **Zero modal interruptions on scratchpads**: Closing Zpad or closing an `Untitled N` scratchpad with persisted session enabled never ambushes the user with "Save changes?" unless explicitly discarding.
2. **Notepad++ Keyboard Parity**:
   - File & Tabs: `Ctrl+N` (New), `Ctrl+O` (Open), `Ctrl+S` (Save), `Ctrl+Alt+S` (Save As), `Ctrl+Shift+S` (Save All), `Ctrl+W` / `Ctrl+F4` (Close Tab), `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+PageUp` / `Ctrl+PageDown` (Cycle Tabs).
   - Editing: `Ctrl+Z` / `Ctrl+Y` (Undo/Redo), `Ctrl+D` (Duplicate Line/Selection), `Ctrl+L` (Delete Line), `Ctrl+Shift+Up/Down` (Move Line), `Ctrl+Click` / `Ctrl+Alt+Up/Down` / `Ctrl+Shift+D` / `Alt+Drag` (Multi-Cursor & Rectangular Block Selection, `Escape` collapses), `Alt+C` (Column Editor), `F5` (Insert Date/Time), `Home` (Smart Home toggling first non-whitespace & col 0), `Tab`/`Shift+Tab` (Indent/Unindent), `Enter` (Auto-indent).
   - Search, View & Macros: `Ctrl+F` (Find), `Ctrl+H` (Replace), `Ctrl+Alt+I` (Incremental Search), `Ctrl+Shift+F` (Find/Replace in Files), `F3` / `Shift+F3` / `Ctrl+F3` (Find Next/Prev/Word), `Ctrl+G` (Go to Line), `Alt+W` (Word Wrap), `Ctrl+Shift+R` / `F6` / `Shift+F6` (Macro Record / Play / Run Multiple), `F8` (Split View), `F11` (Full Screen), `F12` (Distraction-Free), `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+/` & `Ctrl+Wheel` (Zoom).
3. **Predictable status feedback**: Large-file plain-text fallback (>10 MB) and lossy-encoding detection show a compact, dismissible status pill—never a blocking modal dialog.
4. **Accessible contrast**: All primary UI text and active controls maintain $\ge 4.5:1$ contrast against their surface in both *Zpad Slate* and *Zpad Paper*.
