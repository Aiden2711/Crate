---
name: verify-crate
description: Drive the real Crate desktop editor (Crate.exe, iced GUI, Windows) with keyboard, mouse and screenshots to prove a behavior works. Use after changing crates/, or when asked to verify, reproduce or screenshot anything the user sees in Crate.
---

# Verify Crate

Crate is a native iced window with no accessibility tree and no automation port. The harness sends real Win32 input and captures the window. Windows only; nothing here has run on Linux.

**It takes over the keyboard and mouse.** Keys go to the focused window, so tell the user to keep hands off before driving. The script refuses to send unless Crate has focus, but anything the user types while Crate has focus lands in the test document. An unexplained character in a screenshot means exactly that: discard the run and redo it.

`cargo test --workspace` and `--self-test` cover core logic and startup. They do not prove UI behavior.

## Launch

From the repo root, in PowerShell:

```powershell
cargo build --release -p crate-app
```

```powershell
$d = '.\.claude\skills\verify-crate\scripts\crate-drive.ps1'
& $d launch -Run r1 -Fixture Cargo.toml -Open Cargo.toml
```

- `-Run` names the run; use a new name each time.
- `-Fixture` copies repo files into a scratch working directory. `-Open` takes paths relative to it, with optional `:line:col`. Without `-Open` you get the welcome page. Window titles read `Cargo.toml  - Crate`.
- Ready when it prints `launched pid=...`.
- Each run has its own `LOCALAPPDATA`, so the real Kate sessions are never read or written, and runs do not share state. Drive one run at a time, since focus is shared. The clipboard is shared too: copy, cut and paste overwrite the user's.

Teardown: `& $d cleanup -Run r1`.

## Doctor

```powershell
& $d doctor -Run r1
```

Checks that this run's process is alive and responding and that the exe is not older than the sources. Run it first whenever something looks off.

## Drive

```powershell
& $d key   -Run r1 end enter ctrl+s     # chords: ctrl/shift/alt + a-z 0-9 enter esc tab backspace delete space arrows home end pageup pagedown backtick
& $d type  -Run r1 'literal text # [ok]'
& $d click -Run r1 200 953              # pixel coordinates read off a screenshot; add right, double, triple or shift
& $d shot  -Run r1 01-name              # -> verify-evidence\r1\01-name.png
& $d maximize -Run r1                   # maximise the window
& $d close -Run r1                      # close the window like the user
& $d launch -Run r1 -Relaunch           # same working dir and sessions, no file args
```

Prefer shortcuts to clicks. Read every screenshot before the next step. Coordinates depend on display scaling (1600x1000 pixels for the 1280x800 window at 125%), so take them from the current shot, never from this file.

The Find bar, Quick Open, the terminal and folder search all focus their field, so just type.

With unsaved changes, `close`, Ctrl+W and the tab `×` show a Save / Discard / Cancel prompt inside the window: `key enter` saves, `key esc` cancels.

The interface follows the Windows display language; set `$env:LANGUAGE = 'de'` (or any code in `crates/crate-app/assets/i18n/`) before `launch` to test another. Messages show at the bottom right for 5 seconds; the status bar is hidden unless turned on in Preferences.

A running test window locks the exe, so run `cleanup` before `cargo build`.

Feature recipes are in [features/](features/README.md). Cover every entry point a feature lists.

## Evidence

Everything goes to `verify-evidence\<run>\` (git-ignored).

- Screenshot before the action and after it, showing the result.
- Check side effects on disk, not only on screen: the saved file under `$env:TEMP\crate-verify\<run>\work\`, the autosave under `...\localappdata\kate\sessions\`.
- `cleanup` copies both into `work-after\` and `sessions-after\` before deleting scratch.
- Drive the UI. Calling `crate-core` functions or editing the session file by hand is not proof of a user behavior.

## Cleanup

```powershell
& $d cleanup -Run r1
```

Stops only the process this run started (matched by PID, path and start time) and its children, removes scratch, keeps evidence. Run it after failed attempts too.
