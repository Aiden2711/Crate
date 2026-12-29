use crate::core::alignment;
use crate::core::text::Shaping;
use crate::core::{
    Color, Font, Pixels, Point, Rectangle, Size, Transformation,
};
use crate::graphics::text::cache::{self, Cache};
use crate::graphics::text::editor;
use crate::graphics::text::font_system;
use crate::graphics::text::paragraph;

use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::hash_map;

/// Crate patch: what text can paint. ClearType's coloured edges reach past the letters.
pub fn ink(bounds: Rectangle) -> Rectangle {
    Rectangle { x: bounds.x - 2.0, width: bounds.width + 4.0, ..bounds }
}

#[derive(Debug)]
pub struct Pipeline {
    glyph_cache: GlyphCache,
    cache: RefCell<Cache>,
}

impl Pipeline {
    pub fn new() -> Self {
        Pipeline {
            glyph_cache: GlyphCache::new(),
            cache: RefCell::new(Cache::new()),
        }
    }

    // TODO: Shared engine
    #[allow(dead_code)]
    pub fn load_font(&mut self, bytes: Cow<'static, [u8]>) {
        font_system()
            .write()
            .expect("Write font system")
            .load_font(bytes);

        self.cache = RefCell::new(Cache::new());
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &paragraph::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: Option<&tiny_skia::Mask>,
        transformation: Transformation,
    ) {
        use crate::core::text::Paragraph as _;

        let Some(paragraph) = paragraph.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            paragraph.buffer(),
            Rectangle::new(position, paragraph.min_bounds()),
            color,
            paragraph.horizontal_alignment(),
            paragraph.vertical_alignment(),
            pixels,
            clip_mask,
            transformation,
        );
    }

    pub fn draw_editor(
        &mut self,
        editor: &editor::Weak,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: Option<&tiny_skia::Mask>,
        transformation: Transformation,
    ) {
        use crate::core::text::Editor as _;

        let Some(editor) = editor.upgrade() else {
            return;
        };

        let mut font_system = font_system().write().expect("Write font system");

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            editor.buffer(),
            Rectangle::new(position, editor.bounds()),
            color,
            alignment::Horizontal::Left,
            alignment::Vertical::Top,
            pixels,
            clip_mask,
            transformation,
        );
    }

    pub fn draw_cached(
        &mut self,
        content: &str,
        bounds: Rectangle,
        color: Color,
        size: Pixels,
        line_height: Pixels,
        font: Font,
        horizontal_alignment: alignment::Horizontal,
        vertical_alignment: alignment::Vertical,
        shaping: Shaping,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: Option<&tiny_skia::Mask>,
        transformation: Transformation,
    ) {
        let line_height = f32::from(line_height);

        let mut font_system = font_system().write().expect("Write font system");
        let font_system = font_system.raw();

        let key = cache::Key {
            bounds: bounds.size(),
            content,
            font,
            size: size.into(),
            line_height,
            shaping,
        };

        let (_, entry) = self.cache.get_mut().allocate(font_system, key);

        let width = entry.min_bounds.width;
        let height = entry.min_bounds.height;

        draw(
            font_system,
            &mut self.glyph_cache,
            &entry.buffer,
            Rectangle {
                width,
                height,
                ..bounds
            },
            color,
            horizontal_alignment,
            vertical_alignment,
            pixels,
            clip_mask,
            transformation,
        );
    }

    pub fn draw_raw(
        &mut self,
        buffer: &cosmic_text::Buffer,
        position: Point,
        color: Color,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: Option<&tiny_skia::Mask>,
        transformation: Transformation,
    ) {
        let mut font_system = font_system().write().expect("Write font system");

        let (width, height) = buffer.size();

        draw(
            font_system.raw(),
            &mut self.glyph_cache,
            buffer,
            Rectangle::new(
                position,
                Size::new(
                    width.unwrap_or(pixels.width() as f32),
                    height.unwrap_or(pixels.height() as f32),
                ),
            ),
            color,
            alignment::Horizontal::Left,
            alignment::Vertical::Top,
            pixels,
            clip_mask,
            transformation,
        );
    }

    pub fn trim_cache(&mut self) {
        self.cache.get_mut().trim();
        self.glyph_cache.trim();
    }
}

fn draw(
    font_system: &mut cosmic_text::FontSystem,
    glyph_cache: &mut GlyphCache,
    buffer: &cosmic_text::Buffer,
    bounds: Rectangle,
    color: Color,
    horizontal_alignment: alignment::Horizontal,
    vertical_alignment: alignment::Vertical,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip_mask: Option<&tiny_skia::Mask>,
    transformation: Transformation,
) {
    let bounds = bounds * transformation;

    let x = match horizontal_alignment {
        alignment::Horizontal::Left => bounds.x,
        alignment::Horizontal::Center => bounds.x - bounds.width / 2.0,
        alignment::Horizontal::Right => bounds.x - bounds.width,
    };

    let y = match vertical_alignment {
        alignment::Vertical::Top => bounds.y,
        alignment::Vertical::Center => bounds.y - bounds.height / 2.0,
        alignment::Vertical::Bottom => bounds.y - bounds.height,
    };

    let mut swash = cosmic_text::SwashCache::new();

    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            // Crate patch: Windows' own text rendering where it applies, see `dwrite.rs`.
            #[cfg(windows)]
            {
                let scale = transformation.scale_factor();
                let at = (
                    (glyph.x + glyph.font_size * glyph.x_offset) * scale + x,
                    ((glyph.y - glyph.font_size * glyph.y_offset) * scale + y + 0.01)
                        .floor() as i32
                        + (run.line_y * scale).round() as i32,
                );
                let ink = glyph.color_opt.map(from_color).unwrap_or(color);
                let opacity = color.a
                    * glyph.color_opt.map_or(1.0, |c| c.a() as f32 / 255.0);
                if glyph_cache.dwrite.draw(
                    font_system, glyph, scale, at, ink, opacity, pixels, clip_mask,
                ) {
                    continue;
                }
            }

            let physical_glyph =
                glyph.physical((x, y), transformation.scale_factor());

            if let Some((buffer, placement)) = glyph_cache.allocate(
                physical_glyph.cache_key,
                glyph.color_opt.map(from_color).unwrap_or(color),
                font_system,
                &mut swash,
            ) {
                let opacity = color.a
                    * glyph
                        .color_opt
                        .map(|c| c.a() as f32 / 255.0)
                        .unwrap_or(1.0);

                // Crate patch: blend glyphs straight into the frame.
                blit(
                    pixels,
                    buffer,
                    placement.width as i32,
                    physical_glyph.x + placement.left,
                    physical_glyph.y - placement.top
                        + (run.line_y * transformation.scale_factor()).round()
                            as i32,
                    opacity,
                    clip_mask,
                );
            }
        }
    }
}

/// Source-over of a premultiplied glyph at integer coordinates. What `draw_pixmap` does, without
/// building a shader pipeline for every glyph.
fn blit(
    pixels: &mut tiny_skia::PixmapMut<'_>,
    glyph: &[u8],
    width: i32,
    left: i32,
    top: i32,
    opacity: f32,
    clip_mask: Option<&tiny_skia::Mask>,
) {
    let (frame_w, frame_h) = (pixels.width() as i32, pixels.height() as i32);
    let height = glyph.len() as i32 / 4 / width;
    let columns = (-left).max(0)..width.min(frame_w - left);
    let rows = (-top).max(0)..height.min(frame_h - top);
    if columns.is_empty() {
        return;
    }
    let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let mask = clip_mask.map(tiny_skia::Mask::data);
    let frame = pixels.data_mut();
    // x * y / 255, rounded.
    let mul = |x: u32, y: u32| (x * y + 128 + ((x * y + 128) >> 8)) >> 8;

    let (first, count) = (columns.start, columns.len());
    for row in rows {
        let from = ((row * width + first) * 4) as usize;
        let at = ((top + row) * frame_w + left + first) as usize;
        let source = glyph[from..from + count as usize * 4].chunks_exact(4);
        let target = frame[at * 4..(at + count as usize) * 4].chunks_exact_mut(4);
        for (column, (source, target)) in source.zip(target).enumerate() {
            if source[3] == 0 {
                continue;
            }
            let cover = mask.map_or(opacity, |m| mul(opacity, u32::from(m[at + column])));
            if cover == 255 && source[3] == 255 {
                target.copy_from_slice(source);
                continue;
            }
            // All four channels at once, as two pairs of 16-bit lanes.
            let source = u32::from_le_bytes([source[0], source[1], source[2], source[3]]);
            let below = u32::from_le_bytes([target[0], target[1], target[2], target[3]]);
            let source = if cover == 255 { source } else { scale(source, cover) };
            let keep = 255 - (source >> 24);
            // Premultiplied, so the sum cannot overflow a channel.
            target.copy_from_slice(&source.wrapping_add(scale(below, keep)).to_le_bytes());
        }
    }
}

/// Each byte of `pixel` times `by` / 255, rounded.
fn scale(pixel: u32, by: u32) -> u32 {
    let lanes = |two: u32| {
        let product = two * by + 0x0080_0080;
        ((product + ((product >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
    };
    lanes(pixel & 0x00ff_00ff) | (lanes((pixel >> 8) & 0x00ff_00ff) << 8)
}

fn from_color(color: cosmic_text::Color) -> Color {
    let [r, g, b, a] = color.as_rgba();

    Color::from_rgba8(r, g, b, a as f32 / 255.0)
}

#[derive(Debug, Default)]
struct GlyphCache {
    entries: FxHashMap<
        (cosmic_text::CacheKey, [u8; 3]),
        (Vec<u32>, cosmic_text::Placement),
    >,
    recently_used: FxHashSet<(cosmic_text::CacheKey, [u8; 3])>,
    trim_count: usize,
    #[cfg(windows)]
    dwrite: crate::dwrite::Glyphs,
}

impl GlyphCache {
    const TRIM_INTERVAL: usize = 300;
    const CAPACITY_LIMIT: usize = 16 * 1024;

    fn new() -> Self {
        GlyphCache::default()
    }

    fn allocate(
        &mut self,
        cache_key: cosmic_text::CacheKey,
        color: Color,
        font_system: &mut cosmic_text::FontSystem,
        swash: &mut cosmic_text::SwashCache,
    ) -> Option<(&[u8], cosmic_text::Placement)> {
        let [r, g, b, _a] = color.into_rgba8();
        let key = (cache_key, [r, g, b]);

        if let hash_map::Entry::Vacant(entry) = self.entries.entry(key) {
            // TODO: Outline support
            let image = swash.get_image_uncached(font_system, cache_key)?;

            let glyph_size = image.placement.width as usize
                * image.placement.height as usize;

            if glyph_size == 0 {
                return None;
            }

            let mut buffer = vec![0u32; glyph_size];

            match image.content {
                cosmic_text::SwashContent::Mask => {
                    let mut i = 0;

                    // TODO: Blend alpha

                    for _y in 0..image.placement.height {
                        for _x in 0..image.placement.width {
                            buffer[i] = bytemuck::cast(
                                tiny_skia::ColorU8::from_rgba(
                                    b,
                                    g,
                                    r,
                                    image.data[i],
                                )
                                .premultiply(),
                            );

                            i += 1;
                        }
                    }
                }
                cosmic_text::SwashContent::Color => {
                    let mut i = 0;

                    for _y in 0..image.placement.height {
                        for _x in 0..image.placement.width {
                            // TODO: Blend alpha
                            buffer[i >> 2] = bytemuck::cast(
                                tiny_skia::ColorU8::from_rgba(
                                    image.data[i + 2],
                                    image.data[i + 1],
                                    image.data[i],
                                    image.data[i + 3],
                                )
                                .premultiply(),
                            );

                            i += 4;
                        }
                    }
                }
                cosmic_text::SwashContent::SubpixelMask => {
                    // TODO
                }
            }

            let _ = entry.insert((buffer, image.placement));
        }

        let _ = self.recently_used.insert(key);

        self.entries.get(&key).map(|(buffer, placement)| {
            (bytemuck::cast_slice(buffer.as_slice()), *placement)
        })
    }

    pub fn trim(&mut self) {
        #[cfg(windows)]
        self.dwrite.trim();

        if self.trim_count > Self::TRIM_INTERVAL
            || self.recently_used.len() >= Self::CAPACITY_LIMIT
        {
            self.entries
                .retain(|key, _| self.recently_used.contains(key));

            self.recently_used.clear();

            self.entries.shrink_to(Self::CAPACITY_LIMIT);
            self.recently_used.shrink_to(Self::CAPACITY_LIMIT);

            self.trim_count = 0;
        } else {
            self.trim_count += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Crate patch: `blit` must paint what `draw_pixmap` painted, to within rounding.
    #[test]
    fn blit_matches_draw_pixmap() {
        let glyph: Vec<u32> = (0..64u32)
            .map(|i| {
                let c = tiny_skia::ColorU8::from_rgba(200, (i * 3) as u8, 40, (i * 4) as u8);
                bytemuck::cast(c.premultiply())
            })
            .collect();
        let glyph: &[u8] = bytemuck::cast_slice(&glyph);
        let mut mask = tiny_skia::Mask::new(20, 20).unwrap();
        mask.data_mut().iter_mut().enumerate().for_each(|(i, m)| *m = if i % 20 < 9 { 255 } else { 0 });

        // Fully inside, and hanging off each edge. The reference is drawn on a larger canvas and
        // cropped, because `draw_pixmap` paints past the glyph when it is clipped by the frame.
        const PAD: i32 = 10;
        let background = tiny_skia::Color::from_rgba8(30, 34, 38, 255);
        let mut wide_mask = tiny_skia::Mask::new(40, 40).unwrap();
        wide_mask.data_mut().iter_mut().enumerate().for_each(|(i, m)| *m = if (10..19).contains(&(i % 40)) { 255 } else { 0 });
        for (x, y) in [(5, 5), (-3, 4), (16, 17), (4, -6)] {
            for opacity in [1.0, 0.5] {
                for clipped in [false, true] {
                    let mut a = tiny_skia::Pixmap::new(40, 40).unwrap();
                    a.fill(background);
                    let mut b = tiny_skia::Pixmap::new(20, 20).unwrap();
                    b.fill(background);
                    a.draw_pixmap(
                        x + PAD,
                        y + PAD,
                        tiny_skia::PixmapRef::from_bytes(glyph, 8, 8).unwrap(),
                        &tiny_skia::PixmapPaint { opacity, ..Default::default() },
                        tiny_skia::Transform::identity(),
                        clipped.then_some(&wide_mask),
                    );
                    blit(&mut b.as_mut(), glyph, 8, x, y, opacity, clipped.then_some(&mask));
                    for (i, mine) in b.pixels().iter().enumerate() {
                        let (px, py) = (i as i32 % 20, i as i32 / 20);
                        let theirs = a.pixels()[((py + PAD) * 40 + px + PAD) as usize];
                        let off = theirs.red().abs_diff(mine.red()).max(theirs.green().abs_diff(mine.green())).max(theirs.blue().abs_diff(mine.blue()));
                        assert!(off <= 2, "glyph at ({x},{y}) pixel ({px},{py}) opacity {opacity} mask {clipped}: off by {off}");
                    }
                }
            }
        }
    }
}
