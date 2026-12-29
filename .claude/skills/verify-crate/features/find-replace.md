# Find and replace

## Sub-features
Find, Prev/Next, match case, the Mode list, Replace, Replace All (one undo step), Find All.

## How to get to it (user POV)
Ctrl+F (find) or Ctrl+R (with replace), or the `Editar` / `Edit` menu. Esc closes.

## Driving it with crate-drive
`key ctrl+f`, `type 'crate'`, `key enter`, `shot`. Then `key shift+enter` (previous match), `key esc` (one press closes).
Proof: matches are highlighted and the field is green (red without a match).
Replace: `key ctrl+r`, `type` the search text, `click` the replace field, `type` the replacement, then click the replace-all button; prove with the text on screen, one `ctrl+z` restoring it, and after `ctrl+s` the file on disk.

## Gotchas
- Ctrl+F and Ctrl+R focus the search field and select the old query, so typing replaces it. The replace field needs a click.
- Replace All has been driven; Replace (one match) has not.
