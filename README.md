Zpad — Project Brief & Architectural Discovery

Repository: github.com/bradycallahan/zpad
Language: 100% Rust
Tagline: A modern, fast, zero-bloat Notepad++ alternative that doesn't try to be an IDE.

1. Core Philosophy & Why This Exists

Modern editors like VS Code and Zed are exceptional IDEs, but they are built around workspaces, project trees, Language Server Protocols (LSPs), Git staging, and heavyweight extensions. When a user simply wants to open a 500 MB log file, paste twenty temporary snippets into unsaved scratch tabs, run a regex find-and-replace, or transform raw text without creating a project folder, modern editors get in the way.
Zpad's mission is simple: Be an uncompromising, modern Notepad++ successor written in Rust—fast, native, self-contained, and deeply focused on raw text editing and scratchpad ergonomics.

Strict Non-Goals (What Zpad Will Not Be)

• Not an IDE: No built-in LSP orchestration, no debugging adapters, no bloated extension marketplace, no forced "Open Folder / Workspace" paradigm.
• Not a Knowledge Base / PKM: No Obsidian/Notion-style graph views, databases, or markdown publishing pipelines.
• Not Web-Wrapped: No Electron or WebView wrappers. Zpad must compile to a crisp, low-memory, instant-launch native Rust binary.

2. Initial Product Vision & Core Capabilities

These are our starting ideas—not rigid constraints. You should evaluate, refine, and prioritize them based on technical feasibility and UX impact:
1. Zero-Friction Scratchpad Persistence (The Killer Feature)
	• Unsaved tabs (Untitled 1, Untitled 2, etc.) must persist automatically across restarts and crashes without ever forcing the user to pick a filename or directory.
	• Instant startup: launching zpad or zpad <file> from the terminal or OS context menu should open in milliseconds.
2. Massive File & Log Handling
	• Opening multi-hundred-megabyte or multi-gigabyte log files, CSVs, and dumps without UI freezes, memory explosions, or disabling core features prematurely.
	• Fast search, filtering, and line-level navigation on huge buffers.
3. Built-In Power-User Text Utilities ("Batteries Included")
	• Unlike VS Code (which requires plugins for basic text manipulation), Zpad should ship with native, zero-config text tools:
		• Regex & multi-line Find / Replace (including "Find in All Open Tabs" and "Find in Files").
		• Column / Block selection mode and multi-cursor editing.
		• Line operations: sort (lexicographical, numeric, length), deduplicate, remove empty lines, trim whitespace, join/split lines.
		• Encoding & format conversions: Base64 encode/decode, URL encode/decode, Hex view/conversion, JSON/XML pretty-print & minify.
		• Line ending (CRLF / LF) and character encoding (UTF-8, UTF-16, ANSI/Windows-1252) detection and conversion.
4. Clean, Modern Native UI
	• Classic utility clarity (tab bar, optional menu/toolbar, crisp monospace editor canvas, line-number gutter, rich status bar) with modern polish, smooth scrolling, and dark/light themes.

3. Preliminary Technical Thoughts (Subject to Your Research)

To achieve Notepad++'s utility with modern Rust performance, the architecture needs clean separation between the headless core editor engine and the GUI shell:
• Text Buffer / Rope: ropey (or a custom piece-table / rope hybrid) for \(O(\log N)\) edits and low-overhead handling of massive files.
• Text Shaping & Layout: cosmic-text or parley (or framework-native shaping) to handle Unicode, ligatures, fallback fonts, DPI scaling, and smooth scrolling properly.
• Syntax Highlighting: syntect (Sublime Text .sublime-syntax definitions—lightweight, self-contained, hundreds of languages out of the box) or tree-sitter for incremental parsing.
• GUI Framework Candidates (Needs Evaluation):
	• eframe / egui (wgpu backend): Immediate-mode, fast iteration, built-in docking/tabs ecosystem, minimal borrow-checker friction, solid accessibility (AccessKit).
	• gpui / gpui-component (gpui-kit): Zed's standalone GPU-accelerated Rust UI framework (120 FPS batched rendering, purpose-built for text/code editors), though younger outside Zed's monorepo.
	• iced: Pure Rust Elm-architecture retained-mode GUI; clean state model, though custom text canvas work can be heavier.

4. Your Directive as the Coding Agent

Do not immediately generate boilerplate code. Before initializing Cargo.toml or writing UI scaffolding, perform deep research and weigh in as a technical co-architect:
1. Research the Current Rust GUI & Text Ecosystem:
	• Compare eframe/egui, gpui (gpui-kit), and iced specifically for building a high-performance desktop text editor on Windows (primary target) as well as Linux/macOS.
	• Evaluate text rendering/editing crates (cosmic-text, parley, ropey, syntect vs tree-sitter) and known pitfalls (IME input, clipboard handling, high-DPI scaling, massive-file virtualized scrolling).
2. Critique & Refine the Product Plan:
	• Tell me what you think of these ideas. What did we miss that makes Notepad++ irreplaceable? What hidden traps (like huge-file syntax highlighting bottlenecks or Windows shell integration) should we design around from Day 1?
3. Propose the Architecture & Phased Roadmap:
	• Recommend the exact crate stack with clear trade-offs.
	• Propose a clean workspace/module layout (zpad-core vs zpad-ui so the text engine is testable independent of the GUI).
	• Outline a realistic Phase 1 MVP (window, tabs, rope buffer, session persistence, status bar) followed by Phase 2 (find/replace, syntax highlighting, text transforms).
4. Wait for Alignment:
	• Present your research findings, architectural recommendations, and open questions first so we can lock in the stack together before scaffolding the repo.
