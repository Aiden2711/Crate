# Vi mode

## Sub-features
Normal, Insert, Visual and Command modes, motions, counts, `dd`/`yy`/`p`, undo, `:w`, `:q`, `:<line>`.

## How to get to it (user POV)
Ctrl+Alt+V, Ctrl+Shift+V, or `Editar` / `Edit` > `Input Modes` > `Vi Input Mode`.

## Driving it with crate-drive
`key ctrl+shift+v`, `type 'ggdd'`, `shot`, `type ':w'`, `key enter`, `shot`.
Proof: the first line is gone on screen and in the fixture on disk, and the bottom right shows the mode.

## Gotchas
- `dd`, `G` and `:q!` have been driven; the rest has not.
- On layouts where `:` or `$` needs a modifier, check the screenshot shows the command arrived.
