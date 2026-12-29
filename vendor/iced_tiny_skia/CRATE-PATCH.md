Copy of `iced_tiny_skia` 0.13.0 (MIT) with these changes, all marked "Crate patch":

- `src/engine.rs`: SVGs were scaled by the display scale twice, so at anything but 100% they were
  misplaced and blurry.
- `src/vector.rs`, `Cargo.toml`: system fonts are not loaded for SVGs; the icons contain no text.
- `src/text.rs`: glyphs are blended straight into the frame instead of through `draw_pixmap`, which
  made most of the cost of scrolling.
- `src/engine.rs`: plain solid rectangles are filled directly instead of through `fill_path`.
- `src/window/compositor.rs`: only the changed areas are copied to the window.
- `src/scroll.rs`, `src/window/compositor.rs`: a widget can say its content only moved up or down;
  those pixels are moved and only the new rows are painted.
- `src/window/compositor.rs`: repaint areas are rounded out to whole screen pixels, so that edge
  pixels are not blended over themselves.
- `src/layer.rs`: two pieces of text count as unchanged only if their words and styles match. The
  library compared sizes alone, which left old text on screen.
- `src/dwrite.rs`, `src/text.rs`, `src/layer.rs`, `Cargo.toml`: on Windows, text is drawn by DirectWrite with
  ClearType, the way Qt draws it for Kate. Where ClearType is off, and for colour, embedded or slanted
  fonts, the library's own drawing is used. Letters may paint two pixels past their box.
- `src/engine.rs`: plain rectangles are rounded to whole screen pixels, like Qt.
- `src/vector.rs`: icons are placed and sized to the nearest whole pixel, and drawn at four times the
  size and averaged, for smoother edges.

When moving to a newer iced, check whether it fixes the first change and the text comparison in `src/layer.rs`;
the others are Crate's own and have to be carried over.
