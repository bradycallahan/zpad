# Zpad Multi-Agent Working Guide

> Read [README.md](README.md) and [docs/INDEX.md](docs/INDEX.md) before modifying architecture or initializing crates.

## 1. Non-Negotiable Product Boundaries

1. **100% Rust, native binary**: No Electron, Tauri, WebView, or embedded browser runtimes.
2. **Not an IDE**: No built-in LSP orchestration, DAP debuggers, extension marketplaces, or forced workspace/project-tree paradigm.
3. **Not a PKM / Knowledge Base**: No graph views, databases, or publishing pipelines.
4. **Windows-first, cross-platform clean**: Windows 11/10 is the primary target; keep Linux and macOS cleanly supported via platform-gated `#[cfg(windows)]` modules rather than spaghetti conditionals.
5. **Headless core separation**: Text buffers, cursors, undo/redo, search, transforms, and encoding live in `zpad-core` with zero GUI dependencies.

## 2. Repository Layout & Research Reference

- [README.md](README.md) — Project brief, philosophy, and alignment directive.
- [docs/DESIGN_SYSTEM.md](docs/DESIGN_SYSTEM.md) — **Brand Identity & Design System** (color tokens, typography, spacing, theme palettes, UX principles). All UI work must consume these tokens.
- [docs/DECISIONS.md](docs/DECISIONS.md) — Architecture Decision Records (ADRs) explaining stack and structural choices.
- [docs/NPP_FEATURE_INVENTORY.md](docs/NPP_FEATURE_INVENTORY.md) — **Master Notepad++ Parity Checklist** (`[x]`/`[~]`/`[ ]`). Check off completed items here as you ship features.
- [docs/INDEX.md](docs/INDEX.md) — Index of all architectural and ecosystem research (`docs/research/01..06`).
- [assets/README.md](assets/README.md) — Brand palette, icon geometry, and generated `.svg` / `.ico` / `.png` assets.

## 3. Multi-Agent Coordination Rules ("Play Nice")

- **One branch / worktree per agent task**: Prefer `agent/<agent-or-role>/<short-task>` (or dedicated `git worktree`) instead of concurrent uncoordinated edits on `main`.
- **Respect crate boundaries**: Keep changes scoped to the crate/module you own. Do not refactor unrelated crates unless coordinated.
- **Document as you iterate**: Whenever you introduce a new UI component, color token, interaction pattern, or architectural choice, update [docs/DESIGN_SYSTEM.md](docs/DESIGN_SYSTEM.md) or [docs/DECISIONS.md](docs/DECISIONS.md) alongside your code so other agents stay aligned.
- **Keep docs & code in sync**: Public structs, modules, and invariants in `zpad-core` / `zpad-session` must carry concise Rustdoc (`///`) comments.
- **Line endings & formatting**: `.gitattributes` enforces `LF` on `.rs`, `.toml`, `.md`, `.yml`, `.json` (and `CRLF` on `.ps1`/`.bat`/`.cmd`). Always run `cargo fmt --check` before committing once the Cargo workspace exists.
- **Test locally before pushing**: Never push broken builds or untested code to `main`. Every commit should pass `cargo test` (and `cargo clippy --all-targets`) locally.
- **Never rewrite shared history**: No `git push --force` on `main`. Use `git pull --rebase` (already enabled in local repo config).
- **Do not commit build artifacts**: `/target/`, `*.pdb`, `.env`, and editor scratch files are ignored via `.gitignore`. Keep `Cargo.lock` committed once initialized.

## 4. Local Windows Build Environment Note

Verified on this host (`rustc 1.99.1`, `cargo 1.99.1`, `x86_64-pc-windows-msvc`):
- Visual Studio 2022 Build Tools (`MSVC 14.44.35207`) and Windows SDK (`10.0.26100.0`) are installed at `C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools`.
- In restricted/sandboxed shells where `vswhere.exe` auto-discovery cannot find `link.exe`, initialize the MSVC environment before invoking `rustc` or `cargo`:

```powershell
cmd /c "call `"C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat`" >nul && cargo test"
```
