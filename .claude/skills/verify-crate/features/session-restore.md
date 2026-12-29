# Session restore

## Sub-features
Autosave of open files and cursor to `crate-last.katesession`, restore on a launch with no file arguments, session list on the welcome page.

## How to get to it (user POV)
Work on a file, close Crate, start it again.

## Driving it with crate-drive
Open a fixture, move the cursor, type something, `key ctrl+s`, `close`, `launch -Relaunch`, `shot`.
Proof: the same tab is open at the same line and column, and `crate-last.katesession` exists in the sessions folder.

## Gotchas
- Autosave is debounced 5 seconds; saving or closing the window writes it at once.
- Untitled documents are not saved in the session.
- Unsaved text is not stored; a restored file shows what is on disk.
