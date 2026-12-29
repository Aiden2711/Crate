# Edit and save

## Sub-features
Typing, Enter, Tab indent, undo (Ctrl+Z) and redo (Ctrl+Y), save, modified marker.

## How to get to it (user POV)
Open a file and type. Save with Ctrl+S or the toolbar `Guardar` / `Save` button.

## Driving it with crate-drive
`launch -Fixture Cargo.toml -Open Cargo.toml`, `key end enter`, `type 'hello # 42'`, `shot`, `key ctrl+s`, `shot`.
Proof: the line is in `work\Cargo.toml`, the message at the bottom right reads `Guardado: <path>` / `Saved <path>`, and the repo's `Cargo.toml` is unchanged.

## Save prompt
With unsaved changes, `key ctrl+w` or `close`, then `shot`: the prompt names the document. `key esc` keeps it open, `key enter` saves and closes; for Discard, click it.
Proof: the file on disk changed after Save and did not after Discard.

## Gotchas
- Saving a document with no path (Ctrl+N) opens a native Save dialog, a separate window the harness does not drive. The same goes for Ctrl+O. Use `-Open` with a path instead.
- AltGr characters are sent with the right Alt key. Sent as Ctrl+Alt with left Alt, Crate treats them as shortcuts and drops them.
