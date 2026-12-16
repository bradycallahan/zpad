# 04 — Search, Text Transforms & Notepad++ Power-User Parity

## 1. Zero-Allocation Search Architecture

### In-Tab Search & Replace (Open Buffers)
- **Literal Search**: Use **`memchr::memmem`** (SIMD-accelerated substring search) over rope chunks or a small sliding overlap buffer across chunk boundaries. For case-insensitive ASCII/Unicode literal search, normalize or use `regex-cursor` / `aho-corasick`.
- **Regex Search Over Ropes (`regex-cursor`)**:
  - Standard `regex::Regex` requires a contiguous `&str`—flattening a 500 MB rope via `.to_string()` would allocate 500 MB per search!
  - **`regex-cursor`** (from the Helix ecosystem) adapts `regex-automata` to traverse discontiguous chunks via a `Cursor` trait (`feature = ["ropey"]` out of the box, or a minimal `Cursor` impl for `crop::RopeSlice`).
  - Run searches on a background worker against an $O(1)$ cloned rope snapshot with cancellation tokens (canceling in-flight incremental search immediately when the user types the next key in the Find box).
- **Replace All Performance**:
  - Never apply 50,000 individual rope `remove`+`insert` mutations in a loop with 50,000 separate undo entries!
  - Collect `(byte_range, replacement)` spans in one pass, build the resulting rope / single batch `Transaction` (so `Ctrl+Z` undoes the entire "Replace All" atomically in 1 step).

### "Find in Files" (Disk Directory Search)
- **`ignore`** + **`grep-searcher`** + **`grep-regex`** (the `ripgrep` library crates):
  - Respects `.gitignore` optionally (must have a toggle in Zpad, because Notepad++ users often search inside `logs/` or `build/` directories that `.gitignore` ignores!).
  - Supports binary-file skipping, encoding-aware line reading, memory-mapped fast paths, and parallel directory walking.
  - Stream hits `(path, line_num, col_range, line_preview)` to a bottom dockable "Search Results" panel (double-click jumps to file + line).

---

## 2. Multi-Cursor & Column / Block Selection Invariants

To match Notepad++ (`Alt+Drag` / `Alt+Shift+Arrows`) and modern editors without subtle cursor corruption bugs:
1. **Canonical Selection Model**: Store `SelectionSet` as a non-empty `SmallVec<[Range; 1]>` where every `Range` has `(anchor, head)` in byte/char offsets, sorted and **merged whenever ranges overlap or touch**.
2. **Column / Block Mode (`RectSelection`)**:
   - Defined by `(start_line, start_visual_col)` to `(end_line, end_visual_col)`, accounting for tab stops (`tab_width`) and virtual space past EOL!
   - When typing or pasting in block mode, materialize one cursor per line in the rectangle (padding shorter lines with spaces only when an edit occurs).
3. **Multi-Cursor Clipboard Rule**:
   - Copying with $N$ cursors joins slices with `\n`.
   - Pasting text with $N$ lines into $N$ cursors distributes line $i$ to cursor $i$; otherwise paste the full text at every cursor.
4. **Atomic Undo Grouping**: A single keystroke or paste across 200 cursors is **one** undo transaction.

---

## 3. Built-In Power-User Utilities ("Batteries Included")

### Line Operations (in `zpad-core`)
- Sort lines: Lexicographical (case-sensitive / insensitive), Numeric (extract leading/first number cleanly), Natural (`1, 2, 10` instead of `1, 10, 2`), and By Line Length.
- Deduplicate lines: Preserving first-seen order (`HashSet` / hash index without reordering!) + "Remove consecutive duplicates".
- Empty/whitespace cleanup: Remove empty lines, remove whitespace-only lines, trim leading/trailing/both spaces, collapse blank lines.
- Join lines / Split lines by delimiter.
- Reverse line order / Shuffle lines.

### Encoding & Format Conversions
- **Base64** encode / decode (standard + URL-safe, selection or whole doc, clear inline error toast on invalid input).
- **URL** percent-encode / decode (`percent-encoding`).
- **JSON** pretty-print (2/4 spaces or tab) & minify (`serde_json`); optionally sort JSON keys.
- **XML** pretty-print & minify (`quick-xml`, streaming reader/writer so large XML payloads don't blow memory).
- **Case conversions**: `UPPERCASE`, `lowercase`, `Title Case`, `snake_case`, `camelCase`, `PascalCase`, `kebab-case`.
- **Hex View / Conversion**: Convert selection hex ↔ UTF-8/bytes, plus a virtualized read-only/edit Hex Viewer tab mode for binary inspection.

---

## 4. High-Value Notepad++ Features to Include Early

1. **Line Marking, Bookmarks & Log Filtering**:
   - "Mark All" highlights matching substrings/lines across a log without moving the cursor.
   - Bookmark gutter toggle (`Ctrl+F2` / click margin) + **Copy Bookmarked Lines**, **Delete Bookmarked Lines**, **Remove Unmarked Lines** (one-click log extraction!).
2. **External File Watch & `Tail -f` Auto-Follow**:
   - Watch open disk-backed files via `notify` (debounced).
   - If clean: offer auto-reload or silent reload when "Monitor (Tail -f)" toggle is active on a log tab (scrolling smoothly to EOF as new lines arrive).
   - If dirty: prompt non-modally ("File changed on disk — Reload / Keep Mine / Diff").
3. **Compare / Diff Two Tabs**:
   - Use **`similar`** (feature-complete: Myers/Patience/Histogram, inline word/char diff highlights) or **`imara-diff`** (ultra-fast panic-free Myers/Histogram for huge diffs) to render a clean side-by-side diff of any two open tabs.
