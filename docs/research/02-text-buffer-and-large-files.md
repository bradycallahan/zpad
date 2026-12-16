# 02 — Text Buffer, Massive Files & Character Encoding

## The Core Problem

Notepad++ users regularly open:
- **500 MB – 4 GB application logs, CSVs, and SQL dumps**
- **Single-line minified JSON/XML** (10–100 MB on line 1)
- **Non-UTF-8 files**: `UTF-16 LE/BE` (with or without BOM), `Windows-1252`, `Shift-JIS`, or logs with stray invalid UTF-8 bytes
- **Mixed line endings** (`CRLF`, `LF`, `CR`) that must not be silently corrupted

Loading a file into a flat `String` fails ($O(N)$ mid-file edits, huge reallocations). Loading into a naive UTF-8 rope fails on non-UTF-8 logs and still allocates $\ge 1\times$ file size in RAM for multi-GB files.

---

## Buffer Data Structure Comparison

| Structure | Edit Complexity | Memory Overhead | Snapshot / Background Threading | Large-File Reality |
| :--- | :--- | :--- | :--- | :--- |
| **`crop::Rope`** | $O(\log N)$ | Low (B-tree leaves) | **Excellent**: $O(1)$ CoW clone (~16 bytes) via thread-safe refcounting | Great up to ~500 MB–1 GB in RAM; UTF-8 only; omits built-in UTF-16 offset tracking |
| **`ropey::Rope`** | $O(\log N)$ | Low–Moderate (tracks byte, char, UTF-16, line metrics) | Good (`Rope::clone` is $O(1)$ structural sharing) | Battle-tested; `Rope::from_reader` streams cleanly; UTF-8 only |
| **Piece Table / Piece Tree** | $O(\log P)$ pieces | Minimal initial RAM if backed by `mmap` | Moderate (needs immutable original + append buffer locking) | Ideal for multi-GB files when paired with `mmap`, but no mature general-purpose Rust crate; requires custom line-index tree |

### Why `crop` vs `ropey` Matters for Zpad
- **`crop`** shines for Zpad because Zpad does **not** need LSP UTF-16 offsets (non-goal!). `crop`'s B-tree layout and cheap thread-safe CoW snapshots make it effortless to clone a `Rope` in $O(1)$ and ship it to a background thread for regex search, line filtering, or async atomic save while the user keeps typing.
- **`ropey`** remains an equally safe, slightly more feature-rich choice (richer slice/line/char APIs and direct `regex-cursor` `feature = ["ropey"]` integration out of the box—check whether `crop` needs a thin 30-line `regex_cursor::Cursor` adapter).

---

## Handling Multi-GB Files & Non-UTF-8 Logs

A single in-memory UTF-8 rope hits two walls:
1. **RAM ceiling**: A 4 GB log loaded eagerly into a UTF-8 `Rope` consumes ~4–5 GB of RAM plus parse time on open.
2. **Encoding & invalid bytes**: Neither `crop` nor `ropey` stores raw non-UTF-8 bytes natively.

### Recommended Storage Trait (`zpad-core`)

Abstract editing over a `DocumentStorage` enum/trait:
1. **`EditableRope` (default, e.g., $\le 256\text{ MB}$ or user-editable)**:
   - Decoded to UTF-8 on load via `encoding_rs` + `encoding_rs_io`, recording the detected `DetectedEncoding` (`Utf8`, `Utf8Bom`, `Utf16Le`, `Utf16Be`, `Windows1252`, etc.) and original line-ending style (`Crlf`, `Lf`, `Mixed`).
   - Full $O(\log N)$ editing, undo/redo, multi-cursor, and transforms.
2. **`LargePagedBuffer` / `Mmap` mode (for $> 256\text{ MB} - 512\text{ MB}$ logs, configurable)**:
   - Memory-mapped read-only original file (`memmap2`, with careful Windows file-lock awareness—note that Windows locks mapped files against external deletion/truncation unless copied or read via chunked pread!).
   - **Important Windows `mmap` trap**: On Windows, keeping an active `CreateFileMapping` handle prevents other processes (like log rotators or build scripts) from deleting/replacing the file. For actively written log files (`Tail -f` mode), prefer **chunked `File::read_at` (`seek_read`) paging with an LRU page cache** + sparse line-offset index over raw `mmap`!
   - Sparse line-offset index built asynchronously on a background thread (e.g., recording byte offset every 1,024 lines using SIMD `memchr::memchr_iter(b'\n', ...)`), enabling instant scrollbar jumping on 4 GB logs.

---

## Character Encoding & Line Ending Invariants

- **Crates**:
  - `encoding_rs` + `encoding_rs_io` (WHATWG standard, SIMD-accelerated UTF-8/UTF-16/Windows-1252 transcoding).
  - `chardetng` (fast pure-Rust heuristic detector when no BOM is present).
- **Detection pipeline on open**:
  1. Peek first 64 KB: check BOM (`EF BB BF`, `FF FE`, `FE FF`, `FF FE 00 00`, `00 00 FE FF`).
  2. Check fast UTF-8 validity (`simdutf8` or `std::str::from_utf8` on sample/stream).
  3. If invalid UTF-8 and no BOM, run `chardetng::EncodingDetector` (biasing Windows locale fallback to `Windows-1252` rather than corrupting bytes) and flag **`had_lossy_bytes: bool`** in document metadata so the status bar warns the user before overwriting!
  4. On save: re-encode back to the document's active encoding (unless the user explicitly selects "Convert to UTF-8" in the status bar/menu).
- **Line Endings**:
  - Track `LineEnding::{Lf, Crlf, Cr, Mixed}` per document.
  - Detect during initial load scan; normalize internal newlines or preserve per-line endings cleanly so opening a `CRLF` config file on Windows never silently flips 5,000 lines to `LF` in `git diff`.

---

## Hidden Trap: Ultra-Long Lines

A 50 MB single-line minified `.json` or `.js` file breaks line-based virtualization if you fetch "lines `100..160`" and line `100` is 50 MB long!
- **Invariant**: Every viewport query from `zpad-ui` to `zpad-core` must bound **both** line range AND horizontal column/byte slice (`get_line_window(line, byte_offset, max_bytes)` — e.g., capping shaped characters per visual line segment at e.g. 4,096 bytes unless scrolled horizontally).
- Automatically disable word-wrap for lines exceeding a safe threshold (e.g., `> 16 KB`) with a non-intrusive banner/indicator.
