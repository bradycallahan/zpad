# 01 — GUI Framework Evaluation (Windows-First Rust Desktop)

## Goal & Constraints

Zpad requires a native Rust desktop shell (no Electron/Tauri/WebView) that launches in tens of milliseconds, renders crisp monospace text at high DPI on Windows 11/10 (plus Linux/macOS), supports CJK IME composition, keeps idle CPU near zero, and allows a **custom virtualized editor canvas** (tabs, dockable find/replace & search-results panels, gutter, status bar, dark/light themes).

---

## Candidate Matrix (2026 Ecosystem State)

| Criterion | `gpui` + `gpui-kit` (`gpui-component`) | `iced` (`iced_wgpu` + `cosmic-text`) | `eframe` / `egui` (`wgpu`) | `xilem` / `masonry` (`vello` + `parley`) |
| :--- | :--- | :--- | :--- | :--- |
| **Paradigm** | Hybrid immediate element tree + retained entity state | Elm-style reactive (`State`/`Message`/`View`) | Immediate mode | Retained widget tree (`Masonry`) + reactive view tree (`Xilem`) |
| **Windows Backend** | Native Win32 + DirectWrite + DirectX 12 | `winit` + `wgpu` (DX12/Vulkan) | `winit` + `wgpu` (DX12/Vulkan) or `glow` | `winit` + `wgpu` (`Vello` GPU 2D compute) |
| **Text / Shaping** | Native platform shaping (DirectWrite on Windows) | `cosmic-text` (`HarfRust` + `swash` + `fontdb`) | Custom atlas (`epaint`) | `parley` (`HarfRust` + `Fontique`) |
| **Editor Readiness** | **Highest**: Built for Zed; rope/multi-cursor/editor idioms native to framework | **Moderate–Good**: Built-in `text_editor` widget, but large-file/multi-cursor requires custom canvas widget | **Low–Moderate**: `TextEdit` unsuitable for huge files/multi-cursor; requires custom canvas | **Alpha**: Multiline text maturing, APIs still breaking (`0.5.x` alpha) |
| **Windows IME** | Matured significantly (2025–2026 fixes for `WM_KEYDOWN`/`WM_CHAR`/pre-edit conflicts) | Good via `winit` `Ime` events + `cosmic-text` | Functional via `winit`, though candidate window tracking can lag immediate redraws | In progress alongside `Masonry` text input |
| **Accessibility** | Improving; less standardized than AccessKit | Partial/evolving | **Best**: First pure-Rust immediate-mode framework with AccessKit (note: tree diffing overhead on huge text) | First-class AccessKit integration |
| **Binary Size (LTO+strip)** | ~12 MB baseline | ~11 MB baseline | ~6–10 MB typical | Heavy shader/compute stack (`Vello`) |
| **Transitive Deps** | Heavy (~900 crates via `gpui-kit`) | Moderate–Heavy | Lighter | Heavy |
| **License** | Apache 2.0 (`gpui-kit`) / Zed `gpui` license | MIT | MIT / Apache 2.0 | MIT / Apache 2.0 |

---

## Deep-Dive Analysis

### Option A: `gpui` + `gpui-kit` (`gpui-component`)
- **What changed recently**: `gpui` spun out of Zed's monorepo into standalone crates, and Longbridge's `gpui-component` / `gpui-kit` umbrella crate provides 60–75+ production desktop components (tabs, dock layouts, split views, tables, command palettes, semantic theming, light/dark modes).
- **Why it fits Zpad**:
  - Designed from day one for GPU-accelerated 120 FPS text rendering, sub-pixel layout, and custom keybinding dispatch.
  - DirectWrite + DX12 on Windows avoids an extra `cosmic-text` shaping layer while matching Windows font rendering expectations.
  - Built-in dock/tab/split primitives map directly to Notepad++-style split views and bottom "Find Results" drawers.
- **Hidden costs**:
  - Steep learning curve around `Entity<T>`, `Context<T>`, `FocusHandle`, and `Render` traits.
  - Large dependency tree (~900 transitive crates) lengthens clean build times.
  - Historically macOS-first in Zed; Windows multi-window edge cases and DPI transitions must be tested early on target Windows 11 hardware.

### Option B: `iced` + Custom Virtualized `cosmic-text` Canvas
- **Why it fits Zpad**:
  - Pure-Rust Elm architecture produces clean, predictable state transitions and smaller conceptual surface area than `gpui`.
  - `iced` ships `text_editor` backed by `cosmic-text` (which works well for dialog inputs, find/replace boxes, and small files).
- **Hidden costs**:
  - Stock `text_editor` is **not** enough for Zpad's 500 MB log goal, column/block selection, or multi-cursor editing; Zpad would still need a custom `iced::widget::canvas` or custom `Widget` implementation (similar to `iced-code-editor`) for the main editor viewport.
  - Elm `Message` routing for 120 Hz mouse-drag selection, IME pre-edit, and scroll-wheel momentum adds boilerplate compared to direct retained entity state.

### Option C: `eframe` / `egui`
- **Why it fits Zpad**:
  - Fastest path to menus, dockable panels (`egui_dock`), and settings dialogs with reliable AccessKit and multi-monitor DPI scaling.
- **Hidden costs**:
  - `egui::TextEdit` re-evaluates layout every painted frame; even with 2025 paragraph caching improvements (~1 MB docs), it is not built for 500 MB logs, multi-cursor, or column mode.
  - If you build a custom virtualized viewport widget inside `egui`, you bypass most of `egui`'s text benefits while keeping immediate-mode redraw/battery trade-offs and non-native look-and-feel.

### Option D: `xilem` / `masonry`
- **Verdict**: Architecturally compelling (`Vello` + `Parley` + `AccessKit`), but still explicitly alpha with breaking API churn (`0.5.0`). Not recommended for Zpad v1 unless we want to track upstream alpha releases.

---

## Recommendation

1. **Primary Candidate: `gpui` + `gpui-kit`** — Best alignment with a high-FPS native text editor (`zpad-ui` only; `zpad-core` stays 100% framework-agnostic).
2. **Pragmatic Fallback: `iced` + custom virtualized `cosmic-text` widget** — Lower framework lock-in and simpler Rust state model if `gpui` Windows build/ergonomics prove too heavy during a 2-day spike.
3. **Rule regardless of choice**: **Spike first before committing.** Build a 1-file prototype testing (a) cold start latency on Windows 11, (b) CJK IME composition, (c) multi-monitor DPI drag, and (d) 60+ FPS scrolling over a 500 MB buffer. Because `zpad-core` is decoupled, switching UI shells stays bounded to `zpad-ui`.
