# Quick Open

## Sub-features
Fuzzy match on document title, `name:line` jump, `:line` in the current file.

## How to get to it (user POV)
Ctrl+P (also from inside a text field), Ctrl+Tab, or the lightning button at the right of the tabs. Enter accepts, Esc closes.

## Driving it with crate-drive
Open two fixtures, `key ctrl+p`, `type 'carg:3'`, `shot`, `key enter`, `shot`.
Proof: the matching tab is active and line 3 is highlighted.

## Gotchas
- Candidates are only the documents already open, not files on disk.
