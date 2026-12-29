//! Scrollbar mini-map: the whole document in miniature, plus the visible area. It follows Kate's
//! recipe step by step, so that it ends up with the same pixels.

use crate_core::marks::LineMarks;
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer::{Quad, Renderer as _};
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{event, mouse, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme};
use iced_tiny_skia::Picture;
use std::rc::Rc;

/// Columns of the map, and how many characters of a line are looked at.
pub const COLUMNS: usize = 100;
/// Left of the text, where the bars of changed lines are.
const MARGIN: f32 = 8.0;
/// Empty strips above and below the document.
const STRIP: f32 = 3.0;
/// The most lines drawn over each other in one row; longer documents leave lines out.
const MOST_OVERLAID: usize = 6;
/// A slider for less than this much of a long document would be hard to see.
const LEAST_SLIDER: f32 = 20.0;

/// One colour, or nothing, for each column of a line.
pub type Line = Vec<Option<[u8; 3]>>;

/// How a document is fitted into a map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Lines drawn into the same row, and characters that take the same column.
    pub overlaid: usize,
    /// Every how many lines one is drawn.
    pub skip: usize,
    pub rows: usize,
    /// Height of the document, which the slider moves along.
    height: f32,
    /// Height of its picture in screen pixels.
    drawn: f32,
    /// Whether rows are blended into each other instead of drawn sharp.
    smooth: bool,
}

impl Fit {
    /// For a map `height` high.
    pub fn new(height: f32, total: usize) -> Self {
        let scale = f64::from(iced_tiny_skia::scroll::scale());
        let groove = ((height - 2.0 * STRIP).max(5.0)) as usize;
        let (mut overlaid, mut skip, mut rows) = (1, 1, total);
        if groove > 10 && total >= groove * 2 {
            overlaid = total / groove;
            while overlaid > MOST_OVERLAID {
                skip += 1;
                rows = total / skip;
                overlaid = rows / groove;
            }
            rows /= overlaid.max(1);
        }
        let own = ((rows as f64 * scale).floor() / scale * 2.0) as usize;
        let height = own.min(groove).saturating_sub(2) as f32;
        let mut drawn = to_pixel(height * scale as f32) as f32;
        if own <= groove {
            // Qt first rounds the picture to whole screen pixels and then stretches it.
            let lost = if scale == 1.25 { [2.0, 1.0, 1.5, 2.0][rows % 4] } else { 2.0 * scale };
            drawn = (2.0 * scale * rows as f64 - lost).max(0.0) as f32;
        }
        Self { overlaid: overlaid.max(1), skip, rows, height, drawn, smooth: rows > groove }
    }

    fn row_of(&self, line: usize) -> usize {
        line / self.skip / self.overlaid
    }
}

/// The columns of a line. `runs` are its coloured stretches as `(end, color)` in characters, one after
/// the other without gaps, or empty where no language colours the text.
///
/// Kate goes on one character past the end of each stretch, so the first of the next one is lost, and
/// a stretch of which only one character is left mostly gets the colour of plain text.
pub fn line(text: &[char], runs: &[(usize, [u8; 3])], plain: [u8; 3], step: usize) -> Line {
    let mut out = Line::new();
    let end = text.len().min(COLUMNS);
    let (mut at, mut run) = (0, 0);
    while at < end && out.len() < COLUMNS {
        match text[at] {
            ' ' => out.push(None),
            '\t' => out.resize(out.len() + (4 / step).max(1), None),
            _ => {
                while runs.get(run).is_some_and(|r| r.0 <= at) {
                    run += 1;
                }
                let (left, color) = runs.get(run).map_or((1, plain), |r| (r.0 - at, r.1));
                let color = if left == 1 && at > 0 { plain } else { color };
                out.resize(out.len() + (left / step).max(1), Some(color));
                at += left;
            }
        }
        at += step;
    }
    out.truncate(COLUMNS);
    out
}

/// What is drawn of the document, at its place right of the map's left edge at `x`.
pub struct Content {
    pub picture: Rc<Picture>,
    pub fit: Fit,
}

/// Draws the lines `line(0)`, `line(skip)`... and the marks of changed lines (unsaved, saved).
pub fn draw(fit: Fit, x: f32, total: usize, mut line: impl FnMut(usize) -> Line, marks: &LineMarks, mark_colors: [[u8; 3]; 2]) -> Content {
    let scale = iced_tiny_skia::scroll::scale();
    let margin = MARGIN as usize;
    let width = margin + COLUMNS;
    let mut source: Vec<Option<[u8; 3]>> = vec![None; width * fit.rows];
    for (drawn, number) in (0..total).step_by(fit.skip).enumerate() {
        let Some(row) = source.get_mut(drawn / fit.overlaid * width..).and_then(|s| s.get_mut(margin..width)) else { break };
        for (below, color) in row.iter_mut().zip(line(number)) {
            *below = color.or(*below);
        }
    }
    for mark in marks.all() {
        let last = fit.row_of(mark.end.saturating_sub(1)).min(fit.rows.saturating_sub(1));
        for row in fit.row_of(mark.start)..=last {
            if let Some(bar) = source.get_mut(row * width + 2..row * width + 5) {
                bar.fill(Some(mark_colors[usize::from(mark.saved)]));
            }
        }
    }

    // Screen pixels, counted from the map's left edge and the top of the document.
    let left = to_pixel(x * scale);
    let text = (x + MARGIN) * scale;
    let text_width = (crate::ui::MINIMAP_W - 1.0 - MARGIN) * scale;
    let height = if fit.smooth { fit.height * scale } else { fit.drawn };
    // Where a screen pixel is only part of a row, the last line of an odd number is lost.
    let shown = if scale.fract() != 0.0 && !fit.smooth && fit.rows % 2 == 1 && fit.rows > 1 { fit.rows - 1 } else { fit.rows };
    let (first, text_pixels) = (to_pixel(text) - left, to_pixel(text + text_width) - to_pixel(text));
    let size = (first + text_pixels, height.ceil() as usize);
    let mut pixels = vec![[0; 4]; size.0 * size.1];
    let at = |row: usize, column: usize| source[row * width + column];
    for (y, line) in pixels.chunks_exact_mut(size.0.max(1)).enumerate() {
        for (i, pixel) in line.iter_mut().enumerate() {
            let in_text = i >= first;
            let (from, to) = if in_text { (margin, width) } else { (0, margin) };
            if fit.smooth {
                let center = (left + i) as f32 + 0.5;
                let across = if in_text { (center - text) * COLUMNS as f32 / text_width } else { (center - x * scale) / scale };
                let down = (y as f32 + 0.5) * fit.rows as f32 / height;
                *pixel = blend(&at, (from, to), fit.rows, from as f32 + across - 0.5, down - 0.5);
            } else {
                let across = if in_text { ((i - first) as f32 + 0.5) * COLUMNS as f32 / text_pixels as f32 - 0.001 } else { (i as f32 + 0.5) / scale };
                let down = ((y as f32 + 0.5) * fit.rows as f32 / height - 0.001).max(0.0) as usize;
                let color = if down < shown { at(down, (from + across as usize).min(to - 1)) } else { None };
                *pixel = color.map_or([0; 4], |[r, g, b]| [r, g, b, 255]);
            }
        }
    }
    Content { picture: Rc::new(Picture { width: size.0, height: size.1, pixels }), fit }
}

/// The four points around a position, weighed by how near they are.
fn blend(at: &impl Fn(usize, usize) -> Option<[u8; 3]>, columns: (usize, usize), rows: usize, x: f32, y: f32) -> [u8; 4] {
    let mut sum = [0.0f32; 4];
    for (column, near_x) in [(x.floor(), 1.0 - x.rem_euclid(1.0)), (x.floor() + 1.0, x.rem_euclid(1.0))] {
        for (row, near_y) in [(y.floor(), 1.0 - y.rem_euclid(1.0)), (y.floor() + 1.0, y.rem_euclid(1.0))] {
            let column = (column.max(0.0) as usize).clamp(columns.0, columns.1 - 1);
            if let Some([r, g, b]) = at((row.max(0.0) as usize).min(rows - 1), column) {
                for (sum, part) in sum.iter_mut().zip([r, g, b, 255]) {
                    *sum += f32::from(part) * near_x * near_y;
                }
            }
        }
    }
    sum.map(|v| v.round() as u8)
}

/// The nearest screen pixel, halves up.
fn to_pixel(position: f32) -> usize {
    (position + 0.501).max(0.0) as usize
}

pub struct Minimap<'a, Message> {
    pub total_lines: usize,
    pub scroll_line: usize,
    /// Screen rows in the view, and the furthest line that can be at its top.
    pub page: usize,
    pub last_top: usize,
    /// The picture is missing for a moment after a document is opened.
    pub content: Option<(Rc<Picture>, Fit)>,
    pub background: Color,
    pub groove: Color,
    pub groove_edge: Color,
    pub end_line: Color,
    pub accent: Color,
    pub on_scroll: Box<dyn Fn(usize) -> Message + 'a>,
}

impl<Message> Minimap<'_, Message> {
    fn fit(&self, height: f32) -> Fit {
        self.content.as_ref().map_or_else(|| Fit::new(height, self.total_lines), |c| c.1)
    }

    /// Top and bottom of the slider, from the top of the map.
    fn slider(&self, height: f32) -> (f32, f32) {
        let fit = self.fit(height);
        let range = (self.last_top + 1 + self.page) as f32;
        let place = |line: usize| line as f32 * fit.height / range;
        let start = (place(self.scroll_line) + 0.5).floor();
        let mut end = place(self.scroll_line + self.page).floor() + 4.0;
        if self.last_top > 0 {
            end = end.max(start + LEAST_SLIDER);
        }
        let bottom = height - STRIP;
        let over = (end - (bottom - STRIP)).max(0.0);
        (STRIP + (start - over).max(0.0), (STRIP + end - over).min(bottom))
    }

    fn line_at(&self, y: f32, height: f32) -> usize {
        let part = (y - STRIP - 1.0) / self.fit(height).height.max(1.0);
        let line = (part.max(0.0) * (self.last_top + 1 + self.page) as f32) as usize;
        line.saturating_sub(self.page / 2).min(self.last_top)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Minimap<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<bool>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(false) // dragging
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&self, _tree: &mut Tree, _renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let dragging = tree.state.downcast_mut::<bool>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(p) = cursor.position_in(layout.bounds()) {
                    *dragging = true;
                    shell.publish((self.on_scroll)(self.line_at(p.y, layout.bounds().height)));
                    return event::Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if *dragging => {
                if let Some(p) = cursor.position() {
                    shell.publish((self.on_scroll)(self.line_at(p.y - layout.bounds().y, layout.bounds().height)));
                    return event::Status::Captured;
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => *dragging = false,
            _ => {}
        }
        event::Status::Ignored
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let b = layout.bounds();
        let scale = iced_tiny_skia::scroll::scale();
        // Everything is placed on whole screen pixels: edges on the nearest one, lines on the one that
        // holds their start.
        let (left, right) = (to_pixel(b.x * scale), to_pixel((b.x + b.width) * scale));
        let edge = |y: f32| to_pixel((b.y + y) * scale);
        let holding = |y: f32| ((b.y + y) * scale + 0.001) as usize;
        let fill = |renderer: &mut Renderer, x: std::ops::Range<usize>, y: std::ops::Range<usize>, color: Color| {
            if x.start < x.end && y.start < y.end {
                let at = Point::new(x.start as f32 / scale, y.start as f32 / scale);
                let size = Size::new((x.end - x.start) as f32 / scale, (y.end - y.start) as f32 / scale);
                renderer.fill_quad(Quad { bounds: Rectangle::new(at, size), ..Quad::default() }, color);
            }
        };
        let (top, bottom) = (edge(STRIP), edge(b.height - STRIP));
        fill(renderer, left..right, top..bottom, self.background);
        for strip in [edge(0.0)..top, bottom..edge(b.height)] {
            fill(renderer, left + 1..right, strip.clone(), self.groove);
            fill(renderer, left..left + 1, strip, self.groove_edge);
        }
        let fit = self.fit(b.height);
        let end = to_pixel((b.y + STRIP + fit.height + 1.5) * scale);
        if end + 2 < bottom {
            fill(renderer, left..right, end..end + 1, self.end_line);
        }
        if let Some((picture, _)) = &self.content {
            renderer.draw_picture(picture.clone(), Point::new(left as f32 / scale, edge(STRIP + 1.0) as f32 / scale));
        }

        let (from, to) = self.slider(b.height);
        let (above, below) = (edge(from), edge(to));
        let last = holding(to - 1.0);
        renderer.with_layer(b, |renderer| {
            // What is out of view is dimmed.
            let shield = Color { a: 110.0 / 255.0, ..self.background };
            fill(renderer, left..right, top..above, shield);
            fill(renderer, left..right, below..bottom, shield);
            let far = right - 2;
            fill(renderer, left + 1..far + 1, above..below, Color { a: 0.2, ..self.accent });
            // A frame with its corners left out.
            let first = holding(from);
            fill(renderer, left + 2..far - 1, first..first + 1, self.accent);
            fill(renderer, left + 2..far - 1, last..last + 1, self.accent);
            fill(renderer, left..left + 1, first + 2..last, self.accent);
            fill(renderer, far..far + 1, first + 2..last, self.accent);
        });
    }
}

impl<'a, Message: 'a> From<Minimap<'a, Message>> for Element<'a, Message> {
    fn from(map: Minimap<'a, Message>) -> Self {
        Element::new(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_documents_are_overlaid_and_then_thinned_out() {
        let fit = |total| {
            let f = Fit::new(611.0, total);
            (f.overlaid, f.skip, f.rows, f.smooth)
        };
        assert_eq!(fit(20), (1, 1, 20, false));
        assert_eq!(fit(500), (1, 1, 500, false));
        assert_eq!(fit(800), (1, 1, 800, true));
        assert_eq!(fit(1400), (2, 1, 700, true));
        assert_eq!(fit(8000), (6, 2, 666, true));
        assert_eq!(fit(1), (1, 1, 1, false));
    }

    #[test]
    fn a_line_becomes_columns_like_in_kate() {
        let show = |text: &str, runs: &[(usize, [u8; 3])]| -> String {
            let text: Vec<char> = text.chars().collect();
            line(&text, runs, [0; 3], 1).iter().map(|c| c.map_or(' ', |c| char::from(b'.' + c[0]))).collect()
        };
        // Without a language, every other letter.
        assert_eq!(show("aaaa aa", &[]), ".. .");
        // `if` and a string, each with the character after it lost.
        assert_eq!(show("if \"ab\" 1", &[(2, [5; 3]), (3, [0; 3]), (7, [6; 3]), (8, [0; 3]), (9, [7; 3])]), "334444.");
        assert_eq!(show("\ta", &[(1, [0; 3]), (2, [5; 3])]), "    .");
    }
}
