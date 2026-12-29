use crate::core::renderer::Quad;
use crate::core::{
    self, Background, Color, Point, Rectangle, Svg, Transformation,
};
use crate::graphics::damage;
use crate::graphics::layer;
use crate::graphics::text::{Editor, Paragraph, Text};
use crate::graphics::{self, Image};
use crate::Primitive;

use std::rc::Rc;

pub type Stack = layer::Stack<Layer>;

#[derive(Debug, Clone)]
pub struct Layer {
    pub bounds: Rectangle,
    pub quads: Vec<(Quad, Background)>,
    /// Crate patch: ready-made pixels, drawn over the quads.
    pub pictures: Vec<(Rc<Picture>, Point)>,
    pub primitives: Vec<Item<Primitive>>,
    pub text: Vec<Item<Text>>,
    pub images: Vec<Image>,
}

/// Crate patch: a picture made of screen pixels, for what would take thousands of quads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Red, green, blue and alpha, the colors already multiplied by alpha.
    pub pixels: Vec<[u8; 4]>,
}

impl Picture {
    /// Its area on screen, in logical pixels.
    fn bounds(&self, at: Point) -> Rectangle {
        let scale = crate::scroll::scale();
        Rectangle::new(at, core::Size::new(self.width as f32 / scale, self.height as f32 / scale))
    }
}

impl Layer {
    pub fn draw_quad(
        &mut self,
        mut quad: Quad,
        background: Background,
        transformation: Transformation,
    ) {
        quad.bounds = quad.bounds * transformation;
        self.quads.push((quad, background));
    }

    pub fn draw_paragraph(
        &mut self,
        paragraph: &Paragraph,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let paragraph = Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position,
            color,
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(paragraph));
    }

    pub fn draw_editor(
        &mut self,
        editor: &Editor,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let editor = Text::Editor {
            editor: editor.downgrade(),
            position,
            color,
            clip_bounds,
            transformation,
        };

        self.text.push(Item::Live(editor));
    }

    pub fn draw_text(
        &mut self,
        text: core::Text,
        position: Point,
        color: Color,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        let text = Text::Cached {
            content: text.content,
            bounds: Rectangle::new(position, text.bounds) * transformation,
            color,
            size: text.size * transformation.scale_factor(),
            line_height: text.line_height.to_absolute(text.size)
                * transformation.scale_factor(),
            font: text.font,
            horizontal_alignment: text.horizontal_alignment,
            vertical_alignment: text.vertical_alignment,
            shaping: text.shaping,
            clip_bounds: clip_bounds * transformation,
        };

        self.text.push(Item::Live(text));
    }

    pub fn draw_text_group(
        &mut self,
        text: Vec<Text>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text
            .push(Item::Group(text, clip_bounds, transformation));
    }

    pub fn draw_text_cache(
        &mut self,
        text: Rc<[Text]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.text
            .push(Item::Cached(text, clip_bounds, transformation));
    }

    pub fn draw_image(&mut self, image: Image, transformation: Transformation) {
        match image {
            Image::Raster(raster, bounds) => {
                self.draw_raster(raster, bounds, transformation);
            }
            Image::Vector(svg, bounds) => {
                self.draw_svg(svg, bounds, transformation);
            }
        }
    }

    pub fn draw_raster(
        &mut self,
        image: core::Image,
        bounds: Rectangle,
        transformation: Transformation,
    ) {
        let image = Image::Raster(image, bounds * transformation);

        self.images.push(image);
    }

    pub fn draw_svg(
        &mut self,
        svg: Svg,
        bounds: Rectangle,
        transformation: Transformation,
    ) {
        let svg = Image::Vector(svg, bounds * transformation);

        self.images.push(svg);
    }

    pub fn draw_primitive_group(
        &mut self,
        primitives: Vec<Primitive>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Group(
            primitives,
            clip_bounds,
            transformation,
        ));
    }

    pub fn draw_primitive_cache(
        &mut self,
        primitives: Rc<[Primitive]>,
        clip_bounds: Rectangle,
        transformation: Transformation,
    ) {
        self.primitives.push(Item::Cached(
            primitives,
            clip_bounds,
            transformation,
        ));
    }

    pub fn damage(previous: &Self, current: &Self) -> Vec<Rectangle> {
        if previous.bounds != current.bounds {
            return vec![previous.bounds, current.bounds];
        }

        // Crate patch: see `changed`.
        let mut damage: Vec<Rectangle> = changed(&previous.quads, &current.quads, |a, b| a == b)
            .filter_map(|(quad, _)| quad.bounds.expand(1.0).intersection(&current.bounds))
            .collect();

        damage.extend(
            changed(&previous.pictures, &current.pictures, |a, b| a.1 == b.1 && (Rc::ptr_eq(&a.0, &b.0) || a.0 == b.0))
                .filter_map(|(picture, at)| picture.bounds(*at).expand(1.0).intersection(&current.bounds)),
        );

        let text = damage::diff(
            &previous.text,
            &current.text,
            |item| {
                item.as_slice()
                    .iter()
                    .filter_map(Text::visible_bounds)
                    .map(crate::text::ink)
                    .map(|bounds| bounds * item.transformation())
                    .collect()
            },
            |text_a, text_b| {
                damage::list(
                    text_a.as_slice(),
                    text_b.as_slice(),
                    |text| {
                        text.visible_bounds()
                            .into_iter()
                            .map(crate::text::ink)
                            .map(|bounds| bounds * text_a.transformation())
                            .collect()
                    },
                    same_text,
                )
            },
        );

        let primitives = damage::list(
            &previous.primitives,
            &current.primitives,
            |item| match item {
                Item::Live(primitive) => vec![primitive.visible_bounds()],
                Item::Group(primitives, group_bounds, transformation) => {
                    primitives
                        .as_slice()
                        .iter()
                        .map(Primitive::visible_bounds)
                        .map(|bounds| bounds * *transformation)
                        .filter_map(|bounds| bounds.intersection(group_bounds))
                        .collect()
                }
                Item::Cached(_, bounds, _) => {
                    vec![*bounds]
                }
            },
            |primitive_a, primitive_b| match (primitive_a, primitive_b) {
                (
                    Item::Cached(cache_a, bounds_a, transformation_a),
                    Item::Cached(cache_b, bounds_b, transformation_b),
                ) => {
                    Rc::ptr_eq(cache_a, cache_b)
                        && bounds_a == bounds_b
                        && transformation_a == transformation_b
                }
                _ => false,
            },
        );

        let images = damage::list(
            &previous.images,
            &current.images,
            |image| vec![image.bounds().expand(1.0)],
            Image::eq,
        );

        damage.extend(text);
        damage.extend(primitives);
        damage.extend(images);
        damage
    }
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            bounds: Rectangle::INFINITE,
            quads: Vec::new(),
            pictures: Vec::new(),
            primitives: Vec::new(),
            text: Vec::new(),
            images: Vec::new(),
        }
    }
}

impl graphics::Layer for Layer {
    fn with_bounds(bounds: Rectangle) -> Self {
        Self {
            bounds,
            ..Self::default()
        }
    }

    fn flush(&mut self) {}

    fn resize(&mut self, bounds: Rectangle) {
        self.bounds = bounds;
    }

    fn reset(&mut self) {
        self.bounds = Rectangle::INFINITE;

        self.quads.clear();
        self.pictures.clear();
        self.primitives.clear();
        self.text.clear();
        self.images.clear();
    }
}

#[derive(Debug, Clone)]
pub enum Item<T> {
    Live(T),
    Group(Vec<T>, Rectangle, Transformation),
    Cached(Rc<[T]>, Rectangle, Transformation),
}

impl<T> Item<T> {
    pub fn transformation(&self) -> Transformation {
        match self {
            Item::Live(_) => Transformation::IDENTITY,
            Item::Group(_, _, transformation)
            | Item::Cached(_, _, transformation) => *transformation,
        }
    }

    pub fn clip_bounds(&self) -> Rectangle {
        match self {
            Item::Live(_) => Rectangle::INFINITE,
            Item::Group(_, clip_bounds, _)
            | Item::Cached(_, clip_bounds, _) => *clip_bounds,
        }
    }

    pub fn as_slice(&self) -> &[T] {
        match self {
            Item::Live(item) => std::slice::from_ref(item),
            Item::Group(group, _, _) => group.as_slice(),
            Item::Cached(cache, _, _) => cache,
        }
    }
}

/// Crate patch: the shapes that differ between two lists, leaving out those they share at the start
/// and at the end. The library compared by position, so that one shape added near the start of a
/// drawing of thousands, such as the mini-map, had every shape after it repainted. What is left out
/// keeps its order, so nothing outside the areas returned can look different.
fn changed<'a, T>(
    previous: &'a [T],
    current: &'a [T],
    same: impl Fn(&T, &T) -> bool,
) -> impl Iterator<Item = &'a T> {
    let head = previous.iter().zip(current).take_while(|(a, b)| same(a, b)).count();
    let (before, after) = (&previous[head..], &current[head..]);
    let tail = before.iter().rev().zip(after.iter().rev()).take_while(|(a, b)| same(a, b)).count();
    before[..before.len() - tail].iter().chain(&after[..after.len() - tail])
}

/// Crate patch: whether two text primitives look the same. The library's own comparison of shaped
/// paragraphs ignores their words, so two rows of equal size were taken for one and the old text
/// stayed on screen. Words and their styles are compared here too.
fn same_text(a: &Text, b: &Text) -> bool {
    match (a, b) {
        (Text::Paragraph { paragraph: first, .. }, Text::Paragraph { paragraph: second, .. }) => {
            let same_words = match (first.upgrade(), second.upgrade()) {
                (Some(x), Some(y)) => {
                    let (x, y) = (x.buffer(), y.buffer());
                    std::ptr::eq(x, y)
                        || x.lines.len() == y.lines.len()
                            && x.lines.iter().zip(&y.lines).all(|(m, n)| {
                                m.text() == n.text() && m.attrs_list() == n.attrs_list()
                            })
                }
                _ => false,
            };
            same_words && a == b
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod changed_tests {
    #[test]
    fn only_what_is_not_shared_at_the_ends_has_changed() {
        let changed = |a: &[u8], b: &[u8]| super::changed(a, b, |x, y| x == y).copied().collect::<Vec<_>>();
        assert!(changed(b"abcd", b"abcd").is_empty());
        assert_eq!(changed(b"abcd", b"abXcd"), b"X");
        assert_eq!(changed(b"abcd", b"abd"), b"c");
        assert_eq!(changed(b"abcd", b"aXcd"), b"bX");
        assert_eq!(changed(b"aa", b"aaa"), b"a");
        assert_eq!(changed(b"", b"ab"), b"ab");
    }
}

#[cfg(test)]
mod same_text_tests {
    use super::*;
    use crate::core::text::{LineHeight, Paragraph as _, Shaping, Wrapping};
    use crate::core::{alignment, Color, Font, Pixels, Point, Rectangle, Size};
    use crate::graphics::text::Paragraph;

    #[test]
    fn rows_of_equal_size_with_different_words_are_different() {
        let shape = |content| {
            Paragraph::with_text(crate::core::Text {
                content,
                bounds: Size::INFINITY,
                size: Pixels(13.0),
                line_height: LineHeight::default(),
                font: Font::MONOSPACE,
                horizontal_alignment: alignment::Horizontal::Left,
                vertical_alignment: alignment::Vertical::Top,
                shaping: Shaping::Advanced,
                wrapping: Wrapping::None,
            })
        };
        let item = |paragraph: &Paragraph| Text::Paragraph {
            paragraph: paragraph.downgrade(),
            position: Point::ORIGIN,
            color: Color::WHITE,
            clip_bounds: Rectangle::with_size(Size::new(100.0, 20.0)),
            transformation: crate::core::Transformation::IDENTITY,
        };
        let (one, two) = (shape("row 40314"), shape("row 36279"));
        assert!(same_text(&item(&one), &item(&one.clone())));
        assert!(same_text(&item(&one), &item(&shape("row 40314"))));
        assert!(!same_text(&item(&one), &item(&two)));
    }
}
