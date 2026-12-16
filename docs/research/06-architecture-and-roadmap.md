# 06 — Proposed Workspace Architecture & Phased Roadmap

## 1. Cargo Workspace Layout

Keeping the editor engine strictly headless makes unit testing, fuzzing, property testing, and benchmarking fast and completely independent of GPU/windowing drivers.

```text
zpad/
├── Cargo.toml                  # Workspace root (resolver = "2")
├── AGENTS.md
├── assets/                     # zpad.svg, zpad.ico, icons/zpad-*.png
├── docs/                       # INDEX.md & research/01..06
└── crates/
    ├── zpad-core/              # ZERO GUI deps
    │   ├── buffer/             # DocumentStorage trait, Rope backend (crop/ropey), large-file paged backend
    │   ├── cursor/             # SelectionSet, RectSelection (column mode), grapheme motion
    │   ├── history/            # Undo/Redo transaction tree, coalesced typing edits
    │   ├── encoding/           # encoding_rs + chardetng detection, BOM, LineEnding tracking
    │   ├── search/             # memchr literal, regex-cursor rope search, batch replace
    │   └── transforms/         # Line ops (sort/dedup/trim), Base64, URL, JSON/XML, case
    ├── zpad-session/           # Single-instance IPC (Named Pipes/UDS), portable mode, WAL crash recovery
    ├── zpad-highlight/         # Viewport-cached syntax highlighter (syntect + two-face) & circuit breakers
    └── zpad-ui/                # Binary crate (`zpad`): CLI parser, window/tabs, editor canvas, themes
```

*(Later phase)* `crates/zpad-shell-ext/` (`cdylib` COM server for Windows 11 `IExplorerCommand`).

---

## 2. Verification & Benchmarking Strategy

Every core crate should ship automated tests runnable headlessly in seconds:
- **Unit & Property Tests (`proptest`) in `zpad-core`**:
  - Arbitrary sequences of multi-cursor edits, column selections, undo/redo steps, and mixed `CRLF`/`LF` conversions must never panic, split UTF-8/graphemes, or violate `apply(undo(edit)) == original`.
  - Round-trip encoding tests (`UTF-8`, `UTF-8 BOM`, `UTF-16 LE/BE`, `Windows-1252`).
- **Crash-Recovery Tests in `zpad-session`**:
  - Write snapshot + WAL entries, simulate truncated tail bytes in WAL (power-loss mid-write), verify clean recovery of last valid WAL frame without panicking.
- **Criterion Benchmarks (`cargo bench`)**:
  - Load 100 MB / 500 MB synthetic log file.
  - Scroll viewport lines `0` → `end` and measure per-frame slice extraction latency (< 1 ms target).
  - Regex search over 500 MB rope via `regex-cursor` without contiguous allocation.

---

## 3. Phased Delivery Roadmap

### Phase 0 — Stack Lock & Skeleton (Post-Alignment)
- Lock GUI choice (`gpui`+`gpui-kit` vs `iced`+`cosmic-text` via a quick 1-window spike verifying Windows startup time, DPI, and IME).
- Initialize Cargo workspace + GitHub Actions CI (`cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`).

### Phase 1 — Zero-Friction Scratchpad MVP
- `zpad-core`: Rope buffer (`crop` or `ropey`), basic single/multi-cursor, coalesced undo/redo, encoding + EOL detection.
- `zpad-session`: Single-instance Named Pipe IPC (`--new-window`, `--wait`), per-tab crash-safe WAL + atomic session restore, portable mode.
- `zpad-ui`: Native window using `assets/zpad.ico`, tab bar (untitled tabs persist across close/reopen without "Save?" dialogs), virtualized monospace canvas + dynamic line-number gutter, rich status bar (`Ln/Col`, `Bytes/Lines`, `Encoding`, `CRLF/LF`), dark/light theme.

### Phase 2 — Power Utilities & Massive-Log Ergonomics
- Regex & literal Find/Replace (current tab + all open tabs) with incremental highlighting and cancellation.
- Find-in-Files (`ignore` + `grep-searcher`) with dockable results panel.
- Line operations (sort, dedup, trim, join/split) + Base64/URL/JSON/XML transforms + Command Palette.
- `zpad-highlight`: Viewport-cached `syntect` + `two-face` with file-size (`>10 MB`) and line-length (`>4 KB`) circuit breakers.
- External file watch (`notify`) + `Tail -f` auto-follow mode + line marking/bookmark extraction.
- Chunked paged backend + sparse line-offset index for multi-GB logs.

### Phase 3 — Full Notepad++ Parity & Windows Polish
- Column/block selection mode (`Alt+Drag` / `Alt+Shift+Arrows`) + virtual space.
- Side-by-side Tab Diff (`similar` / `imara-diff`).
- Read/edit Hex Viewer mode.
- Windows 11 `IExplorerCommand` COM DLL + MSIX Sparse Package installer.
