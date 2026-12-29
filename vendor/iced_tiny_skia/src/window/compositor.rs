use crate::core::{Color, Rectangle, Size};
use crate::graphics::compositor::{self, Information};
use crate::graphics::damage;
use crate::graphics::error::{self, Error};
use crate::graphics::{self, Viewport};
use crate::{Layer, Renderer, Settings};

use std::borrow::Cow;
use std::collections::VecDeque;
use std::num::NonZeroU32;

#[allow(missing_debug_implementations)]
pub struct Compositor {
    context: softbuffer::Context<Box<dyn compositor::Window>>,
    settings: Settings,
}

#[allow(missing_debug_implementations)]
pub struct Surface {
    window: softbuffer::Surface<
        Box<dyn compositor::Window>,
        Box<dyn compositor::Window>,
    >,
    clip_mask: tiny_skia::Mask,
    layer_stack: VecDeque<Vec<Layer>>,
    background_color: Color,
    max_age: u8,
}

impl crate::graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = Surface;

    async fn with_backend<W: compositor::Window>(
        settings: graphics::Settings,
        compatible_window: W,
        backend: Option<&str>,
    ) -> Result<Self, Error> {
        match backend {
            None | Some("tiny-skia") | Some("tiny_skia") => {
                Ok(new(settings.into(), compatible_window))
            }
            Some(backend) => Err(Error::GraphicsAdapterNotFound {
                backend: "tiny-skia",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window + Clone>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let window = softbuffer::Surface::new(
            &self.context,
            Box::new(window.clone()) as _,
        )
        .expect("Create softbuffer surface for window");

        let mut surface = Surface {
            window,
            clip_mask: tiny_skia::Mask::new(width, height)
                .expect("Create clip mask"),
            layer_stack: VecDeque::new(),
            background_color: Color::BLACK,
            max_age: 0,
        };

        self.configure_surface(&mut surface, width, height);

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        surface
            .window
            .resize(
                NonZeroU32::new(width).expect("Non-zero width"),
                NonZeroU32::new(height).expect("Non-zero height"),
            )
            .expect("Resize surface");

        surface.clip_mask =
            tiny_skia::Mask::new(width, height).expect("Create clip mask");
        surface.layer_stack.clear();
    }

    fn fetch_information(&self) -> Information {
        Information {
            adapter: String::from("CPU"),
            backend: String::from("tiny-skia"),
        }
    }

    fn present<T: AsRef<str>>(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        overlay: &[T],
    ) -> Result<(), compositor::SurfaceError> {
        present(renderer, surface, viewport, background_color, overlay)
    }

    fn screenshot<T: AsRef<str>>(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        overlay: &[T],
    ) -> Vec<u8> {
        screenshot(renderer, surface, viewport, background_color, overlay)
    }
}

pub fn new<W: compositor::Window>(
    settings: Settings,
    compatible_window: W,
) -> Compositor {
    #[allow(unsafe_code)]
    let context = softbuffer::Context::new(Box::new(compatible_window) as _)
        .expect("Create softbuffer context");

    Compositor { context, settings }
}

pub fn present<T: AsRef<str>>(
    renderer: &mut Renderer,
    surface: &mut Surface,
    viewport: &Viewport,
    background_color: Color,
    overlay: &[T],
) -> Result<(), compositor::SurfaceError> {
    let physical_size = viewport.physical_size();
    // Crate patch: claims about content that only moved, made while this frame was drawn.
    let hints = crate::scroll::take();
    let scale = viewport.scale_factor() as f32;
    crate::scroll::set_scale(scale);

    let mut buffer = surface
        .window
        .buffer_mut()
        .map_err(|_| compositor::SurfaceError::Lost)?;

    let age = buffer.age();
    let last_layers = {

        surface.max_age = surface.max_age.max(age);
        surface.layer_stack.truncate(surface.max_age as usize);

        if age > 0 {
            surface.layer_stack.get(age as usize - 1)
        } else {
            None
        }
    };

    // Crate patch: move what a hint says has moved. The layers of that content then count as
    // unchanged, and only the hint's dirty rectangles are painted.
    let mut last_layers = last_layers
        .filter(|_| surface.background_color == background_color)
        .map(|layers| Cow::Borrowed(layers.as_slice()));
    let mut moved = Vec::new();
    let mut extra = Vec::new();
    if let (1, Some(previous)) = (age, last_layers.as_mut()) {
        for hint in hints {
            let current = renderer.layers();
            let Some(own) = layers_of(hint.region, previous, current) else {
                continue;
            };
            let by = hint.dy * scale;
            if (by - by.round()).abs() > 0.01 {
                continue;
            }
            let region = hint.region * scale;
            let inside = [
                region.x.ceil().max(0.0) as usize,
                region.y.ceil().max(0.0) as usize,
                ((region.x + region.width).floor() as usize).min(physical_size.width as usize),
                ((region.y + region.height).floor() as usize).min(physical_size.height as usize),
            ];
            crate::scroll::shift(&mut buffer, physical_size.width as usize, inside, by.round() as isize);
            for i in own {
                previous.to_mut()[i] = current[i].clone();
            }
            // The strip that moved in from outside, and the edge rows that may be partly covered.
            let Rectangle { x, y, width, height } = hint.region;
            let strip = hint.dy.abs() + 2.0 / scale;
            let exposed = if hint.dy > 0.0 { y + height - strip } else { y };
            extra.push(Rectangle { x, y: exposed, width, height: strip.min(height) });
            extra.push(Rectangle { x, y, width, height: 2.0 / scale });
            extra.push(Rectangle { x, y: y + height - 2.0 / scale, width, height: 2.0 / scale });
            extra.push(Rectangle { x, y, width: 2.0 / scale, height });
            extra.push(Rectangle { x: x + width - 2.0 / scale, y, width: 2.0 / scale, height });
            extra.extend(hint.dirty);
            moved.push(hint.region);
        }
    }

    let mut damage = last_layers
        .map(|last_layers| {
            damage::diff(
                &last_layers,
                renderer.layers(),
                |layer| vec![layer.bounds],
                Layer::damage,
            )
        })
        .unwrap_or_else(|| vec![Rectangle::with_size(viewport.logical_size())]);
    damage.append(&mut extra);
    // Crate patch: repaint whole screen pixels. A pixel half covered by a repaint would be
    // blended over itself every time, and end up a different shade from a fresh frame.
    for area in &mut damage {
        let left = (area.x * scale).floor();
        let top = (area.y * scale).floor();
        let right = ((area.x + area.width) * scale).ceil();
        let bottom = ((area.y + area.height) * scale).ceil();
        *area = Rectangle {
            x: left / scale,
            y: top / scale,
            width: (right - left) / scale,
            height: (bottom - top) / scale,
        };
    }

    if damage.is_empty() {
        return Ok(());
    }

    surface.layer_stack.push_front(renderer.layers().to_vec());
    surface.background_color = background_color;

    let damage =
        damage::group(damage, Rectangle::with_size(viewport.logical_size()));

    let mut pixels = tiny_skia::PixmapMut::from_bytes(
        bytemuck::cast_slice_mut(&mut buffer),
        physical_size.width,
        physical_size.height,
    )
    .expect("Create pixel map");

    renderer.draw(
        &mut pixels,
        &mut surface.clip_mask,
        viewport,
        &damage,
        background_color,
        overlay,
    );

    // Crate patch: copy only what changed to the window, not the whole frame.
    let changed: Vec<softbuffer::Rect> = damage
        .iter()
        .chain(&moved)
        .filter_map(|region| {
            let region = *region * viewport.scale_factor() as f32;
            let x = (region.x.floor().max(0.0) as u32).min(physical_size.width);
            let y = (region.y.floor().max(0.0) as u32).min(physical_size.height);
            let right = ((region.x + region.width).ceil().max(0.0) as u32).min(physical_size.width);
            let bottom = ((region.y + region.height).ceil().max(0.0) as u32).min(physical_size.height);
            Some(softbuffer::Rect {
                x,
                y,
                width: NonZeroU32::new(right.saturating_sub(x))?,
                height: NonZeroU32::new(bottom.saturating_sub(y))?,
            })
        })
        .collect();

    buffer
        .present_with_damage(&changed)
        .map_err(|_| compositor::SurfaceError::Lost)
}

/// Where the layers of the widget at `region` are, if they can be moved as a whole: the same ones
/// in both frames, with nothing drawn over them.
fn layers_of(region: Rectangle, previous: &[Layer], current: &[Layer]) -> Option<Vec<usize>> {
    let own = |layers: &[Layer]| -> Vec<usize> {
        (0..layers.len()).filter(|&i| layers[i].bounds == region).collect()
    };
    let found = own(current);
    if found.is_empty() || own(previous) != found {
        return None;
    }
    let covered = |layers: &[Layer]| {
        layers.iter().enumerate().skip(found[0]).any(|(i, layer)| {
            !found.contains(&i)
                && layer.bounds.intersects(&region)
                && !(layer.quads.is_empty()
                    && layer.primitives.is_empty()
                    && layer.text.is_empty()
                    && layer.images.is_empty())
        })
    };
    (!covered(previous) && !covered(current)).then_some(found)
}

pub fn screenshot<T: AsRef<str>>(
    renderer: &mut Renderer,
    surface: &mut Surface,
    viewport: &Viewport,
    background_color: Color,
    overlay: &[T],
) -> Vec<u8> {
    let size = viewport.physical_size();

    let mut offscreen_buffer: Vec<u32> =
        vec![0; size.width as usize * size.height as usize];

    renderer.draw(
        &mut tiny_skia::PixmapMut::from_bytes(
            bytemuck::cast_slice_mut(&mut offscreen_buffer),
            size.width,
            size.height,
        )
        .expect("Create offscreen pixel map"),
        &mut surface.clip_mask,
        viewport,
        &[Rectangle::with_size(Size::new(
            size.width as f32,
            size.height as f32,
        ))],
        background_color,
        overlay,
    );

    offscreen_buffer.iter().fold(
        Vec::with_capacity(offscreen_buffer.len() * 4),
        |mut acc, pixel| {
            const A_MASK: u32 = 0xFF_00_00_00;
            const R_MASK: u32 = 0x00_FF_00_00;
            const G_MASK: u32 = 0x00_00_FF_00;
            const B_MASK: u32 = 0x00_00_00_FF;

            let a = ((A_MASK & pixel) >> 24) as u8;
            let r = ((R_MASK & pixel) >> 16) as u8;
            let g = ((G_MASK & pixel) >> 8) as u8;
            let b = (B_MASK & pixel) as u8;

            acc.extend([r, g, b, a]);
            acc
        },
    )
}
