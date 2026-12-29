<div align="center">

<img src="assets/icons/crate.png" alt="" width="128">

# Crate

### Kate's editing experience, at a fraction of the weight

**A 4 MB download that opens in a blink. Written in Rust, with no Qt and no KDE Frameworks.**

[![Licence: MIT or Apache-2.0](https://img.shields.io/badge/licence-MIT%20or%20Apache--2.0-blue)](#licence)
![Written in Rust](https://img.shields.io/badge/written%20in-Rust-b7410e)
![Windows and Linux](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux-444)
![Version 0.1.0](https://img.shields.io/badge/version-0.1.0-6b7280)

<table>
<tr>
<td align="center" width="25%"><h2>⚡ 0.13 s</h2>to text on screen<br><sub>Kate: 1.1 s</sub></td>
<td align="center" width="25%"><h2>🪶 32 MB</h2>of memory<br><sub>Kate: 106 MB</sub></td>
<td align="center" width="25%"><h2>📦 10 MB</h2>one program file<br><sub>Kate installed: 564 MB</sub></td>
<td align="center" width="25%"><h2>⬇️ 4 MB</h2>to download<br><sub>Windows zip</sub></td>
</tr>
</table>

<sub>Measured against Kate 25.12 on one Windows 11 machine. <a href="#speed-and-memory">Method and limits</a>.</sub>

[Download](https://github.com/Aiden2711/Crate/releases/latest) · [Speed](#speed-and-memory) · [Features](#what-you-get) · [Build it](#build-and-run) · [Shortcuts](#shortcuts) · [Limits](#what-is-not-there-yet) · [Licence](#licence)

<img src="docs/images/editor.png" alt="Crate editing a Rust file in its dark theme, with the Documents panel open" width="100%">

</div>

Crate is a lightweight reimplementation of [Kate](https://kate-editor.org), KDE's text editor. It keeps the layout,
menus, colours and keyboard shortcuts you know from Kate, and draws them with [`iced`](https://github.com/iced-rs/iced)
on the CPU, so there is no toolkit to install alongside it.

It is an independent project, not made or endorsed by KDE.

## A closer look

<table>
<tr>
<td width="50%"><img src="docs/images/menus.png" alt="The View menu with its Tool Views submenu open"></td>
<td width="50%"><img src="docs/images/light.png" alt="The light theme with the Symbols panel open"></td>
</tr>
<tr>
<td align="center"><b>Kate's menus</b>, entry by entry</td>
<td align="center"><b>Breeze Light</b> and the symbol outline</td>
</tr>
<tr>
<td colspan="2"><img src="docs/images/replace.png" alt="The Replace bar with matches highlighted in the text"></td>
</tr>
<tr>
<td colspan="2" align="center"><b>Find and Replace</b> with plain text, whole words, escape sequences and regular expressions</td>
</tr>
</table>

## What you get

| | |
|---|---|
| **Editing** | Tabs, split views, word wrap, undo and redo, bookmarks, marks on changed lines, comment and case tools, an optional Vi mode |
| **Finding** | Find and Replace bars, search across open files or a folder, Quick Open, go to line, matching bracket |
| **Editing** | Multiple cursors, code folding, completion from the words in the file, automatic indentation (newer than the 0.1.0 download) |
| **Code** | Highlighting for Rust, C, C++, Python, JavaScript, TypeScript, JSON, TOML and Markdown, in Kate's styles; a mini-map |
| **Tools** | Side panels for documents, project, Git status and symbols; a command runner; an LSP client for diagnostics; plugins |
| **Kate files** | Reads and writes `.katesession`, `.kateproject`, `.kateconfig` and `kate:` modelines |
| **Languages** | The interface follows your system in 85 left-to-right languages, using Kate's translations where Kate has them |
| **Files** | Keeps the byte order mark and line endings it found, and saves through a temporary file |

## Build and run

You need a recent stable [Rust](https://rustup.rs) toolchain.

```sh
git clone https://github.com/Aiden2711/Crate.git
cd Crate
cargo run --release -p crate-app
```

The program lands in `target/release/` as `Crate` (`Crate.exe` on Windows). Open files from the command line, with an
optional line and column:

```sh
Crate src/main.rs:42 README.md
```

<details>
<summary><b>Make installable packages</b></summary>

<br>

Windows 10/11 (needs the Windows SDK), giving a portable zip in `dist/`:

```powershell
powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
```

Linux `.deb`, `.rpm`, Arch and Flatpak packages, built in Docker:

```sh
bash packaging/linux/build.sh
bash packaging/linux/test.sh
```

</details>

## Shortcuts

Shortcuts are Kate's, and each menu entry shows its own.

| Keys | Does |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>N</kbd> · <kbd>O</kbd> · <kbd>S</kbd> · <kbd>W</kbd> | New, open, save, close |
| <kbd>Ctrl</kbd>+<kbd>F</kbd> · <kbd>R</kbd> · <kbd>H</kbd> | Find, replace, find the selection |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F</kbd> | Search in files |
| <kbd>Ctrl</kbd>+<kbd>/</kbd> · <kbd>J</kbd> · <kbd>U</kbd> | Toggle comment, join lines, upper case |
| <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd> | Quick Open |
| <kbd>F4</kbd> · <kbd>F10</kbd> · <kbd>F11</kbd> | Terminal, word wrap, full screen |

## Speed and memory

Crate draws on the CPU and ships as a single program, so there is little to load and little to keep in memory.

**Opening a file**, version 0.1.0, middle value of five runs:

| | Crate | Kate 25.12 |
|---|---:|---:|
| Text on screen, 50 KB file | **0.13 s** | 1.14 s |
| Text on screen, 7.5 MB file | **0.13 s** | 1.19 s |
| Memory, 50 KB file | **32 MB** | 106 MB |
| Memory, 7.5 MB file | **40 MB** | 148 MB |

**Working in a 7.5 MB file**, measured before the latest interface work, three runs per case:

| | Crate | Kate 25.12 |
|---|---:|---:|
| Jump to the end of the file | **75 ms** | 2.4 s |
| Save | **28 ms** | 244 ms |
| Find next | **3 ms** | 124 ms |

Kate is still faster at a few actions, by up to about 3 ms. Kate also does far more than Crate, which is part of its
size. Full tables, method and limits are in [PERFORMANCE.md](PERFORMANCE.md).

## What is not there yet

- **Greyed out in the menus:** printing, block selection, spell checking, text to speech, most LSP actions (so
  completion does not understand the code), Git commit, push and pull, and replacing across files. The full list is
  in [docs/ROADMAP.md](docs/ROADMAP.md).
- **Terminal:** it runs one command at a time. Interactive programs such as `vim` do not work.
- **Fidelity:** the dark theme was compared with Kate at 125% display scaling on Windows. The light theme and other
  scalings were not.
- **Platforms:** Linux packages are tested in clean containers, not yet on a real desktop or Wayland.
- **Translations:** phrases that Kate does not have were machine-translated and need review by native speakers.

## Project layout

```text
crates/crate-core     text buffer, sessions, projects, search, LSP: no interface code
crates/crate-syntax   the highlighters
crates/crate-app      the window, menus and panels
vendor/               patched copies of iced_tiny_skia, iced_winit and cosmic-text
packaging/            Windows and Linux packages
```

Run the tests with `cargo test --workspace`. The design notes and development log are in [Crate.md](Crate.md).

## Licence

Crate's own code is available under either the [MIT licence](LICENSE-MIT) or the
[Apache License 2.0](LICENSE-APACHE), at your choice.

It also contains work by others, under their own terms: the Breeze icons and Kate's translations (LGPL), two files
ported from Kate (LGPL), and patched copies of three Rust libraries. The application icon is a variation on Kate's
logo and is not covered by the MIT or Apache licence. **[THIRD-PARTY.md](THIRD-PARTY.md)** lists every part.

Unless you say otherwise, a contribution you submit is licensed in the same two ways, without further conditions.

## Thanks

To the [Kate](https://kate-editor.org) and [KDE](https://kde.org) developers, designers and translators, whose editor
Crate learns from.
