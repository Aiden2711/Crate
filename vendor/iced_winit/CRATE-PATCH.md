# Crate patches to iced_winit 0.13.0

Two changes, marked `Crate patch`:

- `src/program.rs`: a batch of events made only of key releases, with no message, asks for no redraw. Nothing on screen changes when a key is let go, and the extra frame cost about 5% of the work of each keystroke.
- `src/conversion.rs`: key presses that winit makes up when a window gets the focus are ignored. Winit reports every key that is already down, so arriving with Alt+Tab typed a Tab into the document.
