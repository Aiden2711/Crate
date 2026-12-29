# Crate — Context, Architecture & Progress Document

> **Crate** (`Crate.exe`) is a lightweight, cross-platform Rust port of the **Kate** text editor targeting **Windows 11** (`x86_64-pc-windows-msvc`) and **Linux / Arch-based distros such as CachyOS** (`x86_64-unknown-linux-gnu`, Wayland and X11).
>
> Upstream Kate source used as reference (kept untouched, ignored by Git): `Kate Source Code/kate-master/`

---

## 1. What Crate Is (and What `kate-master` Actually Contains)

A core architectural finding from auditing `Kate Source Code/kate-master/CMakeLists.txt`:

- **`kate-master` is mostly the application shell, not the text editor engine.**
  - Inside `kate-master`: `apps/lib/` (`kateprivate`, ~35.8k LOC), `apps/kate/` (618 LOC), `apps/kwrite/` (147 LOC), and `addons/` (38 optional plugins, 37 unconditional + `acpclient` gated by `ENABLE_ACP_CLIENT=OFF`).
  - Outside `kate-master` (linked via Qt6 / KF6): `KF6::TextEditor` (7.60 MB DLL — text buffer, undo/redo, encoding detection, atomic saves, `.kateconfig` & modelines, Vi mode, find bar, gutter/minimap, completion, word wrap) and `KF6::SyntaxHighlighting` (2.94 MB DLL — ~350 QRC-embedded XML grammars, themes, code folding).
- **Crate** replaces the Qt6/KF6 stack with pure Rust (`crop::Rope`, `iced` 0.13 with `tiny-skia` CPU rendering + `cosmic-text` HarfBuzz shaping) and its own highlighters, shipping as a **single executable** with **zero Qt6/KF6/Kate DLL dependencies**.

### Product Decisions Locked In

| Decision | Choice |
|---|---|
| Add-ons scope | **All** (headline tools shipped in Slices 1–3 behind `PluginRegistry`; remaining niche Kate addons slot into the plugin system later) |
| Vi input mode | **Included** (`Normal` / `Insert` / `Visual` / `Command`) |
| Visual direction | **1:1 copy of Kate** (Breeze Dark & Light, layout, icons, menu order, Kate's own translations). Only the name and the icon are Crate's own |
| On-disk compatibility | **Exact upstream match** — lossless `.katesession` (INI), `.kateproject` + `.kateproject.local` (JSON), `.kateconfig` & `kate:` modelines |
| Extensibility | **Plugin system** — shared `KatePlugin` trait & serializable `PluginManifest`, with out-of-process JSON-lines `ExternalPlugin` loader |

---

## 2. Workspace Layout

```text
Crate/
  Cargo.toml                       # Workspace root (opt-level=3, lto=thin, strip=true, codegen-units=1)
  .gitignore                       # Ignores /target/, /Kate Source Code/, /verify-evidence/, *.tmp, *.swp
  Crate.md                         # This context document
  assets/
    crate.desktop             # Freedesktop entry for Linux / CachyOS
    icons/
      crate.png               # 512x512 transparent Bold Ember Gear icon
      crate.ico               # Multi-size Windows ICO (16..256)
      crate-64.rgba           # 64x64 raw RGBA embedded as runtime window icon
  .claude/skills/verify-crate/     # Drives the real window with keys, clicks and screenshots (Windows)
  tools/import_translations.py     # Rebuilds assets/i18n from Kate's source and an installed Kate
  packaging/                       # windows/build.ps1; linux/build.sh and test.sh (Docker)
  vendor/iced_tiny_skia/           # iced_tiny_skia 0.13.0: Windows text drawing, faster painting (see CRATE-PATCH.md)
  vendor/iced_winit/               # iced_winit 0.13.0, Alt+Tab fix (see CRATE-PATCH.md)
  vendor/cosmic-text/              # cosmic-text 0.12.1, letter widths like Qt (see CRATE-PATCH.md)
  Kate Source Code/kate-master/    # Read-only upstream reference
  crates/
    crate-core/                    # Pure Rust core (zero GUI deps; fast tests)
      src/
        lib.rs                     # Public exports
        buffer.rs                  # TextBuffer (crop::Rope), BOM/EOL, atomic save, snapshot undo/redo
        config.rs                  # EditorConfig (.kateconfig hierarchy + kate: modelines)
        ext_plugin.rs              # Out-of-process JSON-lines ExternalPlugin + directory loader
        find.rs                    # Single-file find (literal/regex/case) + single-undo Replace All
        fuzzy.rs                   # Exact port of Kate's kfts_fuzzy_match.h scorer
        git.rs                     # git diff -U0 gutter markers + git blame --porcelain parser
        lsp.rs                     # Stdio JSON-RPC LSP client (Content-Length framing + diagnostics)
        marks.rs                   # Lines changed since opening, and saved since
        plugin.rs                  # PluginManifest, KatePlugin trait, PluginRegistry, Diagnostic
        project.rs                 # .kateproject + .kateproject.local deep merge (bool or 0/1 ints)
        search.rs                  # Folder search (memchr/regex, skips VCS/build dirs & binaries)
        session.rs                 # Lossless .katesession INI reader/writer + percent-encoding
        urlinfo.rs                 # Port of apps/lib/urlinfo.h (:line[:col], ?line=, +N, Win drive norm)
        vi.rs                      # Vi modal state machine
        workspace.rs               # DocManager (1 doc -> N views), ViewSpace, SplitNode, LocationHistory
      tests/
        parity_tests.rs            # 19 unit, Kate-parity, and proptest property tests
        e2e_compat_tests.rs        # 8 E2E tests (real git, Python plugin/LSP, live rust-analyzer diagnostics, kate-master)
    crate-syntax/                  # Highlighting with Kate's styles, written for Crate (9 languages)
      src/lib.rs                   # Style, Lexer, SyntaxCache, LangId, rainbow_brackets_for_line; code.rs, script.rs, markdown.rs
    crate-app/                     # iced 0.13 desktop shell (binary: crate)
      Cargo.toml                   # Default tiny-skia; optional wgpu feature flag
      assets/i18n/                 # Kate's translations, one .tsv each (LGPL); extra/ holds Crate's own
      assets/icons/                # Breeze SVG icons (LGPL, see LICENSE.md) and Crate's own icon; 16/ 22/ 32/ 48/ by drawn size
      src/
        main.rs                    # App state, messages, shortcuts, autosave, save prompt, LSP/Git/plugin wiring
        ui.rs                      # All drawing: menu bar, toolbar, tabs, side bars, editor, welcome page
        menu.rs                    # Kate's 11 menus, entry by entry, and their shortcuts
        commands.rs                # What the menus' commands do
        panels.rs                  # The side and bottom tool views
        minimap.rs                 # Scrollbar mini-map, drawn pixel by pixel as Kate does
        icons.rs                   # Embedded icons and file-type lookup
        i18n.rs                    # Picks the language and translates; LANGUAGE=de overrides the system's
        languages.rs               # Generated list of the embedded translations
        prefs.rs                   # %LOCALAPPDATA%\crate\crate.conf: recent files, theme, view options
        theme.rs                   # BreezePalette::DARK / LIGHT + syntax, git, diagnostic tokens
        terminal.rs                # Bottom shell runner (shortcut: piped cmd/sh, not full ConPTY/VT100)
```

---

## 3. Implemented Features

### Interface (copy of Kate)
- **Same layout as Kate**, measured from screenshots at 125% scaling: menu bar, toolbar, side bar, tool views, tabs, path bar, gutter, mini-map and bottom bar.
- **Kate's menus entry by entry**, with icons, submenus, check boxes and translated shortcuts. What Crate cannot do is greyed out, never faked: printing, multiple cursors, block selection, code folding, spelling, completion, text to speech, the configuration dialogs other than Crate's own, and most LSP actions.
- **Tool views as in Kate**: no title bars, each with its own toolbar or filter. Search in Files looks in the open files (the default), the current file or the folder. Git's Commit, Push and Pull, and replacing across files, are greyed. The terminal keeps its input line (Ctrl+Up / Ctrl+Down step through earlier commands).
- **Changed lines** are marked orange in the gutter and mini-map, green once saved, for files with a path.
- **Welcome page** when nothing is open: new/open buttons, recent documents, saved sessions, help links (they go to Kate's site and handbook).
- **Status bar is hidden by default**, as in the reference screenshots. Menu bar, toolbar, tabs, path bar, side bars and each tool view's button can be hidden.
- **85 translations**: all of Kate's left-to-right languages. Crate follows the Windows display language, then the user's next preferences, then English. Arabic, Persian, Hebrew and Uyghur are left out because they need a right-to-left layout.
  - Kate's wording always wins. The rest are Crate's own additions in `assets/i18n/extra/`.
  - **The additions are machine-written and have not been reviewed by native speakers.** Menu entries added since have Kate's translations where Kate has one and are otherwise English.
  - Count messages read "Files saved: 2", so no language needs plural forms.
- **Narrow windows**: the toolbar drops to icons when its labels do not fit, the Replace bar moves its buttons to a second row, and the window cannot be made narrower than the menu bar.
- **Save prompt**: closing a modified document or the window asks Save / Discard / Cancel (Enter saves, Esc cancels). It is drawn inside the window because the native `rfd` message box was created but never became visible, which froze the app.

### Core Editor & Buffers
- **`crop::Rope` document buffer** with O(1) snapshot undo/redo (`max_undo = 512`) and native UTF-16 column conversion (`byte_to_utf16_col`) for LSP compatibility.
- **Standardized line-count contract** matching `KTextEditor` (empty buffer = 1 line; trailing `\n` adds final empty line).
- **Encoding & line-ending preservation**: detects UTF-8 BOM, `LF` / `CRLF` / `CR`, and handles invalid UTF-8 lossily without panics; writes atomically via temp sibling + `sync_all()` + rename.
- **Multi-view architecture (`DocManager` + `ViewSpace` + `SplitNode`)**:
  - 1 `Document` shared across N `ViewSpace` panes; normalized URL deduplication (including Windows drive-letter casing).
  - Recently-closed URL stack (untitled docs excluded).
  - Recursive horizontal/vertical splitter tree with automatic single-child collapse on close.
  - Optional LRU tab-bar limit (`visible_tabs`).
  - Per-`ViewSpace` `LocationHistory` capped at **50** entries, ignoring moves within `viewport_lines` or external jumps, pruning closed docs. The app also records where a jump started, so Back returns there.
- **Mouse & keyboard editing**:
  - Click-to-place cursor and multi-line drag selection, `Shift+Arrow`/`Home`/`End`/`PageUp`/`PageDown`, `Ctrl+A`/`C`/`X`/`V` via `iced::clipboard`.
  - Virtualized viewport rendering: only the lines that fit the pane are drawn.
- **Find and Replace bars** (`Ctrl+F` / `Ctrl+R`), as Kate's: match case, a Mode list (plain text, whole words, escape sequences, regular expression), previous / next, Find All and single-undo **Replace All**. The field turns green with a match and red without. Opening the bar focuses the field and selects the old query; Enter / Shift+Enter move between matches and Esc closes.
- **Vi Input Mode** (`Ctrl+Alt+V` or `Ctrl+Shift+V`): `Normal`, `Insert`, `Visual`, `Command` modes; `h`/`j`/`k`/`l`, `w`/`b`, `0`/`$`, `gg`/`G`, numeric counts, `i`/`a`/`I`/`A`/`o`/`O`, `x`, `dd`, `yy`, `p`, `u`, `Ctrl+R`, and `:w`, `:q`, `:wq`, `:q!`, `:<line>`.

### Syntax Highlighting & Code Features
- **9 languages**, highlighted by Crate's own rules so that each letter gets the style Kate gives it: Rust, TOML, JSON (including `.kateproject` files), C, C++, Python, JavaScript, TypeScript and Markdown. Checked letter for letter against the samples in `crates/crate-syntax/tests/kate/`. Kate's XML rule files are not bundled because their licences are mixed.
- **`SyntaxCache`** reads from the top of a small file, or from a safe starting point near the view in a large one. Lines over 16 KB and views over 256 KB are not coloured.
- **`rainbow-parens`** depth colorization across `(`, `[`, `{`. Off by default, as in Kate.
- **Bookmarks** (`Ctrl+B`): gutter dots and sidebar jump list.

### Kate Compatibility & CLI
- **`.katesession` INI** (`session.rs`): lossless read/write preserving section order and unknown Kate plugin keys, percent-encoding preserving `.`, atomic saves, standard OS location (`%LOCALAPPDATA%\kate\sessions` / `$XDG_DATA_HOME/kate/sessions`).
- **Session auto-save & restore**: 5-second debounced autosave to `crate-last.katesession` (immediate flush on save, document close and window close); restored on launch when no file args, `--new`, or `--self-test` are passed.
- **`.kateproject` + `.kateproject.local`** (`project.rs`): recursive deep JSON merge (`json_merge`), preserving unknown addon keys, accepting both booleans and `0`/`1` integers for `git`, `recursive`, and `hidden` (matching upstream `kate-master/.kateproject`).
- **`.kateconfig` & `kate:` modelines** (`config.rs`): walks parent dirs root-to-leaf, then scans first/last 10 lines for `indent-width`, `tab-width`, `replace-tabs`, `bom`, `eol`, `word-wrap`, `word-wrap-column`, `remove-trailing-spaces`, `indent-mode`, and `syntax`. Drives Tab behavior and status-bar display.
- **Quick Open** (`Ctrl+Alt+O` or `Ctrl+P`): exact integer port of Kate's `kfts_fuzzy_match.h` scorer + `:line[:col]` jump suffix. It searches only documents that are already open, not files on disk.
- **CLI arguments (`UrlInfo`)**: existing-path-first resolution, `:line[:col]` suffix, `?line=&column=` query params (preserves remote URLs like `sftp://...:100:1` per Kate bug 487151), leading `+N` when `>= 2` args, `--new`, and `--self-test`. Non-existent local paths (e.g. `new_file.rs:10`) open an empty buffer backed by that path ready to save.

### External Tools & Plugin System
- **Git blame** (`git.rs`): runs `git blame -L <l>,<l> --porcelain` off-thread and shows the active line in the status bar. The gutter marks lines changed since opening, as Kate does, not Git differences.
- **LSP stdio client** (`lsp.rs`): `Content-Length` JSON-RPC framing (32 MB cap), background reader thread, `initialize`/`initialized`/`didOpen`/`didChange`/`didSave`/`shutdown`, `publishDiagnostics` (with Windows drive-letter URI normalization + upstream `source` preservation) rendered as `!` gutter markers (error red / warning amber). `LSP Client > Start LSP Server` launches `rust-analyzer`, `pyright-langserver`, `typescript-language-server`, or `clangd`.
- **Plugin system** (`plugin.rs`, `ext_plugin.rs`):
  - 6 built-in plugins registered: `bookmarks`, `rainbow-parens`, `search`, `filetree`, `project`, `tabswitcher`.
  - Out-of-process JSON-lines `ExternalPlugin` (`{"method":"manifest"}` / `{"method":"command","id":"..."}`, 1 MB line cap, kill-on-drop), loaded from `Settings > Configure Crate`, reading `*.json` descriptors (`{"executable": "...", "args": [...]}`).
- **Embedded Terminal panel** (`terminal.rs`, `F4`, `` Ctrl+` `` or the `Terminal` button): bottom Breeze shell runner (`cmd /C` on Windows, `sh -c` on Unix) with persistent `cd` and a stop button while a command runs; `clear` empties it.
- **Folder Search** (`Ctrl+Shift+F`): `memchr`/`regex` walk skipping `.git`, `target`, `node_modules`, `.hg`, `.svn`, and binary files (NUL in first 4 KB).

---

## 4. Benchmarks & Empirical Stack Decisions

Host: **Windows 11 Home (Build 26200)**, **AMD Ryzen 5 3600 (6c/12t)**, **15.9 GB RAM**, **NVIDIA GeForce RTX 2060**, **rustc 1.99.1 (`x86_64-pc-windows-msvc`)**.

### UI / Rendering Stack Spike (1280×800, 80-line Unicode/ligature buffer)

| Stack | Stripped Bin | First Paint | Working Set | Private RAM | Shaping / Fallback |
|---|---:|---:|---:|---:|---|
| **Native Kate 25.12** *(baseline)* | 564.25 MB (9,688 files, 405 DLLs) | 2,074 ms *(warm 991–1,053)* | 96.1–97.0 MB | 41.7–42.6 MB | Full HarfBuzz + Qt6 |
| `winit` + `softbuffer` + `cosmic-text` | 2.38 MB | 90.8–125.2 ms | 26.8–27.4 MB | 13.4–13.5 MB | Full (`rustybuzz` + bidi + fallback) |
| **`iced` 0.13 (`tiny-skia` only)** ✅ | **3.57 MB** | **82.3 ms** | **29.4 MB** | **16.4 MB** | Full (`cosmic-text` built in) |
| `eframe` + `egui` 0.31 (`glow`) | 4.31 MB | 210.3–364.1 ms | 99.5–161.5 MB | 121.0–174.7 MB | Basic `ab_glyph` (no ligatures/bidi) |
| `iced` 0.13 (`wgpu` + `tiny-skia`) | 10.42 MB | 985.4–1,419.6 ms | 167.8–214.2 MB | 201.4–222.4 MB | Full (`cosmic-text` built in) |

> **Why `tiny-skia` default:** On Windows 11 + NVIDIA, initializing a GPU context (`wgpu` or OpenGL `glow`) adds **+105–205 MB private RAM** and **+130–1,300 ms startup** — making GPU-backed Rust GUIs heavier than Qt6 Kate. `wgpu` remains opt-in via `--features wgpu`.

### Text-Buffer Spike (50 MB Rust, 1M lines, 10 MB single line)
- **`crop::Rope` 0.4.3** (chosen) beat `ropey::Rope` 1.6.1 ~2× across load (**19.2 vs 36.9 ms** on 50 MB; **26.7 vs 53.4 ms** on 1M lines), memory (+55.0 vs +59.8 MB), Criterion `line→byte` (**28.7 vs 50.0 ns**), mid-file edit (**156.8 vs 337.4 ns**), and snapshot-undo RAM (**+3.6 vs +7.4 MB** per 1k edits). Both clone snapshots in ~10–18 ns.
- Flat `PieceTable` took **4.85 seconds** for 1k `line→byte` lookups on 50 MB; naive `String` took **2.28 ms per keystroke**.
- Search across 50 MB: `memchr::memmem` **3.41 ms**, `regex` **11.42 ms**.

### Syntax-Highlighting Spike (50k lines = 1.41 MB Rust)
- **`tree-sitter` 0.24** (chosen): **277.2 ms** full parse (5.10 MB/s), **13.5 ms** 1-char incremental reparse, **0.42 ms** 60-line viewport query.
- `syntect` 5.3 (`default-fancy`): **4,233.5 ms** (0.33 MB/s — **15× slower**; 100 KB single line took 291.8 ms).

### Current `crate` Metrics (Windows 11 & Linux `x86_64-unknown-linux-gnu`)
| Metric | Windows 11 (`x86_64-pc-windows-msvc`) | Linux `rust:slim` / `xvfb` (`x86_64-unknown-linux-gnu`) | Native Kate 25.12 (Win11) |
|---|---:|---:|---:|
| Binary size (release, stripped) | **15.52 MB** (single `.exe`) | **21 MB** (single ELF, w/ Kate UI) | 564.25 MB (9,688 files) |
| Startup (3 painted frames) | **95.0–123.5 ms** warm | **23.8–42.7 ms** (`xvfb` X11, w/ Kate UI) | 2,074 ms cold / 991 ms warm |
| Working Set / Private RAM | **30.5–31.0 MB / 14.9–16.0 MB** | *`mem_mb()` not yet reading `/proc/self/statm`* | 96.1 / 41.7 MB |
| Hard-linked runtime deps | Win32 OS DLLs + `vcruntime140` + UCRT (0 Qt6/KF6) | **`libc.so.6`, `libm.so.6`, `libgcc_s.so.1`, `ld-linux-x86-64`** (0 GTK/Qt6/KF6/GL/Vulkan!) | 405 DLLs |

*(On Linux, `rfd` 0.15 uses pure-Rust `ashpd`/`zbus` XDG Desktop Portal instead of hard-linking GTK3, and `winit` `dlopen`s Wayland/X11/`libxkbcommon` at runtime.)*

---

## 5. Development Progress Log

1. **Discovery & Spikes:** Audited `kate-master` boundary, all 38 addons, raw contracts, and 19 `apps/lib/autotests/` executables (+ 20 addon CTest targets). Measured native Kate 25.1201.11022.0 baseline and ran throwaway Rust spikes for buffer, syntax, and UI/shaping.
2. **Slice 1 (Core & Breeze Shell):** Built 3-crate workspace (`crate-core`, `crate-syntax`, `crate-app`), Rust syntax highlighting, Vi mode, Quick Open, split panes, bookmarks, rainbow parens, folder search, `.katesession`/`.kateproject`, and `PluginRegistry`. Fixed 3 bugs caught immediately by `proptest`/parity tests (`urlinfo.rs` URL scheme misparse, `project.rs` dotfile `.kateproject.local`, `buffer.rs` trailing multi-byte UTF-8 panic in `len_lines()`). Built at **6.94 MB**, 14/14 tests passing.
3. **Slice 2 (Engine Polish):** Added 8 more Tree-sitter languages (9 total) + async `SyntaxWorker`, `.kateconfig` & `kate:` modelines, single-file Find/Replace bar with single-undo Replace All, mouse click/drag selection + `Shift+Arrow` + clipboard, 5s debounced `.katesession` auto-save/restore, and duplicate `SELF_TEST_OK` fix. Built at **13.49 MB**, 18/18 tests passing.
4. **Slice 3 (External Tools & Plugin Host):** Added `git.rs` (gutter diff + blame), `lsp.rs` (stdio JSON-RPC client), `ext_plugin.rs` (out-of-process JSON-lines plugin loader), and `terminal.rs` (bottom shell runner) with **zero new Cargo dependencies**. Built at **13.84 MB**, 21/21 tests passing.
5. **Full Compatibility Test Pass & Bug Fix:** Added `e2e_compat_tests.rs`. Caught & fixed upstream `.kateproject` `"git": 1` integer-boolean bug in `project.rs`. Ran 8 live CLI smoke tests and PE DLL import audit.
6. **Cleanup & Live `rust-analyzer` Pass:** Fixed `.kateproject` / `.kateproject.local` JSON syntax detection, wired `TerminalPanel` `▲`/`▼` history controls (0 compiler warnings), added `DocManager::open_new_at_path` for non-existent CLI paths, installed `rust-analyzer 1.99.1`, added `LspClient::did_save` + URI drive-letter normalization in `parse_publish_diagnostics`, and verified live `initialize` → `didOpen` (`rustc` error) → `didChange`+`didSave` (cleared to `0`) against `rust-analyzer 1.99.1`. Current Windows state: **0 warnings, 29/29 tests passing**.
7. **Linux Docker Verification (`rust:slim`, `rustc 1.100.1`, `x86_64-unknown-linux-gnu`):** Compiled and passed **28/28 tests** on the first try with zero code changes (`8` E2E in 0.38s — `live_rust_analyzer_*` skipped without `rust-analyzer` installed, `18` non-Windows parity/`proptest` in 0.13s, `2` syntax in 0.21s), built a **19 MB** ELF linked only against `libc`/`libm`/`libgcc_s`/`ld-linux`, and passed all 3 headless X11 `xvfb-run --self-test` checks in **28.8–58.8 ms**. Caught 2 minor Linux lint notes (`unused import: normalize_url` in `#[cfg(not(windows))]` `parity_tests.rs`, `unused dependency sha1` in `crate-core/Cargo.toml`) and missing Linux `/proc/self/statm` in `mem_mb()`.
8. **Find Bar & GUI Verification Skill:** Ctrl+F / Ctrl+H now focus the search field, Enter / Shift+Enter move between matches and one Esc closes. Added the `verify-crate` skill, which drives the real window on Windows.
9. **Kate UI (1:1 copy):** Rebuilt the interface from two Kate screenshots; side by side, positions match within about 1–4 px. Added menus, welcome page, mini-map, Breeze icons, Spanish/English texts, recent files, Save As, go to line, zoom, Back/Forward, Git and Symbols panels. Fixed along the way: closing a modified document or window silently dropped its text; Ctrl+P and other shortcuts did nothing while a text field had focus; closing the window did not flush the session; Vi mode ignored Shift and AltGr, so `:` commands and `G` never worked; Back could not return to where a jump started. Windows state: **0 warnings, 37/37 tests passing**.
10. **Post-Kate-UI Cross-Platform Verification:** Windows passed **37/37 tests** (0 warnings) and 3 `--self-test` runs (**15.47 MB**, **95.0–123.5 ms**, **30.5–31.0 MB WS / 14.9–16.0 MB Priv**). Linux `rust:slim` (`rustc 1.100.1`, incl. `vendor/iced_tiny_skia` and `assets/`) passed **36/36 non-Windows tests** on the first try (`8` `crate-app`, `8` E2E, `18` parity/`proptest`, `2` syntax), built a **21 MB** ELF linked only against `libc`/`libm`/`libgcc_s`/`ld-linux`, and passed all 3 `xvfb-run --self-test` checks in **23.8–42.7 ms**.
11. **Kate's Translations:** Imported 85 left-to-right languages after a licence check, from Kate's source and from the KDE library files in the installed Kate 25.12 (KIO, Konsole and add-ons containing GPL code were not used). The language now follows the Windows display language instead of the regional format. Fixed non-Latin text showing as empty boxes, and columns too narrow for longer languages. Checked on screen: German, Japanese, Simplified Chinese, Hindi, Russian, Thai, Tamil and Spanish. Windows state: **0 warnings, 39/39 tests passing**, 15.68 MB. Not rebuilt on Linux since.
12. **Translation gaps and layout:** Added Crate's own translations for the phrases Kate lacks, removed stray shortcut letters from some non-Latin labels, made Spanish count messages safe for a count of one, and made the toolbar and find bar adapt to narrow windows. Windows state: **0 warnings, 39/39 tests passing**, 15.90 MB, `--self-test` 60–67 ms, about 30 MB WS. Not rebuilt on Linux since.
13. **Performance:** Measured against Kate 25.12 in 150 cases (five files, three runs each), Crate is as good or better in 125 (138 before word wrap): it uses a quarter to a third of the memory and saves, finds and jumps far faster. Kate is now faster at moving and scrolling by up to about 5 ms an action, and at typing in a 2 MB line. Full figures, method and limits in `PERFORMANCE.md`. The terminal no longer stops at the first non-UTF-8 byte. Windows state: **0 warnings, 43/43 tests passing** (including 2 in the patched renderer, `cargo test -p iced_tiny_skia`), 15.49 MB. Not rebuilt on Linux since.
14. **Long lines and deep files:** Added Dynamic Word Wrap (on by default, as in Kate) and sideways scrolling. Colouring deep in large files is now exact inside long comments and strings (`crates/crate-syntax/src/lex.rs` finds safe places to start parsing; a comment or string over 1 MB can still be wrong). Fixed clicking on text, which had never moved the cursor. **48/48 tests** on Windows. Wheel, Shift+wheel and drag-selection were checked on screen, and the full comparison with Kate was re-run. Linux has not been rebuilt.
15. **Drawing and huge lines:** The text area is one widget (`crates/crate-app/src/editor_view.rs`), scrolling moves the pixels already on screen, and editing a 2 MB line is about four to five times cheaper. Fixed old text staying on screen after a jump. Screenshots after moving pixels match a full repaint exactly. Linux has not been rebuilt.
16. **Measured against Kate again:** Crate is as good as Kate or better in **156 of 165** cases; the other nine are within 3 ms (`PERFORMANCE.md`). Fewer areas are repainted, key releases draw no frame (`vendor/iced_winit`), and empty search results are remembered. Clicking, dragging and the wheel were checked with real input. **53/53 tests** on Windows, 5 of them in the patched renderer.
17. **Packages:** The program is now `Crate.exe` (`/usr/bin/crate` on Linux). `dist/` holds a Windows 10/11 x64 zip (C runtime built in, no console window, icon and version details) and, for Linux x86_64, `.deb`, `.rpm`, Arch and Flatpak packages named `crate-editor`. The Linux program is compiled on Debian 11 and needs glibc 2.30 or newer. Each Linux package was installed in a clean container (Debian 12, Ubuntu 22.04, Fedora, Arch; Flatpak on Debian), passed `--self-test` and was screenshotted. Not tried: a real Linux desktop, Wayland, or an actual Windows 10 machine. Before releasing packages: replace the placeholder Flatpak ID `local.crate.Crate`, and consider signing the exe.
18. **Same pixels as Kate:** Compared with a maximised Kate at 125% scaling (dark theme, Spanish, one short untitled document), 3,618 of 3.6 million pixels differ, 455 of them clearly, and every measured element is in the same place. Text is drawn by Windows' DirectWrite as Qt does, icons are Kate's own artwork for each size, and line spacing, colours, keyword styles, path bar and mini-map follow Kate. Fixed: arriving with Alt+Tab typed spaces (reproduced with the old build, gone in the new one). Rainbow brackets are now off by default. Still different: some letters sit a sixth of a pixel off, long files look sharper in the mini-map because lines are left out rather than blended, and Kate's orange mark for changed lines is missing there. Menus, panels, the Find bar and the light theme were not compared with Kate pixel by pixel. **55/55 tests** on Windows, 6 of them in the patched renderer. All packages in `dist/` were rebuilt; each Linux package was installed in a clean container again and passed `--self-test`.
19. **The rest of the interface:** Highlighting rewritten to give Kate's styles (tree-sitter removed). The mini-map, changed-line marks, tab marks, wrapping and gutter follow Kate pixel for pixel; unwrapped code in the eight test files differs in no text pixel at 125%. All menus, the Find and Replace bars and the tool views were rebuilt and compared with Kate by screenshot. Shortcuts now come from the menu entries, so they are Kate's (`Ctrl+R` replaces, `Ctrl+H` finds the selection; `Ctrl+Y`, `Ctrl+P` and `Ctrl+Shift+V` still work). **Not compared with Kate:** the light theme (its colours come from Breeze's theme files), other screen scalings, and hovering, which the screenshot harness cannot drive. Menus, bars and panels were checked by eye, not pixel-counted.

---

## 6. Test Suite Overview

Run all automated tests:
```powershell
cargo test --workspace
```

- **`crates/crate-core/tests/parity_tests.rs` (19 tests):**
  `urlinfo_remote_and_line_col_contracts`, `urlinfo_windows_drive_normalization`, `kateproject_merge_with_local_preserves_unknown_keys`, `katesession_roundtrip_preserves_unknown_keys_and_percent_encoding`, `doc_manager_dedup_and_recently_closed_stack`, `location_history_cap_threshold_and_branching`, `split_tree_collapse_and_tab_limit_lru`, `fuzzy_match_prefers_boundary_and_consecutive_matches`, `vi_motions_edits_undo_and_command`, `search_folder_finds_literal_and_regex`, `plugin_registry_enable_disable_and_diagnostics`, `buffer_preserves_crlf_and_bom_roundtrip`, `kateconfig_hierarchy_and_modeline_override`, `find_and_replace_all_is_single_undo`, `git_diff_hunks_and_blame_parsing`, `lsp_framing_and_publish_diagnostics`, `external_plugin_rpc_validates_responses`, plus `proptest` invariants (`buffer_insert_undo_redo_roundtrip`, `remap_offset_stays_in_bounds`).
- **`crates/crate-core/tests/e2e_compat_tests.rs` (8 tests):**
  `real_upstream_kate_master_project_and_config_load`, `realistic_katesession_multi_splitter_roundtrip`, `real_git_repo_markers_and_blame`, `real_external_plugin_spawn_command_and_registry`, `real_lsp_stdio_handshake_and_diagnostics`, `live_rust_analyzer_initialize_if_installed`, `live_rust_analyzer_did_open_and_did_change_diagnostics` *(both verified live against `rust-analyzer 1.99.1`)*, `pathological_buffers_vi_counts_and_workspace_edge_cases`.
- **`crates/crate-syntax/src/lib.rs` (4 tests):**
  `all_nine_languages_load_and_highlight` (incl. `.kateproject` / `.kateproject.local`), `incremental_updates_match_a_fresh_parse`, `deep_in_a_large_file_only_a_window_is_parsed`, `long_comments_and_strings_stay_exact_deep_in_a_file`.
- **`crates/crate-app/src/wrap.rs` (4 tests):** where lines break, and converting between columns and screen cells.
- **`crates/crate-app/src/` (13 tests):**
  `git_status_reads_branch_renames_and_spaces`, `outline_finds_definitions`, `prefs_roundtrip_and_recent_order`, `every_interface_string_is_translated`, `fill_keeps_braces_inside_arguments`, `catalogs_only_translate_known_phrases_and_keep_placeholders`, `language_tags_find_the_right_catalog`, `the_map_covers_the_whole_document`, `rows_of_half_pixels_move_by_whole_ones`, `untitled_documents_are_numbered_from_the_second`, `columns_and_positions_agree`, `lines_after_non_utf8_bytes_still_arrive`.

GUI checks on the real window (Windows only, takes over keyboard and mouse): see `.claude/skills/verify-crate/SKILL.md`.

### Build & Run Commands

Packages land in `dist/`:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

```bash
bash packaging/linux/build.sh   # needs Docker; on Windows use Git Bash
bash packaging/linux/test.sh
```
```powershell
cargo build --release -p crate-app
.\target\release\Crate.exe
.\target\release\Crate.exe path\to\file.rs:42
.\target\release\Crate.exe --new
.\target\release\Crate.exe --self-test Cargo.toml
```

### Keyboard Shortcuts
Kate's, as written beside each menu entry. The most used:

| Shortcut | Action |
|---|---|
| `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+W` | New / Open / Save / Close document |
| `Ctrl+Shift+S` / `Ctrl+L` / `F5` | Save As / Save All / Reload |
| `Ctrl+Z` / `Ctrl+Shift+Z` (or `Ctrl+Y`) | Undo / Redo |
| `Ctrl+F` / `Ctrl+R` / `F3` / `Ctrl+H` | Find / Replace / Find next / Find selected |
| `Ctrl+Shift+F` / `F6` | Search in Files / Next match |
| `Ctrl+/` / `Ctrl+J` / `Ctrl+U` / `Ctrl+Shift+U` | Toggle comment / Join lines / Upper / Lower case |
| `Ctrl+G` / `Ctrl+6` / `Ctrl+E` | Go to line / Matching bracket / Last edit |
| `Ctrl+Alt+O` (or `Ctrl+P`) | Quick Open (fuzzy match + `:line[:col]`) |
| `Ctrl+B` | Toggle bookmark |
| `F10` / `F11` / `F4` | Word wrap / Full screen / Terminal |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Larger / smaller / normal font |
| `Ctrl+M` | Show or hide the menu bar |
| `Ctrl+Alt+V` (or `Ctrl+Shift+V`) | Toggle Vi mode |

---

## 7. Known Shortcuts, Limitations & Unverified Areas

- **Terminal (`terminal.rs`):** Marked `shortcut:` — piped `cmd /C` / `sh -c` runner, not a full ConPTY / VT100 ANSI emulator. Interactive TUIs (`vim`, `htop`) and ANSI colors are not supported yet.
- **Long lines:** wrap by default (`View → Dynamic Word Wrap`, `F10`). Without wrapping, the view follows the cursor sideways and Shift+wheel or a touchpad scrolls; there is no horizontal scrollbar.
- **Scrolling vs Kate:** wheel and Page Down still take a few milliseconds more processor time than Kate, which moves the old pixels instead of redrawing them.
- **External plugin sandboxing:** `ExternalPlugin` spawns normal OS processes with the user's permissions (unlike WASM).
- **Binary size vs 12 MB goal:** removing the Tree-sitter C grammars made the Windows exe smaller; see the package in `dist/`.
- **Linux / Wayland & CachyOS desktop verification:** Build, all 28 non-Windows tests, `ldd` deps, and headless **X11 (`xvfb-run`)** `--self-test` are verified in `rust:slim` (`x86_64-unknown-linux-gnu`). Still unverified: real **Wayland** compositor fractional scaling/IME preedit on CachyOS, `mem_mb()` on Linux (currently returns `0.00`), and live `rust-analyzer` inside Linux.
- **Real upstream `.katesession` files:** Tested against realistic synthetic multi-window/splitter/stash fixtures; no local `%LOCALAPPDATA%\kate\sessions` files existed on this machine.
- **Remaining Kate addons:** Only the headline tools are wired today; niche addons from `kate-master/addons/` (e.g. `katesql`, `gdbplugin`, `format`, `snippets`, `kategpgplugin`, `konsole`, `preview`, `rbql`, `replicode`, `acpclient`, `deployment`) are deferred.
- **Interactive GUI LSP diagnostics:** Headless `LspClient` is verified end-to-end against live `rust-analyzer 1.99.1` (`initialize` → `didOpen` error → `didChange`+`didSave` clear), though starting the server from the GUI hasn't been visually automated.
- **Symbols panel:** a keyword scan of the text, not a real parser or LSP outline.
- **Icon and translation licences:** the Breeze icons and Kate's translations are LGPL while Crate is `MIT OR Apache-2.0`. Ship `assets/icons/LICENSE.md` and the `LICENSE.md`, `CREDITS.txt` and `LGPL-2.0-or-later.txt` in `assets/i18n/` with any release.
- **Translations:** Crate's additions need native-speaker review; plugin names stay in English. Most languages were checked by measuring text widths, not by eye.
- **Not driven in the GUI yet:** native Open / Save As dialogs, zoom, go to line, mini-map dragging, mouse hovering over menus, clicks on the new menus, bars and panels, and the Git panel inside a real repository.

---

## 8. Recommended Next Steps

1. **Custom `iced` editor widget:** Exact shaped glyph hit-testing in split panes, ligature/CJK/emoji cursor placement, smooth pixel scrolling.
2. **Cross-platform Linux CI (`.github/workflows/ci.yml`):** Automated `cargo test --workspace` + headless `--self-test` + `ldd` audit for both `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu`, producing release binaries.
3. **Full PTY terminal & richer IDE features:** `portable-pty` + `vte` ANSI terminal, LSP completion popup & hover tooltips, side-by-side diff view (`apps/lib/diff` parity), and optional Cargo feature flags for grammars/`wgpu`.
