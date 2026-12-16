# 03 — Text Shaping, Virtualized Rendering & Syntax Highlighting

## 1. Text Shaping & Layout

### `cosmic-text` vs `parley` vs Platform Shaping (`gpui`)

| Engine | Backing Crates | Strengths | Best Use in Zpad |
| :--- | :--- | :--- | :--- |
| **`cosmic-text`** | `HarfRust` (pure-Rust HarfBuzz) + `swash` + `fontdb` | Batteries-included multi-line shaping, font fallback, glyph caching, bidi, cursor/selection layout; powers COSMIC Edit and `iced`. | Ideal if Zpad uses `iced` or a custom `wgpu`/`glyphon` renderer. |
| **`parley`** | `HarfRust` + `Fontique` | Clean separation between paragraph layout, complex bidi, and inline embedded widgets; powers Linebender (`Xilem`/`Masonry`). | Better for rich-text GUI toolkits than raw monospace editors. |
| **`gpui` Native Shaping** | DirectWrite (Windows), CoreText (macOS), cosmic/fontconfig (Linux) | Native OS subpixel hinting/ClearType feel on Windows; tightly integrated with `gpui`'s GPU glyph atlas. | Automatic if Zpad selects `gpui`. |

### Critical Editor Shaping Rules
1. **Monospace fast-path**: For pure ASCII/Latin monospace lines without ligatures or fallback scripts, character advance width is constant (`cell_width`). Keep a fast ASCII width path for scrollbar/horizontal-offset math while delegating full shaping (ligatures, emoji, CJK, combining marks, RTL) to the shaper for visible lines.
2. **Font fallback**: Log files frequently mix ASCII with box-drawing characters (`─`, `│`), Unicode symbols (`✓`, `⚠`), or CJK/emoji payloads. Verify fallback font resolution works cleanly on Windows without missing-glyph tofu boxes.
3. **Grapheme clusters (`unicode-segmentation`)**: Cursor movement (`Left`/`Right`), `Backspace`, and column alignment must operate on **grapheme clusters**, never raw `char` or byte offsets, so emoji/combining accents don't split mid-sequence.

---

## 2. Virtualized Viewport Rendering

To keep frame times under ~4–8 ms regardless of whether a file has 50 lines or 50,000,000 lines:
- **Shape and rasterize only visible lines** (`first_visible_line .. first_visible_line + visible_line_count + small_overscan`), typically 40–120 lines.
- **Bounded line-slice extraction**: Never pull an unbounded line into the shaper; slice `[col_start_byte .. col_start_byte + max_visible_bytes]` for unwrapped long lines.
- **Line-number gutter width**: Compute gutter digit width dynamically from `total_lines.ilog10() + 1` (minimum 3–4 digits) so scrolling past line 1,000 or 1,000,000 stays crisp.
- **Smooth pixel scrolling**: Maintain `(top_line: usize, subline_y_offset_px: f32)` so mouse-wheel / trackpad scrolling feels modern without needing to lay out the entire document height upfront (with soft-wrap estimated height or wrap-disabled for huge files).

---

## 3. Syntax Highlighting: `syntect` + `two-face` vs `tree-sitter`

| Dimension | `syntect` + `two-face` | `tree-sitter` |
| :--- | :--- | :--- |
| **Mechanism** | TextMate `.sublime-syntax` regex grammars (Oniguruma or pure-Rust `fancy-regex`) | Incremental Generalized LR (GLR) Concrete Syntax Tree |
| **Language Breadth** | **Hundreds of languages out of the box** via `two-face` pre-compiled binary dumps (fast startup, no runtime YAML parsing) | Requires bundling/compiling per-language C/Rust grammar crates |
| **Binary & Memory Overhead** | Lower memory (no persistent full-file AST); small pre-compiled syntax pack | Higher memory (full AST per open highlighted tab) + C toolchain build complexity for grammars |
| **Edit Performance** | Sequential line-state machine; must re-run from nearest cached checkpoint | **Incremental**: re-parses only edited subtree |
| **Error Resilience** | Regex state can cascade-corrupt downstream if syntax is broken (until resync) | **High**: built-in error recovery |
| **Catastrophic Long Lines** | **Risk**: regex engines can stall on 1 MB minified lines unless line length is capped | **Risk**: initial cold parse of a 50 MB file can spike CPU/RAM |

### Recommended Highlighting Strategy for Zpad

Because Zpad explicitly **is not an IDE** (no semantic refactoring, AST-based code folding, or LSP), **`syntect` + `two-face`** (with `fancy-regex` if we want zero C/Oniguruma dependencies, or Oniguruma benchmarked against `fancy-regex` for speed) gives Notepad++-level language breadth with minimal binary bloat.

**Mandatory Safeguards (`zpad-highlight`):**
1. **File-size circuit breaker**: Automatically disable syntax highlighting (default plain-text + optional manual override warning) above e.g. **`10 MB`** or **`200,000` lines**.
2. **Line-length circuit breaker**: Skip highlighting any line exceeding e.g. **`4,096` bytes** (prevents minified JS/JSON regex stalls).
3. **Chunked state checkpointing**: Cache `syntect::parsing::ParseState` every e.g. `256` lines so jumping to line `45,000` in a 5 MB file only re-lexes at most `256` lines + viewport, never lines `0..45,000`.
4. **Async background checkpointing**: Warm state checkpoints off the UI thread; if a checkpoint isn't ready yet during a fast scrollbar jump, render plain text immediately and repaint highlighted tokens when ready (zero frame drops).
