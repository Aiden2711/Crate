//! The text area: gutter, lines and cursor, drawn by one widget. A widget tree per line cost more
//! to build and lay out on every key than the rest of the window together. Text that was on screen
//! last frame keeps its shaped form, so scrolling only shapes the lines that come into view.

use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::text::{self as core_text, Paragraph as _, Renderer as _};
use iced::advanced::widget::{tree, Tree, Widget};
use iced::advanced::{layout, renderer, Clipboard, Layout, Renderer as _, Shell};
use iced::widget::text::{LineHeight, Shaping, Span, Wrapping};
use iced::{alignment, event, mouse, Color, Element, Event, Font, Length, Point, Rectangle, Size};
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::f32::consts::{FRAC_1_SQRT_2, SQRT_2};
use std::rc::Rc;
use iced_tiny_skia::Picture;

type Paragraph = <iced::Renderer as core_text::Renderer>::Paragraph;

pub const MARK_SIZE: f32 = 13.0;
const CHANGE_W: f32 = 3.2;
/// From the start of the bar of a changed line to the end of the gutter.
const CHANGE_LEFT: f32 = 16.8;
/// Room between the numbers and the gutter line that is not for marks.
const EDGE_W: f32 = 5.0;
/// Where Windows has the arrow of wrapped lines as a letter. Its first choice is a picture of one.
const ARROW_FONT: Font = Font::with_name("MS UI Gothic");
/// Top of an underline below the top of its row, per size of the text.
const UNDERLINE_AT: f32 = 1.0;

/// One screen row.
pub struct Row<Message> {
    pub line: usize,
    /// Which of the line's rows this is.
    pub row: usize,
    /// Its line's number; 0 for the further rows of a line, which get an arrow instead.
    pub number: usize,
    pub number_color: Color,
    pub mark: Option<svg::Handle>,
    pub change: Option<Color>,
    pub background: Option<Color>,
    /// The coloured pieces of the row's text; a piece's highlight is its background.
    pub spans: Vec<Span<'static, Message, Font>>,
    pub indent: f32,
    /// Each cursor's position from the start of the text, its width and colour.
    pub carets: Vec<(f32, f32, Color)>,
    /// The cells at which its tabs start.
    pub tabs: Vec<usize>,
}

pub struct EditorView<'a, Message> {
    pub rows: Vec<Row<Message>>,
    pub font: Font,
    pub size: f32,
    pub line_height: f32,
    pub gutter_width: f32,
    pub text_gap: f32,
    /// Extra room between the numbers and the text.
    pub number_gap: f32,
    pub background: Color,
    pub gutter_background: Color,
    pub gutter_line: Color,
    pub wrap_indent: Color,
    pub tab_mark: Color,
    pub tab_width: usize,
    /// Width of a character.
    pub cell: f32,
    pub gutter_line_width: f32,
    pub dragging: bool,
    /// A press or drag on a line and one of its rows.
    pub on_press: Box<dyn Fn(usize, usize) -> Message + 'a>,
    pub on_drag: Box<dyn Fn(usize, usize) -> Message + 'a>,
    pub on_right_press: Box<dyn Fn(usize, usize) -> Message + 'a>,
    pub on_scroll: Box<dyn Fn(mouse::ScrollDelta) -> Message + 'a>,
}

/// Whole pixels from a row at `phase` to one `distance` pixels further down.
fn pixels_down(phase: f32, distance: f32) -> f32 {
    (phase + distance + 0.001).round() - (phase + 0.001).round()
}

/// The two arrow heads that mark a tab, with their tips at whole logical positions as in Kate, and
/// drawn like Qt draws lines without smoothing. Returns the screen pixel they start at, too.
fn tab_marks(x: f32, y: f32, cell: f32, scale: f32, color: Color) -> (Picture, Point) {
    let size = (cell * 0.3).floor().max(1.0);
    let half = (cell / 10.0).max(1.0) * scale / 2.0;
    let (left, top) = (((x - size) * scale - half).floor() - 1.0, ((y - size) * scale - half).floor() - 1.0);
    let second = (x + cell / 3.0).floor();
    let (width, height) = ((((second - x + size) * scale + 2.0 * half).ceil() + 2.0) as usize, ((2.0 * size * scale + 2.0 * half).ceil() + 2.0) as usize);
    let covered = |px: f32, py: f32| {
        [x, second].iter().any(|tip| {
            [-1.0, 1.0].iter().any(|side| {
                let (from_x, from_y) = (px - (tip - size) * scale, py - (y + side * size) * scale);
                // Along and across a line that runs at 45 degrees, square at its ends.
                let (along, across) = ((from_x - side * from_y) * FRAC_1_SQRT_2, (side * from_x + from_y) * FRAC_1_SQRT_2);
                along >= -half && along <= size * scale * SQRT_2 + half && across.abs() <= half
            })
        })
    };
    let ink = color.into_rgba8();
    let pixel = |i: usize| if covered(left + (i % width) as f32 + 0.5, top + (i / width) as f32 + 0.5) { ink } else { [0; 4] };
    (Picture { width, height, pixels: (0..width * height).map(pixel).collect() }, Point::new(left, top))
}

/// Every other pixel, like Qt's `Dense4Pattern`.
fn hatching((width, height): (usize, usize), corner: bool, color: Color) -> Rc<Picture> {
    type Key = (usize, usize, bool, [u8; 4]);
    thread_local!(static CACHE: RefCell<HashMap<Key, Rc<Picture>>> = RefCell::default());
    let ink = color.into_rgba8();
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() > 200 {
            cache.clear();
        }
        let draw = || {
            let pixel = |i: usize| if ((i % width + i / width) % 2 == 0) == corner { ink } else { [0; 4] };
            Rc::new(Picture { width, height, pixels: (0..width * height).map(pixel).collect() })
        };
        cache.entry((width, height, corner, ink)).or_insert_with(draw).clone()
    })
}

/// What a row's shaped text depends on.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key(Vec<(String, [u32; 4], Option<Font>)>);

#[derive(Default)]
struct State {
    font: Option<(Font, f32, usize)>,
    /// Shaped text of the rows on screen, in order.
    rows: Vec<(Key, Paragraph)>,
    numbers: Vec<(usize, Paragraph)>,
    /// What the last frame showed, to tell when the next one is the same rows moved.
    drawn: RefCell<Drawn>,
}

#[derive(Default)]
struct Drawn {
    /// The frame count at the latest draw, what it drew, and what is on screen from before it.
    frame: u64,
    latest: Snapshot,
    shown: Snapshot,
}

#[derive(Default, Clone)]
struct Snapshot {
    bounds: Option<Rectangle>,
    /// See `EditorView::top`.
    phase: f32,
    /// What all rows share: the gutter and the colours behind them.
    style: [u32; 14],
    /// Each row's line and part, everything about how it looked, and whether all of it was visible.
    rows: Vec<((usize, usize), u64, bool)>,
}

fn key<Message>(spans: &[Span<'static, Message, Font>]) -> Key {
    let bits = |c: Option<Color>| c.map_or([0; 4], |c| [c.r, c.g, c.b, c.a].map(f32::to_bits));
    Key(spans.iter().map(|s| (s.text.to_string(), bits(s.color), s.font)).collect())
}

impl<Message> EditorView<'_, Message> {
    /// The top of a screen row, on a whole screen pixel. A line can be 17.5 pixels high, so rows take
    /// 17 and 18 in turn; `phase` says where in that pattern the first one is.
    fn top(&self, bounds: Rectangle, phase: f32, index: usize) -> f32 {
        let scale = iced_tiny_skia::scroll::scale();
        ((bounds.y * scale).round() + pixels_down(phase, index as f32 * self.line_height * scale)) / scale
    }

    /// Top of a row's number. Kate puts a number between two pixels on the upper one, and text on the lower.
    fn number_top(&self, bounds: Rectangle, phase: f32, index: usize) -> f32 {
        let scale = iced_tiny_skia::scroll::scale();
        ((bounds.y * scale).round() + pixels_down(phase, index as f32 * self.line_height * scale - 0.01)) / scale
    }

    fn row_at(&self, bounds: Rectangle, y: f32) -> Option<(usize, usize)> {
        let index = ((y - bounds.y).max(0.0) / self.line_height) as usize;
        self.rows.get(index).or_else(|| self.rows.last()).map(|r| (r.line, r.row))
    }

    /// Everything about a row that changes its pixels.
    fn look(row: &Row<Message>, key: &Key) -> u64 {
        let bits = |c: Color| [c.r, c.g, c.b, c.a].map(f32::to_bits);
        let mut hash = DefaultHasher::new();
        key.hash(&mut hash);
        for span in &row.spans {
            span.highlight.map(|h| match h.background {
                iced::Background::Color(color) => bits(color),
                iced::Background::Gradient(_) => [0; 4],
            }).hash(&mut hash);
            span.underline.hash(&mut hash);
        }
        (row.number, bits(row.number_color), row.indent.to_bits()).hash(&mut hash);
        (row.mark.as_ref().map(svg::Handle::id), row.change.map(bits), row.background.map(bits)).hash(&mut hash);
        for &(x, width, color) in &row.carets {
            (x.to_bits(), width.to_bits(), bits(color)).hash(&mut hash);
        }
        hash.finish()
    }

    /// Tells the renderer when this frame is mostly the last one moved up or down.
    /// Returns the phase of the rows: the one that puts them where the last frame had them.
    fn hint_scroll(&self, state: &State, bounds: Rectangle) -> f32 {
        let height = self.line_height;
        let rows: Vec<_> = self
            .rows
            .iter()
            .zip(&state.rows)
            .enumerate()
            .map(|(i, (row, (key, _)))| ((row.line, row.row), Self::look(row, key), (i + 1) as f32 * height <= bounds.height))
            .collect();
        let bits = |c: Color| [c.r, c.g, c.b, c.a].map(f32::to_bits);
        let mut style = [self.gutter_width.to_bits(); 14];
        style[0] = self.text_gap.to_bits();
        style[1..5].copy_from_slice(&bits(self.background));
        style[5..9].copy_from_slice(&bits(self.gutter_background));
        style[13] ^= (self.tab_width as u32) << 24;
        style[9..13].copy_from_slice(&bits(self.gutter_line));
        let mut new = Snapshot { bounds: Some(bounds), phase: 0.0, style, rows };

        let frame = iced_tiny_skia::scroll::frame();
        let mut drawn = state.drawn.borrow_mut();
        if drawn.frame != frame {
            drawn.shown = std::mem::take(&mut drawn.latest);
            drawn.frame = frame;
        }
        let by = Self::rows_between(&drawn.shown, &new);
        if let Some(by) = by {
            let height = height * iced_tiny_skia::scroll::scale();
            new.phase = (drawn.shown.phase + by as f32 * height).rem_euclid(1.0);
        }
        let hint = by.filter(|&by| by != 0).and_then(|by| self.scroll_between(&drawn.shown, &new, bounds, by));
        iced_tiny_skia::scroll::set(bounds, hint);
        let phase = new.phase;
        drawn.latest = new;
        phase
    }

    /// How many rows the content moved up by, if both frames share a row.
    fn rows_between(old: &Snapshot, new: &Snapshot) -> Option<isize> {
        let (rows, before) = (&new.rows, &old.rows);
        if old.bounds != new.bounds || old.style != new.style || rows.is_empty() || before.is_empty() {
            return None;
        }
        // Rows the content moved up by: where the new top row was, or where the old top row is now.
        before.iter().position(|r| r.0 == rows[0].0).map(|i| i as isize).or_else(|| {
            rows.iter().position(|r| r.0 == before[0].0).map(|i| -(i as isize))
        })
    }

    fn scroll_between(
        &self,
        old: &Snapshot,
        new: &Snapshot,
        bounds: Rectangle,
        by: isize,
    ) -> Option<iced_tiny_skia::scroll::Hint> {
        let (rows, before) = (&new.rows, &old.rows);
        let top = |index| self.top(bounds, new.phase, index);
        let scale = iced_tiny_skia::scroll::scale();
        let dy = pixels_down(old.phase, by as f32 * self.line_height * scale) / scale;
        let bottom = bounds.y + bounds.height;
        let strip = |from: f32, to: f32| Rectangle { x: bounds.x, y: from, width: bounds.width, height: to - from };
        let mut dirty: Vec<Rectangle> = rows
            .iter()
            .enumerate()
            .filter(|(i, row)| {
                let was = i.checked_add_signed(by).and_then(|j| before.get(j));
                !was.is_some_and(|b| b.2 && (b.0, b.1) == (row.0, row.1))
            })
            .map(|(i, _)| strip(top(i), top(i + 1).min(bottom)))
            .collect();
        if dirty.len() > rows.len() / 2 {
            return None;
        }
        // Nothing is left over from before below the last line of the document.
        let end = top(rows.len());
        if end < bottom {
            dirty.push(strip(end, bottom));
        }
        Some(iced_tiny_skia::scroll::Hint { region: bounds, dy, dirty })
    }

    fn shape<'s, Content>(&self, content: Content) -> core_text::Text<Content, Font>
    where
        Content: 's,
    {
        core_text::Text {
            content,
            bounds: Size::INFINITY,
            size: self.size.into(),
            line_height: LineHeight::Absolute(self.line_height.into()),
            font: self.font,
            horizontal_alignment: alignment::Horizontal::Left,
            vertical_alignment: alignment::Vertical::Top,
            shaping: Shaping::Advanced,
            wrapping: Wrapping::None,
        }
    }
}

impl<Message: Clone + 'static> Widget<Message, iced::Theme, iced::Renderer> for EditorView<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&self, tree: &mut Tree, _renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        let state = tree.state.downcast_mut::<State>();
        if state.font != Some((self.font, self.size, self.tab_width)) {
            *state = State { font: Some((self.font, self.size, self.tab_width)), ..State::default() };
        }
        let mut texts: HashMap<Key, Vec<Paragraph>> = HashMap::new();
        for (key, paragraph) in state.rows.drain(..) {
            texts.entry(key).or_default().push(paragraph);
        }
        let mut numbers: HashMap<usize, Paragraph> = state.numbers.drain(..).collect();
        for row in &self.rows {
            let key = key(&row.spans);
            let paragraph = texts
                .get_mut(&key)
                .and_then(Vec::pop)
                .unwrap_or_else(|| Paragraph::with_spans(self.shape(row.spans.as_slice())));
            state.rows.push((key, paragraph));
            let number = numbers.remove(&row.number).unwrap_or_else(|| match row.number {
                0 => Paragraph::with_text(core_text::Text { font: ARROW_FONT, ..self.shape("\u{21aa}") }),
                n => Paragraph::with_text(self.shape(n.to_string().as_str())),
            });
            state.numbers.push((row.number, number));
        }
        layout::atomic(limits, Length::Fill, Length::Fill)
    }

    fn on_event(
        &mut self,
        _tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) -> event::Status {
        let bounds = layout.bounds();
        let Some(position) = cursor.position_over(bounds) else { return event::Status::Ignored };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some((line, row)) = self.row_at(bounds, position.y) {
                    shell.publish((self.on_press)(line, row));
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                if let Some((line, row)) = self.row_at(bounds, position.y) {
                    shell.publish((self.on_right_press)(line, row));
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if self.dragging => {
                if let Some((line, row)) = self.row_at(bounds, position.y) {
                    shell.publish((self.on_drag)(line, row));
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => shell.publish((self.on_scroll)(delta)),
            _ => return event::Status::Ignored,
        }
        event::Status::Captured
    }

    fn mouse_interaction(
        &self,
        _tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let gutter = self.gutter_width;
        let quad = |renderer: &mut iced::Renderer, x: f32, y: f32, width: f32, height: f32, color: Color| {
            renderer.fill_quad(renderer::Quad { bounds: Rectangle { x, y, width, height }, ..Default::default() }, color);
        };
        let phase = self.hint_scroll(state, bounds);
        let mut carets = Vec::new();
        renderer.with_layer(bounds, |renderer| {
            quad(renderer, bounds.x, bounds.y, bounds.width, bounds.height, self.background);
            quad(renderer, bounds.x, bounds.y, gutter, bounds.height, self.gutter_background);
            let line = self.gutter_line_width;
            quad(renderer, bounds.x + gutter - line, bounds.y, line, bounds.height, self.gutter_line);
            let text_x = bounds.x + gutter + self.text_gap;
            for (index, row) in self.rows.iter().enumerate() {
                let y = self.top(bounds, phase, index);
                let height = self.top(bounds, phase, index + 1) - y;
                if let Some(color) = row.background {
                    quad(renderer, bounds.x, y, bounds.width, height, color);
                }
                if let Some(color) = row.change {
                    quad(renderer, bounds.x + gutter - CHANGE_LEFT, y, CHANGE_W, height, color);
                }
                if let Some(handle) = &row.mark {
                    let mark = Rectangle {
                        x: bounds.x + gutter - EDGE_W - MARK_SIZE,
                        y: y + (height - MARK_SIZE) / 2.0,
                        width: MARK_SIZE,
                        height: MARK_SIZE,
                    };
                    renderer.draw_svg(svg::Svg::new(handle.clone()), mark);
                }
                if let Some((_, number)) = state.numbers.get(index) {
                    let right = bounds.x + gutter - EDGE_W - MARK_SIZE - 2.05 - self.number_gap;
                    let mut at = Point::new(right - number.min_width(), self.number_top(bounds, phase, index));
                    if row.number == 0 {
                        at.y -= 0.8; // the arrow's font sits lower
                    }
                    renderer.fill_paragraph(number, at, row.number_color, bounds);
                }
                // Over the highlight of the current line, which covers the gutter too.
                quad(renderer, bounds.x + gutter - line, y, line, height, self.gutter_line);
                if row.indent > 0.0 {
                    let scale = iced_tiny_skia::scroll::scale();
                    let (left, top) = ((text_x * scale + 0.001).round() as usize, (y * scale + 0.001).round() as usize);
                    let size = ((row.indent * scale).round() as usize - 1, (height * scale).round() as usize);
                    renderer.draw_picture(hatching(size, (left + top) % 2 == 0, self.wrap_indent), Point::new(text_x, y));
                }
                for &tab in &row.tabs {
                    let scale = iced_tiny_skia::scroll::scale();
                    // Where the row is before it goes to a whole pixel.
                    let exact = bounds.y + (phase + index as f32 * self.line_height * scale - (phase + 0.001).round()) / scale;
                    // Qt counts the width of text in 64ths.
                    let cell = (self.cell * 64.0).floor() / 64.0;
                    let tip = Point::new((text_x + 3.01 + tab as f32 * cell).floor(), exact + (self.line_height / 2.0).floor() - 1.0);
                    let (picture, at) = tab_marks(tip.x, tip.y, cell, scale, self.tab_mark);
                    renderer.draw_picture(Rc::new(picture), Point::new(at.x / scale, at.y / scale));
                }
                if let Some((_, paragraph)) = state.rows.get(index) {
                    let at = Point::new(text_x + row.indent, y);
                    for (i, span) in row.spans.iter().enumerate() {
                        let Some(highlight) = span.highlight else { continue };
                        for piece in paragraph.span_bounds(i) {
                            quad(renderer, at.x + piece.x, at.y, piece.width, height, match highlight.background {
                                iced::Background::Color(color) => color,
                                iced::Background::Gradient(_) => Color::TRANSPARENT,
                            });
                        }
                    }
                    // Kate's text sits one screen pixel above the baseline of the numbers.
                    renderer.fill_paragraph(paragraph, Point::new(at.x, at.y - 0.8), Color::WHITE, bounds);
                    for (i, span) in row.spans.iter().enumerate().filter(|(_, span)| span.underline) {
                        for piece in paragraph.span_bounds(i) {
                            let y = at.y + (self.size * UNDERLINE_AT).round();
                            quad(renderer, at.x + piece.x, y, piece.width, 0.8, span.color.unwrap_or(row.number_color));
                        }
                    }
                    carets.extend(row.carets.iter().map(|&(x, width, color)| (at.x + x, y, width, height, color)));
                }
            }
        });
        // Above the text, so a block cursor tints the letter under it. The layer is there even
        // when empty, so that every frame has the same layers.
        renderer.with_layer(bounds, |renderer| {
            for &(x, y, width, height, color) in &carets {
                quad(renderer, x, y, width, height, color);
            }
        });
    }
}

impl<'a, Message: Clone + 'static> From<EditorView<'a, Message>> for Element<'a, Message> {
    fn from(view: EditorView<'a, Message>) -> Self {
        Element::new(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row keeps its pixels when the content moves, whichever row was first before.
    #[test]
    fn rows_of_half_pixels_move_by_whole_ones() {
        let height = 17.5;
        let mut phase = 0.0f32;
        for by in [1.0f32, 1.0, -1.0, 3.0, 2.0, -5.0] {
            let next = (phase + by * height).rem_euclid(1.0);
            let moved = pixels_down(phase, by * height);
            for row in 0..60 {
                let before = pixels_down(phase, (row as f32 + by) * height);
                assert_eq!(before - moved, pixels_down(next, row as f32 * height), "row {row} by {by}");
            }
            phase = next;
        }
        assert_eq!((pixels_down(0.0, 17.5), pixels_down(0.0, 35.0)), (18.0, 35.0));
    }
}
