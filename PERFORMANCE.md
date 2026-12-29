# Crate performance (2026-12-29)

Windows 11, release build, window of 1600x1000 pixels at 125% scaling.

## Version 0.1.0: opening a file

The released Windows program against Kate 25.12, each started on the same generated Python file, five times in
turn, middle value. "Text on screen" is the time from starting the process until a picture of its window shows
text (sampled continuously, so it can read a few tens of milliseconds late for both). Memory is read four seconds
later: working set, with private bytes in brackets. The windows open at each program's own size.

| | Crate | Kate |
|---|---:|---:|
| Text on screen, 50 KB (ms) | 127 | 1139 |
| Text on screen, 7.5 MB (ms) | 129 | 1185 |
| Memory, 50 KB (MB) | 32.2 (16.9) | 106.0 (45.0) |
| Memory, 7.5 MB (MB) | 39.9 (24.2) | 147.5 (86.4) |

The program is 9.98 MB and its zip 4.24 MB. The installed Kate package is 564 MB in 9,688 files.
Everything below was measured before the latest interface work.

## Against Kate

Installed Kate 25.12, started as a new anonymous window with its default settings. Every case was run three times
for each program with real keyboard and mouse input; the figures are the middle value. Word wrap is on in both, and
both windows are moved to the same place at the same size. Crate is as good as Kate or better in **156 of 165** cases
and behind in **9**.

Files: the same generated code as Python (50 KB, 2 MB, 7.5 MB) and as 50 MB of plain text, plus one 2 MB JSON line.
Python is used because Kate asks to start the Rust language server for `.rs` files, and that prompt takes the
keyboard. Each cell is **Crate / Kate**. Bold marks where Kate is lower.

Processor time per action, in milliseconds:

| | 50 KB | 2 MB | 7.5 MB | 50 MB text | 2 MB line |
|---|---:|---:|---:|---:|---:|
| Type at the top | 4.0 / 5.7 | 4.0 / 5.9 | 3.9 / 5.8 | 2.2 / 2.6 | 2.7 / 28 |
| Arrow down | 3.8 / 6.3 | 3.7 / 6.6 | 3.8 / 6.5 | 3.8 / 5.4 | 3.0 / 33 |
| Page Down | 7.0 / 8.7 | 6.2 / 9.3 | 6.2 / 9.2 | 5.0 / 6.9 | 9.7 / 55 |
| Mouse wheel | 4.0 / 5.7 | 4.0 / 5.7 | 4.0 / 5.8 | 4.2 / 4.4 | 5.2 / 10 |
| Jump to end | 6.6 / 26 | 31 / 639 | 75 / 2361 | 6.6 / 8.6 | 28 / 390 |
| Type at the end | 3.6 / **3.1** | 2.9 / 3.2 | 3.6 / **3.2** | 2.5 / **1.8** | 2.1 / **1.4** |
| Page Up | 6.9 / 7.9 | 6.8 / 10 | 7.0 / 11 | 7.2 / 8.4 | 11 / 74 |
| Jump to start | 13 / 16 | 16 / 17 | 17.3 / **16.8** | 10 / **7.7** | 11 / 1629 |
| Save | 18 / 67 | 21 / 113 | 28 / 244 | 58 / 957 | 17 / 726 |
| Open the Find bar | 14 / 43 | 14 / 45 | 15 / 45 | 14 / 34 | 15 / **13** |
| Type in the Find bar | 2.9 / 8.3 | 4.4 / 26 | 9.1 / 58 | 32 / 145 | 12 / 35 |
| Find next | 2.1 / 8.5 | 2.0 / 29 | 2.7 / 124 | 2.3 / 557 | 1.2 / **0.6** |

Startup, idle and memory:

| | 50 KB | 2 MB | 7.5 MB | 50 MB text | 2 MB line |
|---|---:|---:|---:|---:|---:|
| Window appears (ms) | 427 / 972 | 386 / 970 | 382 / 973 | 384 / 952 | 389 / 973 |
| Processor goes quiet after launch (s) | 0.6 / 8.1 | 0.6 / 3.4 | 0.7 / 8.3 | 0.8 / 2.3 | 0.5 / 30 |
| Processor time in 5 s idle (ms) | 0 / 57 | 0 / 57 | 0 / 57 | 0 / 15 | 0 / 214 |
| Memory after opening (MB) | 33 / 98 | 35 / 109 | 41 / 139 | 85 / 360 | 34 / 116 |
| Memory after all the actions (MB) | 36 / 109 | 38 / 132 | 44 / 183 | 89 / 367 | 37 / 175 |

- **The nine where Kate is lower:** typing at the very end in four files, jumping to the start in two, and in the
  2 MB line opening the Find bar and Find next. All are within 3 ms. The ninth is not in the tables: after jumping to
  the start of the 2 MB file, Crate went quiet 109 ms later and Kate 107 ms, which is within the measuring step.
- **The 2 MB line flatters Crate.** Kate was still working up to 30 s after launch and after most actions, and that
  background work is counted in its figures for this file.
- **Three runs per case** is few. Differences under about 1 ms should not be read as real.

## How these figures are measured

Processor time is counted in processor cycles. Earlier comparisons used a clock that advances in 16 ms steps, so a
blinking text cursor could look like 0.5 s of delay. They also did not move Crate's window, so the pointer could miss
the text and the wheel figures were not reliable. Those earlier tables are replaced by this one.

## Latest changes

- **Screen areas to repaint** are found by skipping what two frames share at the start and end. Before, one shape
  added near the start of the mini-map had thousands of later ones repainted.
- **A huge line** no longer copies its colour list or recounts its brackets on every key. Typing at its end went
  from 4.3 ms to about 2 ms.
- **Letting a key go** no longer draws a frame, which saves about 5% of typing, arrows and scrolling
  (`vendor/iced_winit/CRATE-PATCH.md`).
- **Find with no matches** remembers that too. Before, each Enter searched the whole file again.

## Before the performance work

| Measure | Before | Now |
|---|---:|---:|
| Processor time per key, 2 MB Python | 180 ms | 3 ms |
| Processor time per key, 50 MB text | at least 776 ms | 2.5 ms |
| Time until a 50 MB file is usable | over 30 s | under 0.5 s |
| Memory, 7.5 MB Python | 332 MB | 42 MB |
| Processor time in 10 s idle, 2 MB file | 812 ms | 0 ms |
| Executable | 15.90 MB | 15.52 MB |

About 270 ms of each launch passes before the program's own code runs. An empty Rust program takes the same on
this PC, so it is not something Crate can change.

## Single operations

| Operation, 50 MB file | Before | After |
|---|---:|---:|
| Counting lines (ran several times per keystroke and redraw) | 78 ms | under 0.0001 ms |
| Find Next with unchanged text and query | rescans (about 92 ms) | reuses the result |

## What changed

- Counting lines read the whole file; it now reads the last byte.
- Highlighting copied and re-parsed the whole file on every key. It now re-parses only the edit, only around the
  view, just before the frame is drawn. In files over 512 KB it starts from a nearby top-level line, so colours deep
  in a file can be wrong inside a very long comment or string.
- Only the visible part of a line is laid out.
- The 120 ms redraw timer is gone; background work wakes the window when it has a result.
- Moving the mouse no longer rebuilds the window.
- Closed documents free their syntax tree. Saving no longer builds a second copy of the file.
- Rectangles and letters are copied straight into the frame instead of going through the drawing library's
  general routines. This is what made scrolling about 4x faster (`vendor/iced_tiny_skia/CRATE-PATCH.md`).
- One background thread (`smol`) replaced the multi-threaded `tokio` runtime; full link-time optimisation.
- Glyphs are blended four channels at once, and only changed areas are copied to the window.

## Why not 100x everywhere

- **Startup** is mostly Windows starting the program, creating the window and loading fonts.
- **Empty-window memory** is mostly the picture of the window (1600x1000 pixels is 6 MB per copy), fonts and
  Windows' own libraries. 100x less would be 0.3 MB.
- **Size**: about 9 MB is the syntax tables for the nine languages. 100x smaller would be 160 KB, which means no
  highlighting, no translations and a different GUI toolkit.
