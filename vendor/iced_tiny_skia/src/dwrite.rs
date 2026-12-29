//! Crate patch: glyphs drawn by DirectWrite, the way Qt (and so Kate) draws them on Windows:
//! ClearType, "natural" mode, positioned in sixths of a pixel, blended with the contrast set in
//! Windows. Measured against Kate 25.12, the pixels are the same.

use crate::core::Color;
use cosmic_text::fontdb;
use rustc_hash::FxHashMap;
use std::mem::ManuallyDrop;
use windows::core::{Interface, HSTRING};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, FE_FONTSMOOTHINGCLEARTYPE, SPI_GETFONTSMOOTHING,
    SPI_GETFONTSMOOTHINGCONTRAST, SPI_GETFONTSMOOTHINGTYPE,
    SYSTEM_PARAMETERS_INFO_ACTION,
};

/// DirectWrite tells apart this many positions within a pixel.
const STEPS: f32 = 6.0;
/// How far left of where they are asked for Qt puts glyphs, in pixels.
const SHIFT: f32 = 1.0 / 16.0;
/// Frames between two sweeps of glyphs that are no longer drawn.
const TRIM_INTERVAL: usize = 300;

type Key = (fontdb::ID, u16, u32, u8);

/// How much of each pixel's red, green and blue stripe a glyph covers.
struct Mask {
    left: i32,
    top: i32,
    width: usize,
    coverage: Vec<[u8; 3]>,
}

#[derive(Default)]
pub struct Glyphs {
    /// Unset until the first text; `None` inside if Windows is set to draw text another way.
    engine: Option<Option<Engine>>,
    faces: FxHashMap<fontdb::ID, Option<IDWriteFontFace>>,
    masks: FxHashMap<Key, (Option<Mask>, bool)>,
    frames: usize,
}

struct Engine {
    factory: IDWriteFactory2,
    gamma: Gamma,
}

/// Tables to blend with a gamma curve, which keeps light text on dark as heavy as dark on light.
struct Gamma {
    linear: [u16; 256],
    back: Vec<u8>,
}

impl Gamma {
    const TOP: usize = 4080;

    fn new(gamma: f32) -> Self {
        let curve = |x: f32, by: f32| x.powf(by);
        let mut linear = [0; 256];
        for (i, v) in linear.iter_mut().enumerate() {
            *v = (curve(i as f32 / 255.0, gamma) * Self::TOP as f32).round() as u16;
        }
        let back = (0..=Self::TOP)
            .map(|i| (curve(i as f32 / Self::TOP as f32, 1.0 / gamma) * 255.0).round() as u8)
            .collect();
        Self { linear, back }
    }

    fn mix(&self, below: u8, ink: u16, coverage: u32) -> u8 {
        let below = u32::from(self.linear[usize::from(below)]);
        let sum = below * (255 - coverage) + u32::from(ink) * coverage;
        self.back[((sum + 127) / 255) as usize]
    }
}

impl std::fmt::Debug for Glyphs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Glyphs").field("masks", &self.masks.len()).finish_non_exhaustive()
    }
}

fn setting(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Option<u32> {
    let mut value = 0u32;
    // SAFETY: these actions write one 32-bit value.
    unsafe {
        SystemParametersInfoW(action, 0, Some((&raw mut value).cast()), Default::default()).ok()?;
    }
    Some(value)
}

impl Engine {
    fn new() -> Option<Self> {
        if setting(SPI_GETFONTSMOOTHING)? == 0
            || setting(SPI_GETFONTSMOOTHINGTYPE)? != FE_FONTSMOOTHINGCLEARTYPE
        {
            return None;
        }
        let contrast = setting(SPI_GETFONTSMOOTHINGCONTRAST).unwrap_or(1400).clamp(1000, 2200);
        // SAFETY: plain COM object creation.
        let factory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()? };
        Some(Self { factory, gamma: Gamma::new(contrast as f32 / 1000.0) })
    }

    /// The font behind a database entry, unless it is in memory only or has coloured glyphs.
    fn face(&self, fonts: &cosmic_text::FontSystem, id: fontdb::ID) -> Option<IDWriteFontFace> {
        let info = fonts.db().face(id)?;
        let (fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _)) = &info.source else {
            return None;
        };
        // SAFETY: all pointers are to locals that outlive the calls.
        unsafe {
            let file = self
                .factory
                .CreateFontFileReference(&HSTRING::from(path.as_path()), None)
                .ok()?;
            let (mut supported, mut kind, mut count) = Default::default();
            let mut file_kind = DWRITE_FONT_FILE_TYPE::default();
            file.Analyze(&mut supported, &mut file_kind, Some(&mut kind), &mut count).ok()?;
            if !supported.as_bool() {
                return None;
            }
            let face = self
                .factory
                .CreateFontFace(kind, &[Some(file)], info.index, DWRITE_FONT_SIMULATIONS_NONE)
                .ok()?;
            let colored = face.cast::<IDWriteFontFace2>().is_ok_and(|f| f.IsColorFont().as_bool());
            (!colored).then_some(face)
        }
    }

    fn mask(&self, face: &IDWriteFontFace, glyph: u16, size: f32, step: u8) -> Option<Mask> {
        let (advance, offset) = (0.0f32, DWRITE_GLYPH_OFFSET::default());
        // SAFETY: the run borrows locals, and its reference to `face` is released below.
        unsafe {
            let mut run = DWRITE_GLYPH_RUN {
                fontFace: ManuallyDrop::new(Some(face.clone())),
                fontEmSize: size,
                glyphCount: 1,
                glyphIndices: &glyph,
                glyphAdvances: &advance,
                glyphOffsets: &offset,
                isSideways: false.into(),
                bidiLevel: 0,
            };
            let analysis = self.factory.CreateGlyphRunAnalysis(
                &run,
                None,
                DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL,
                DWRITE_MEASURING_MODE_NATURAL,
                DWRITE_GRID_FIT_MODE_DEFAULT,
                DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                f32::from(step) / STEPS,
                0.0,
            );
            ManuallyDrop::drop(&mut run.fontFace);
            let analysis = analysis.ok()?;
            let area = analysis.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1).ok()?;
            let width = usize::try_from(area.right - area.left).ok()?;
            let height = usize::try_from(area.bottom - area.top).ok()?;
            let mut coverage = vec![[0u8; 3]; width * height];
            if !coverage.is_empty() {
                analysis
                    .CreateAlphaTexture(
                        DWRITE_TEXTURE_CLEARTYPE_3x1,
                        &area,
                        coverage.as_flattened_mut(),
                    )
                    .ok()?;
            }
            Some(Mask { left: area.left, top: area.top, width, coverage })
        }
    }
}

impl Glyphs {
    /// Draws a glyph with its origin at `at`, or returns false if the caller has to.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fonts: &cosmic_text::FontSystem,
        glyph: &cosmic_text::LayoutGlyph,
        scale: f32,
        at: (f32, i32),
        ink: Color,
        opacity: f32,
        pixels: &mut tiny_skia::PixmapMut<'_>,
        clip_mask: Option<&tiny_skia::Mask>,
    ) -> bool {
        let Some(engine) = self.engine.get_or_insert_with(Engine::new) else { return false };
        if !glyph.cache_key_flags.is_empty() {
            return false; // made-up italics
        }
        let id = glyph.font_id;
        let Some(face) = self.faces.entry(id).or_insert_with(|| engine.face(fonts, id)) else {
            return false;
        };

        let steps = ((at.0 - SHIFT) * STEPS).round() as i32;
        let (x, step) = (steps.div_euclid(STEPS as i32), steps.rem_euclid(STEPS as i32) as u8);
        let size = glyph.font_size * scale;
        let (mask, used) = self
            .masks
            .entry((id, glyph.glyph_id, size.to_bits(), step))
            .or_insert_with(|| (engine.mask(face, glyph.glyph_id, size, step), true));
        *used = true;
        let Some(mask) = mask else { return false };
        if mask.width > 0 {
            blend(&engine.gamma, mask, (x, at.1), ink, opacity, pixels, clip_mask);
        }
        true
    }

    pub fn trim(&mut self) {
        self.frames += 1;
        if self.frames >= TRIM_INTERVAL {
            self.frames = 0;
            self.masks.retain(|_, (_, used)| std::mem::take(used));
        }
    }
}

fn blend(
    gamma: &Gamma,
    mask: &Mask,
    origin: (i32, i32),
    ink: Color,
    opacity: f32,
    pixels: &mut tiny_skia::PixmapMut<'_>,
    clip_mask: Option<&tiny_skia::Mask>,
) {
    let (frame_w, frame_h) = (pixels.width() as i32, pixels.height() as i32);
    let (left, top) = (origin.0 + mask.left, origin.1 + mask.top);
    let columns = (-left).max(0)..(mask.width as i32).min(frame_w - left);
    if columns.is_empty() {
        return;
    }
    let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    // The frame is blue first.
    let [r, g, b, _] = ink.into_rgba8();
    let solid = [b, g, r];
    let ink = solid.map(|c| gamma.linear[usize::from(c)]);
    let clip = clip_mask.map(tiny_skia::Mask::data);
    let frame = pixels.data_mut();

    for (row, line) in mask.coverage.chunks_exact(mask.width).enumerate() {
        let y = top + row as i32;
        if y < 0 || y >= frame_h {
            continue;
        }
        let start = (y * frame_w + left + columns.start) as usize;
        let line = &line[columns.start as usize..columns.end as usize];
        let target = frame[start * 4..(start + line.len()) * 4].chunks_exact_mut(4);
        for (i, (&[r, g, b], target)) in line.iter().zip(target).enumerate() {
            if r | g | b == 0 {
                continue;
            }
            let shown = clip.map_or(opacity, |m| opacity * u32::from(m[start + i]) / 255);
            if shown == 0 {
                continue;
            }
            for (channel, coverage) in [b, g, r].into_iter().enumerate() {
                let coverage = (u32::from(coverage) * shown + 127) / 255;
                target[channel] = match coverage {
                    0 => continue,
                    255 => solid[channel],
                    _ => gamma.mix(target[channel], ink[channel], coverage),
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values read off Kate: #fcfcfc on #202326 with the Windows contrast at 1200.
    #[test]
    fn blends_like_kate() {
        let gamma = Gamma::new(1.2);
        let ink = gamma.linear[252];
        for (coverage, seen) in [(0, 35), (43, 78), (85, 116), (128, 153), (170, 187), (213, 220), (255, 252)] {
            assert_eq!(gamma.mix(35, ink, coverage), seen, "coverage {coverage}");
        }
    }
}
