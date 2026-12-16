# 05 — Scratchpad Persistence, Single-Instance IPC & Windows Integration

## 1. Zero-Friction Scratchpad Persistence (`zpad-session`)

### Why Naive Session JSON Breaks
Writing all unsaved buffers into one `session.json` on every edit causes massive serialization stalls as soon as a user pastes a 50 MB log into `Untitled 3`.

### Recommended Architecture: Per-Tab Backing Files + WAL + Atomic Index
Store state under `%LOCALAPPDATA%\Zpad\session\` (or `./data/session/` in portable mode — detected if a `portable` / `doLocalConf.xml`-style marker file sits next to `zpad.exe`):

1. **Tab Identity**: Every tab gets a stable `TabId` (`Uuid` or monotonic `u64` + timestamp).
2. **Disk-Backed Tabs (with unsaved edits)**:
   - Store `{ source_path, last_known_mtime_and_hash, cursor_pos, scroll_pos, encoding, eol }`.
   - Persist dirty edits to `tabs/<tab_id>.wal` (or `.snapshot` + append-only edit journal) so unsaved edits to a saved file survive crashes **without overwriting the real file on disk**.
3. **Unsaved Scratch Tabs (`Untitled 1`, `Untitled 2`, ...)**:
   - Backed by `tabs/<tab_id>.txt` (periodic atomic snapshot via `tempfile::NamedTempFile::persist`) + `tabs/<tab_id>.wal` (debounced ~300–500 ms after typing stops, flushed immediately on focus loss, tab close, or graceful exit).
   - On crash recovery: replay `<tab_id>.wal` on top of `<tab_id>.txt` cleanly.
   - Cap/warn gracefully on extreme scratch buffers (e.g., if someone pastes 200 MB into `Untitled 1`, stream/compress or snapshot asynchronously on a background thread so typing never hitches).
4. **Workspace Index (`session.json` or binary/CBOR header)**:
   - Lightweight metadata only: ordered tab list, active tab ID, window bounds/monitor state, find/replace history, pinned tabs.
   - Written atomically via write-to-temp + `fsync` (optional) + `persist()` rename so a power loss never leaves a zero-byte `session.json`.

---

## 2. Single-Instance IPC & CLI Handoff

### Startup Target: Milliseconds
When the user runs `zpad notes.log` from PowerShell or double-clicks a file in Explorer:
- **Primary check**: Try connecting to a per-user Windows Named Pipe (`\\.\pipe\zpad-ipc-<username-or-sid>`) with a short timeout (on Linux/macOS: Unix domain socket in `$XDG_RUNTIME_DIR` / `$TMPDIR`).
- **If primary exists** (unless `--new-window` is passed):
  1. Send JSON/bincode message: `{ cwd, args, pid, wait_for_close }`.
  2. Call `AllowSetForegroundWindow(primary_pid)` (or primary calls `AllowSetForegroundWindow(ASFW_ANY)` / receives handle) so Windows lets the existing Zpad window come cleanly to the foreground instead of just flashing the taskbar!
  3. Exit immediately—unless **`--wait` / `-w`** is passed (critical if someone sets `git config core.editor "zpad --wait"`!), in which case the secondary CLI process waits on the pipe until the primary signals that the tab closed.
- **If no primary exists**:
  - Claim the Named Pipe server (guarded against race conditions on simultaneous file launches), restore the persisted scratchpad session, open CLI files, and spawn the IPC listener loop.

---

## 3. Windows 11 & Explorer Integration

### File Associations & "Send To" / Registry vs Windows 11 Context Menu
- **Classic registry (`HKCU\Software\Classes\*\shell\Edit with Zpad`)**: Simple and works on Windows 10 and Windows 11's "Show more options" legacy menu, requires no MSIX packaging.
- **Top-level Windows 11 Context Menu**: Windows 11 hides legacy `IContextMenu`/static verbs behind "Show more options". Appearing directly on the modern top-level right-click menu requires:
  1. A small **Rust COM Server DLL** (`zpad_shell_ext.dll`) implementing `IExplorerCommand` + `IObjectWithSelection` via Microsoft's `windows` crate.
  2. An **MSIX Sparse Package** (`AppXManifest.xml` declaring `windows.comServer`, `windows.fileExplorerContextMenus`, and `rescap:unvirtualizedResources`), signed (authenticode / self-signed for dev) and registered via `Add-AppxPackage -Register ... -ExternalLocation ...`.
  3. **Strict FFI/Shell Safety Rules**:
     - Architecture must match Windows Explorer (`x64` or `ARM64` — a mismatched DLL silently fails to load).
     - Wrap **every** COM entry point (`GetTitle`, `GetIcon`, `GetState`, `Invoke`) in `std::panic::catch_unwind` — an uncaught panic inside `explorer.exe` crashes the user's desktop shell!
     - Keep `zpad_shell_ext.dll` tiny and self-contained (launches `zpad.exe` or writes directly to the Named Pipe).

### Portable Mode Support
Support Notepad++'s beloved portable workflow: if an empty marker file (`zpad.portable` or `portable.txt`) exists beside `zpad.exe`, store `session/` and `config.toml` locally beside the executable instead of `%LOCALAPPDATA%\Zpad`.
