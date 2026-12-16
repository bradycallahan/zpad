# Zpad — Notepad++ Feature Parity Inventory & Checklist

> Living implementation checklist tracking every built-in Notepad++ capability against Zpad's crates (`zpad-core`, `zpad-highlight`, `zpad-session`, `zpad-ui`).
>
> Status legend:
> - `[x]` Implemented & verified
> - `[~]` Partial / baseline working, needs deeper parity
> - `[ ]` Not yet implemented
> - `[—]` Deliberate non-goal per [README.md](../README.md) & [AGENTS.md](../AGENTS.md)

---

## 1. File & Session Management

- [x] **New Tab** (`Ctrl+N`)
- [x] **Open File** (`Ctrl+O`) & CLI file arguments
- [x] **Reload from Disk** (`File -> Reload from Disk` / `Ctrl+R`)
- [x] **Save** (`Ctrl+S`), **Save As** (`Ctrl+Alt+S`), **Save All** (`Ctrl+Shift+S`)
- [x] **Save a Copy As** (`File -> Save a Copy As...`)
- [x] **Close Tab** (`Ctrl+W` / `Ctrl+F4`), **Close All**, **Close All but Active**, **Close All to Left / Right**
- [x] **Reopen Closed Tab** (`Ctrl+Shift+T`)
- [x] **Open Containing Folder in Explorer** (`File -> Open Containing Folder`)
- [x] **Zero-Friction Scratchpad Persistence** (untitled & dirty tabs restore automatically across restarts via `zpad-session`)
- [x] **Portable Mode** (`zpad.portable` / `portable.txt` next to `zpad.exe`)
- [x] **Recent Files History** (`File -> Recent Files`, persisted in `config.json`)
- [x] **Rename / Move File on Disk** (`File -> Rename on Disk...`) & **Move to Recycle Bin** (`File -> Move to Recycle Bin...` via Windows `SHFileOperationW`)
- [x] **External File Change Watcher** (detects external disk mtime/size changes on focus with non-modal `[Reload from Disk]` / `[Ignore]` banner)
- [x] **Monitoring (`Tail -f`) Mode** (`View -> Monitoring (Tail -f)` auto-reloads & follows EOF)
- [~] **Single-Instance Named Pipe IPC** (`zpad file.txt` hands off to existing window, `--new-window`; `--wait` modal block pending)
- [x] **Print / Export HTML-RTF** (`File -> Print...` / `Ctrl+P` printable HTML preview & `File -> Export as HTML...`)

---

## 2. Tab Bar & Window Management

- [x] **Integrated Frameless Title Bar** (`34 px`, menus + draggable title + Windows caption controls)
- [x] **Seamless Tab Strip** (`32 px`, dirty indicators, middle/button close, double-click empty strip to open new tab, horizontal scroll)
- [x] **Cycle Tabs** (`Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+PageUp`, `Ctrl+PageDown`)
- [x] **Always on Top** (`View -> Always on Top`)
- [x] **Full Screen (`F11`)** & **Distraction-Free / Post-It Mode (`F12`)**
- [x] **Split View (`F8`)** — dual side-by-side independent editor panes with per-pane scroll and focus indicator
- [x] **Tab Context Menu** (right-click tab for Close, Close Others, Close Right/Left, Split View, Copy Path, Open Folder; middle-click close & dirty-file save prompt)
- [x] **Tab Drag Reordering & Pinning** (drag tabs horizontally to reorder; right-click to `Pin Tab` / `Unpin Tab`)

---

## 3. Core Editing, Cursors & Selections

- [x] **Virtualized Rope Canvas & Dynamic Line-Number Gutter** (`EditorView` over `crop::Rope`)
- [x] **Undo / Redo** (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`) with typing coalescing
- [x] **Cut / Copy / Paste / Select All** (`Ctrl+X`, `Ctrl+C`, `Ctrl+V`, `Ctrl+A`)
- [x] **Grapheme-Aware Navigation & Deletion** (`Ctrl+Left/Right`, `Ctrl+Backspace/Delete`)
- [x] **Smart Home** (toggles first non-whitespace char and column 0)
- [x] **Auto-Indent on Enter** & **Indent / Unindent** (`Tab` / `Shift+Tab`)
- [x] **Duplicate Line / Selection (`Ctrl+D`)** & **Delete Line (`Ctrl+L`)**
- [x] **Move Line Up / Down (`Ctrl+Shift+Up` / `Ctrl+Shift+Down`)**
- [x] **Toggle Line Comment (`Ctrl+Q`)**
- [x] **Copy Current File Path / File Name / Directory to Clipboard**
- [x] **Multi-Cursor Editing** (`Ctrl+Click`, `Ctrl+Alt+Up/Down`, `Ctrl+Shift+D` Add Next Occurrence, `Escape` collapse, atomic undo/redo)
- [x] **Column / Block Selection & Column Editor (`Alt+C`)** (`Alt+Drag` & `Alt+Shift+Arrows` rectangular block selection + `Edit -> Column Editor...` text/numbered insertion shipped)
- [x] **Insert Date / Time** (`F5` / `Edit -> Insert Date / Time`)

---

## 4. Case, Line & Blank Operations (`zpad-core::transforms`)

- [x] **Convert Case**: `UPPERCASE`, `lowercase`, `Title Case` (Proper Case), `Sentence case`, `iNVERT cASE`
- [x] **Sort Lines**: Lexicographical Asc/Desc, Case-Insensitive, Numeric Asc/Desc, Line Length Asc
- [x] **Remove Duplicate Lines** (order-preserving) & **Remove Consecutive Duplicates**
- [x] **Remove Empty Lines** & **Remove Whitespace-Only Lines**
- [x] **Trim Leading / Trailing / Both Whitespace**
- [x] **Reverse Lines**, **Join Lines**, **Split Lines**, **EOL to Space**
- [x] **Tab ↔ Space Conversion** (`Tab to Space`, `Leading Space to Tab`)
- [x] **Natural Sort** (`1, 2, 10` ahead of `1, 10, 2`) & **Shuffle / Randomize Lines**

---

## 5. Search, Navigation & Bookmarks

- [x] **Find (`Ctrl+F`) & Replace (`Ctrl+H`)** (`Case Aa`, `Regex .*`, `Whole Word \b`, `Extended (\n \r \t)`, `Count`, `Replace`, `Replace All` atomic undo)
- [x] **Find Next / Previous** (`F3` / `Shift+F3`)
- [x] **Volatile Find Next / Previous** (`Ctrl+F3` / `Ctrl+Shift+F3` — search word/selection directly)
- [x] **Find All in Open Tabs** (`Ctrl+Shift+F`) + **Dockable Search Results Drawer**
- [x] **Find in Files** (directory + extension filter search feeding Search Results drawer)
- [x] **Go to Line (`Ctrl+G`)** & **Go to Matching Brace (`Ctrl+B`)**
- [x] **Bookmarks**: Toggle (`Ctrl+F2` / gutter click), Next/Prev (`F2` / `Shift+F2`), Clear, Copy, Cut, Delete, Keep Only Bookmarked, Inverse Bookmarks
- [x] **Incremental Search Bar** (`Ctrl+Alt+I`) & **Multi-Style Token Marking (`Mark All` / `Clear Marks`)**
- [x] **Find-in-Files Replace in Files** (with pre-write match count confirmation & auto-reload of open tabs)

---

## 6. View, Display & Inspection

- [x] **Themes & Custom Theme Registry**: Built-in *Zpad Slate*, *Zpad Paper*, *Solarized Dark/Light*, *Zpad Mocha*, *Nord Frost* + user `themes/*.json` schema (`ThemeRegistry`) paired with `syntect` schemes
- [x] **Zoom In / Out / Reset** (`Ctrl++`, `Ctrl+-`, `Ctrl+0` / `Ctrl+/`, `Ctrl+Wheel`)
- [x] **Show Whitespace** (`·` / `→`) & **Show End of Line** (`CRLF` / `LF` markers) (`Alt+Z`)
- [x] **Document Summary** (`Words`, `Characters`, `Non-space chars`, `Lines`, `Bytes`)
- [x] **Command Palette (`Ctrl+Shift+P`)**
- [x] **Soft Word Wrap** (`Alt+W` / `View -> Word Wrap`, persisted in `config.json`)
- [x] **Code Folding** (brace & indent folding gutter markers, collapse/expand, `Fold All` / `Unfold All` / `Ctrl+Alt+F`, collapsed `+N lines` badge)
- [x] **Document Map** (`View -> Document Map` miniature overview strip with click-to-jump)
- [x] **Function List** (`View -> Function List` sidebar scanning `fn`, `struct`, `def`, `class`, `impl`, Markdown headings)
- [x] **Right-Click Editor Context Menu, Indent Guides, Smart Highlighting, Auto-Close Brackets, `Ctrl+Space` Auto-Complete, Clickable URLs (`Ctrl+Click`), Read-Only Mode, Begin/End Select, Join/Split Lines (`Ctrl+J`/`Ctrl+I`), Clipboard History & Character Panel**
- [~] **Hex Viewer / Editor Mode** (virtualized `HexView` offset + 16-byte hex + ASCII pane shipped; byte-level hex editing pending)

---

## 7. Encoding, Syntax & Built-In Tools

- [x] **Encoding Detection & Conversion**: `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`, `Windows-1252` (`encoding_rs` + `chardetng`)
- [x] **Line Ending Detection & Conversion**: `CRLF`, `LF`, `CR`, `Mixed`
- [x] **Viewport Syntax Highlighting**: `syntect` (`default-fancy`) across ~100+ languages with `10 MB` / `4 KB` circuit breakers
- [x] **Base64 Encode / Decode** & **URL Percent Encode / Decode**
- [x] **ASCII ↔ Hex Conversion**
- [x] **JSON Pretty-Print / Minify** & **XML Pretty-Print / Minify**
- [x] **Cryptographic Hash Tools** (`MD5`, `SHA-1`, `SHA-256`, `SHA-512` of text/selection copied to clipboard)
- [x] **Side-by-Side Diff Upgrades**: Character-level inline diff highlights & single-scroll synchronized comparison view

---

## 8. Automation, Settings & Windows Shell Integration

- [x] **Macro Record / Playback / Run Multiple Times** (`Ctrl+Shift+R`, `F6`, `Shift+F6` / `Tools -> Macro`)
- [x] **Preferences Dialog & Persistent `config.json`** (font size, monospace font family picker, word wrap, tab width `2/4/8`, auto-indent, markers, default EOL, window geometry, theme, recent files via `Ctrl+,`)
- [x] **Shortcut Mapper** (`View -> Shortcut Mapper...` filterable modal with click-to-rebind persistence in `config.json`)
- [ ] **Windows 11 Context Menu (`Edit with Zpad`)** (`IExplorerCommand` COM DLL + MSIX Sparse Package)
- [ ] **Multi-GB Paged / Sparse-Index Storage Mode** (chunked `File::seek_read` + background `memchr` line index)

---

## 9. Explicit Non-Goals (Out of Scope)

- [—] Built-in LSP client, DAP debugger, terminal multiplexer, or workspace/project tree
- [—] Third-party plugin marketplace / arbitrary DLL runtime
- [—] Electron / WebView / browser wrapper
