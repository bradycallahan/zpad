# Zpad Brand & Icon Assets

## Design Rationale

The Zpad mark reflects the project's engineering guidelines in [../README.md](../README.md):
- **Zero-bloat utility clarity**: Simple, high-contrast geometry readable from `16×16` taskbar/tray icons up to `512×512` store/desktop tiles.
- **Dark & light surface legibility**: Encased in a dark slate squircle with a crisp rim stroke so it never disappears on either Windows 11 light taskbars or dark themes.
- **Instant visual metaphor**: Rounded sheet silhouette + left editor gutter hairline + Rust-orange dog-ear fold + geometric **Z** + active block cursor caret.
- **100% Rust, zero external bloat**: The raster PNGs and multi-resolution Windows `.ico` were generated deterministically by a pure-Rust (`std`-only) signed-distance-field (SDF) rasterizer with 4×4 supersampling, paired with a matching vector SVG source of truth.

## Color Tokens

| Role | Hex | Usage |
| :--- | :--- | :--- |
| Tile Background | `#1A2131` → `#0E121C` | Outer rounded squircle vertical gradient |
| Tile Rim | `#3E4E6E` → `#232C40` (63% alpha) | Outer edge definition on dark wallpapers |
| Sheet Surface | `#252F44` → `#1B2233` | Inner notepad page silhouette |
| Gutter Accent | `#4A5C80` (43% alpha) | Minimal vertical editor gutter line |
| Primary Mark (`Z`) | `#FFFFFF` → `#E2E8F4` | Bold rounded-cap geometric `Z` |
| Rust / Caret Accent | `#FF8A3D` → `#EA580C` / `#F97316` | Dog-ear corner fold & active editor caret |

## Asset Inventory

- `assets/zpad.svg` — Vector source of truth (`viewBox="0 0 1024 1024"`).
- `assets/zpad.ico` — Multi-resolution Windows icon embedding `16`, `24`, `32`, `48`, `64`, `128`, and `256` px PNG frames (for Win32 `.rc` embedding, shortcuts, and shell integration).
- `assets/icons/zpad-{16,24,32,48,64,128,256,512}.png` — Pre-rendered RGBA PNGs for window icons, MSIX `AppXManifest.xml` assets, Linux `.desktop` icons, and documentation.
