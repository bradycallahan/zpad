# Zpad Documentation & Research Index

This directory captures Zpad's brand identity, design system, architecture decision records, ecosystem benchmarks/trade-offs, and Windows platform traps so multiple agents can build Zpad coherently without re-litigating foundational choices.

## Core Governance & Design Docs

- **[DESIGN_SYSTEM.md](DESIGN_SYSTEM.md)** — Brand identity, *Zpad Slate* (dark) and *Zpad Paper* (light) color tokens, typography scale, chrome density, and interaction principles.
- **[DECISIONS.md](DECISIONS.md)** — Architecture Decision Records (`ADR-001`..`ADR-005`) capturing stack and design choices.
- **[NPP_FEATURE_INVENTORY.md](NPP_FEATURE_INVENTORY.md)** — Master Notepad++ feature parity inventory and implementation checklist.

## Research Documents

1. **[01 — GUI Framework Evaluation](research/01-gui-framework-evaluation.md)**
   Compares `gpui` + `gpui-kit`, `iced` + `cosmic-text`, `eframe`/`egui`, and `xilem`/`masonry` across Windows rendering, IME, high-DPI, AccessKit, startup latency, binary footprint, and dependency weight.
2. **[02 — Text Buffer, Large Files & Encoding](research/02-text-buffer-and-large-files.md)**
   Evaluates `crop`, `ropey`, and `mmap` + line-index hybrids for 500 MB – multi-GB logs, non-UTF-8 fidelity (`encoding_rs` + `chardetng`), mixed EOL preservation, and ultra-long single lines.
3. **[03 — Text Shaping, Virtualized Rendering & Syntax Highlighting](research/03-shaping-rendering-and-highlighting.md)**
   Evaluates `cosmic-text` vs `parley` vs platform shaping, viewport-only layout rules, and `syntect` + `two-face` vs `tree-sitter` with large-file circuit breakers.
4. **[04 — Search, Transforms & Notepad++ Parity](research/04-search-transforms-and-npp-parity.md)**
   Covers zero-allocation regex search over ropes (`regex-cursor`), `grep-searcher` + `ignore` for Find-in-Files, column/multi-cursor invariants, line operations, formatters, file watching + tail mode, line marking, and diffing (`similar` / `imara-diff`).
5. **[05 — Scratchpad Persistence, IPC & Windows Integration](research/05-persistence-ipc-and-windows.md)**
   Specifies single-instance Named Pipes + foreground handoff (`AllowSetForegroundWindow`), crash-safe WAL persistence, portable vs AppData modes, and Windows 11 `IExplorerCommand` + MSIX Sparse Package shell integration.
6. **[06 — Proposed Workspace Architecture & Phased Roadmap](research/06-architecture-and-roadmap.md)**
   Defines the Cargo workspace (`zpad-core`, `zpad-session`, `zpad-highlight`, `zpad-ui`), trait boundaries, testing/benchmarking strategy, and Phase 1–3 milestones.

## Key Cross-Cutting Design Rules

- **Never flatten a rope to `String` for search or rendering.** Use chunk/slice iterators (`regex-cursor` / `crop::RopeSlice`).
- **Never shape or syntax-highlight offscreen lines.** All rendering and highlighting work scales with viewport height (~60–120 lines), never total file size.
- **Never block the UI thread on disk I/O, search, or large pastes.** Snapshot the buffer (`crop` CoW or background reader) and stream progress back over bounded channels.
- **Preserve bytes & encodings explicitly.** Do not silently convert `Windows-1252`, `UTF-16 LE`, or `CRLF` files without user awareness.
