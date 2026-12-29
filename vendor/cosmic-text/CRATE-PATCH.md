# Crate patches to cosmic-text 0.12.1

- `src/shape.rs` (marked `Crate patch`): the width of each glyph is rounded down to a 64th of a pixel, as Qt does, so that a line of text is as wide as in Kate.
- `src/lib.rs`: compiler warnings are silenced; this is library code.
- `Cargo.toml`: the parts for tests, benchmarks and examples are removed, along with those folders.
