//! Everything Crate draws. Sizes are logical pixels measured from Kate 25.12 with the Breeze style.

use crate::editor_view::{self, EditorView};
use crate::wrap;
use crate::i18n::{t, tf};
use crate::icons::{self, icon, Icon};
use crate::menu::{shortcut_text, Entry, Mark, MenuId, MENU_BAR};
use crate::minimap::{self, Fit, Minimap};
use crate_core::marks::LineMarks;
use crate::prefs::recent_label;
use crate::theme::BreezePalette;
use crate::panels::{BOTTOM_PANEL_H, LEFT_PANEL_W};
use crate::{parse_quick_open_query, App, BottomTab, Dialog, LeftTab, Message};
use crate_core::plugin::{DiagnosticSeverity};
use crate_core::vi::ViMode;
use crate_core::workspace::{DocId, Document, SplitNode, SplitOrientation, ViewSpace, ViewSpaceId};
use crate_syntax::{rainbow_brackets_for_line, HighlightSpan, LangId, RainbowBracket, Style, BOLD, ITALIC, LIGHT, UNDERLINE};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::widget::scrollable::{Direction, Scrollbar};
use iced::widget::text::{LineHeight, Rich, Shaping, Span, Wrapping};
use iced::widget::{
    button, checkbox, column, container, horizontal_space, mouse_area, opaque, row, scrollable, stack, text,
    text_input, Space,
};
use iced::{alignment, font, mouse, Alignment, Background, Border, Color, Element, Font, Length, Padding, Point, Rectangle, Size};
use std::cell::RefCell;
use std::collections::HashMap;

/// 9 pt Segoe UI, the Windows interface font Kate uses.
pub const UI_SIZE: f32 = 12.0;
pub const UI_FONT: Font = if cfg!(windows) { Font::with_name("Segoe UI") } else { Font::DEFAULT };
// On Linux, "any monospace font" can land on a thin Courier; the packages all bring DejaVu.
pub(crate) const EDITOR_FONT: Font = Font::with_name(if cfg!(windows) { "Courier New" } else { "DejaVu Sans Mono" });

const MENU_BAR_H: f32 = 29.0;
const TOOLBAR_H: f32 = 45.0;
const SIDE_BAR_W: f32 = 45.0;
const TAB_BAR_H: f32 = 30.0;
const PATH_BAR_H: f32 = 16.0;
const BOTTOM_BAR_H: f32 = 31.0;
const STATUS_BAR_H: f32 = 24.0;
const FIND_BAR_H: f32 = 35.2;
const REPLACE_BAR_H: f32 = 112.0;
pub const MINIMAP_W: f32 = 60.0;
const MENU_ITEM_H: f32 = 26.0;
const MENU_RULE_H: f32 = 7.0;
const MENU_PAD: f32 = 10.0;
/// Room for folding marks, in documents with syntax highlighting.
const FOLDING_W: f32 = 2.0;
/// Longer lines are drawn without highlighting.
const MAX_STYLED_LINE: usize = 2048;

/// Padding above centred text that moves it down one screen pixel, to where Qt puts it.
const LOWER: f32 = 1.6;
/// Opacity of the text of what cannot be used now.
pub(crate) const DISABLED: f32 = 0.286;
/// Lines Kate draws two screen pixels wide at 125%.
const THICK: f32 = 1.6;

/// Kate colours the mini-map of documents up to this many lines.
const COLOURED_MAP: usize = 7500;

/// A mini-map's content, kept until the text changes.
pub struct Map {
    doc: DocId,
    serial: u64,
    dark: bool,
    /// Its left edge in the window, which decides how it falls on the screen's pixels.
    x: f32,
    content: minimap::Content,
}

impl Map {
    /// Whether this is the picture of a document.
    pub fn shows(&self, doc: DocId) -> bool {
        self.doc == doc
    }

    fn suits(&self, doc: DocId, fit: Fit, x: f32, dark: bool) -> bool {
        (self.doc, self.content.fit, self.x, self.dark) == (doc, fit, x, dark)
    }
}

type Row<'a> = iced::widget::Row<'a, Message>;

/// Frame and padding around a menu's rows.
const MENU_FRAME: f32 = 4.0;

fn entry_height(entry: &Entry) -> f32 {
    if matches!(entry, Entry::Separator) { MENU_RULE_H } else { MENU_ITEM_H }
}

/// How large a menu is and which columns it has.
struct MenuShape {
    marks: bool,
    icons: bool,
    width: f32,
    height: f32,
}

impl MenuShape {
    fn of(entries: &[Entry]) -> Self {
        let items = || entries.iter().filter_map(|e| match e {
            Entry::Item(item) => Some(item),
            Entry::Separator => None,
        });
        let marks = items().any(|i| i.mark != Mark::None);
        let icons = items().any(|i| i.icon.is_some());
        let widest = |of: &dyn Fn(&crate::menu::Item) -> Option<String>| items().filter_map(of).map(|s| label_width(&s).ceil()).fold(0.0, f32::max);
        // Kate leaves room after a label that has a shortcut.
        let name = items().map(|i| label_width(&i.label).ceil() + if i.shortcut.is_empty() || i.sub.is_some() { 0.0 } else { 16.0 }).fold(0.0, f32::max);
        let keys = widest(&|i| (!i.shortcut.is_empty() && i.sub.is_none()).then(|| shortcut_text(i.shortcut)));
        let before = 12.8 + if marks { 24.0 } else { 0.0 } + if icons { 20.0 } else { 0.0 };
        let after = if keys > 0.0 { keys + 36.0 } else { 30.4 };
        let height = entries.iter().map(entry_height).sum::<f32>() + 2.0 * MENU_FRAME;
        Self { marks, icons, width: (before + name + after).ceil(), height }
    }
}

/// The box before an entry that is on or off: square, or round for one of several.
fn mark_box<'a>(p: BreezePalette, mark: Mark, enabled: bool) -> Element<'a, Message> {
    let (on, radius) = match mark {
        Mark::None => return Space::with_width(16).into(),
        Mark::Check(on) => (on, 3.0),
        Mark::Radio(on) => (on, 8.0),
    };
    let fade = |c: Color| if enabled { c } else { Color { a: 0.5, ..c } };
    let inside: Element<'a, Message> = match mark {
        Mark::Check(true) => icon(Icon::Tick, 16.0, fade(p.fg)).into(),
        Mark::Radio(true) => fill_round(p.fg, 4.0),
        _ => Space::new(0, 0).into(),
    };
    let edge = fade(if on { p.accent } else { p.border });
    let back = fade(if on { p.box_on } else { p.box_bg });
    container(inside)
        .center_x(16)
        .center_y(16)
        .style(move |_| container::Style { background: Some(back.into()), border: border(edge, radius), ..Default::default() })
        .into()
}

fn fill_round<'a>(color: Color, size: f32) -> Element<'a, Message> {
    container(Space::new(size * 1.5, size * 1.5))
        .style(move |_| container::Style { background: Some(color.into()), border: border(color, size), ..Default::default() })
        .into()
}

// ---------------------------------------------------------------- measuring

/// Width the menu bar needs in the current language. The window is not allowed to be narrower.
pub fn menu_bar_width() -> f32 {
    MENU_BAR.iter().map(|(_, n)| menu_title_width(n)).sum()
}

/// Kate's items are whole numbers wide, with the text centred in them.
fn menu_title_width(name: &'static str) -> f32 {
    label_width(t(name)).ceil() + 2.0 * MENU_PAD
}

/// Kate's tool bar texts that open a dialog, which end in dots, take a little more room.
fn tool_text_width(name: &'static str) -> f32 {
    label_width(t(name)).ceil() + if name.ends_with("...") { 1.0 } else { 0.0 }
}

type Paragraph = <iced::Renderer as core_text::Renderer>::Paragraph;

fn paragraph(content: &str, font: Font, size: f32) -> Paragraph {
    Paragraph::with_text(core_text::Text {
        content,
        bounds: Size::INFINITY,
        size: size.into(),
        line_height: LineHeight::default(),
        font,
        horizontal_alignment: alignment::Horizontal::Left,
        vertical_alignment: alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::None,
    })
}

/// Width of interface text; measured once per string.
pub(crate) fn label_width(label: &str) -> f32 {
    thread_local!(static CACHE: RefCell<HashMap<String, f32>> = RefCell::default());
    if let Some(w) = CACHE.with(|c| c.borrow().get(label).copied()) {
        return w;
    }
    let w = paragraph(label, UI_FONT, UI_SIZE).min_bounds().width;
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 2000 {
            c.clear(); // bookmark previews and file names are unbounded
        }
        c.insert(label.to_owned(), w);
    });
    w
}

/// X position of a column in a line of editor text.
pub fn column_x(line: &str, col: usize, size: f32) -> f32 {
    if col == 0 {
        return 0.0;
    }
    // A sentinel keeps trailing spaces from being trimmed out of the measurement.
    let mut prefix: String = line.chars().take(col).collect();
    prefix.push('|');
    let width = |s: &str| paragraph(s, EDITOR_FONT, size).min_bounds().width;
    width(&prefix) - width("|")
}

/// Column nearest to an x position in a line of editor text.
pub fn column_at(line: &str, size: f32, x: f32) -> usize {
    let hit = paragraph(line, EDITOR_FONT, size).hit_test(Point::new(x, size / 2.0));
    let byte = hit.map_or(0, core_text::Hit::cursor).min(line.len());
    line.char_indices().take_while(|(i, _)| *i < byte).count()
}

/// Width of one character of editor text.
pub fn cell_width(size: f32) -> f32 {
    thread_local! {
        static LAST: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    }
    // Asked for every line of every frame, so the font is only measured when its size changes.
    let (of, width) = LAST.get();
    if of == size {
        return width;
    }
    let width = column_x("0000000000", 10, size) / 10.0;
    LAST.set((size, width));
    width
}

pub fn line_height(font_size: f32) -> f32 {
    (font_size * 1.133).ceil()
}

/// Space between the gutter border and the text.
pub fn text_gap(code: bool) -> f32 {
    if code { 3.996 } else { 3.0 }
}

/// `code` is a document with syntax highlighting, where Kate leaves room for its folding marks.
pub fn gutter_width(total_lines: usize, font_size: f32, code: bool) -> f32 {
    let digits = total_lines.max(1).ilog10() as f32 + 1.0;
    24.0 + digits * (font_size * 0.6).ceil() + if code { FOLDING_W } else { 0.0 }
}

/// Kate shows untitled documents without a file number until there are several.
pub fn doc_title(doc: &Document) -> String {
    match (&doc.path, doc.title.strip_prefix("Untitled")) {
        (None, Some(" (1)")) => t("Untitled").to_owned(),
        (None, Some(number)) => format!("{}{number}", t("Untitled")),
        _ => doc.title.clone(),
    }
}

// ---------------------------------------------------------------- styles

pub(crate) fn fill<'a>(
    content: impl Into<Element<'a, Message>>,
    background: Color,
) -> iced::widget::Container<'a, Message> {
    container(content).style(move |_| container::Style { background: Some(background.into()), ..Default::default() })
}

pub(crate) fn hline<'a>(color: Color) -> Element<'a, Message> {
    fill(Space::new(Length::Fill, 1), color).into()
}

fn vline<'a>(color: Color) -> Element<'a, Message> {
    fill(Space::new(1, Length::Fill), color).into()
}

/// One line of interface text; file names may need font fallback.
pub(crate) fn label<'a>(content: impl text::IntoFragment<'a>, color: Color) -> iced::widget::Text<'a> {
    text(content).size(UI_SIZE).color(color).shaping(Shaping::Advanced).wrapping(Wrapping::None)
}

pub(crate) fn border(color: Color, radius: f32) -> Border {
    Border { color, width: 1.0, radius: radius.into() }
}

/// Flat button that gets a Breeze highlight frame on hover; `on` keeps it highlighted.
pub(crate) fn flat(p: BreezePalette, on: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let (background, frame) = match status {
            button::Status::Pressed => (Some(Color { a: 0.35, ..p.accent }), p.accent),
            button::Status::Hovered => (Some(p.accent_soft), p.accent),
            _ if on => (Some(p.accent_soft), Color::TRANSPARENT),
            _ => (None, Color::TRANSPARENT),
        };
        button::Style { background: background.map(Background::Color), text_color: p.fg, border: border(frame, 4.0), ..Default::default() }
    }
}

/// A button of a bar that shows what is open: grey and framed while it is.
fn stays(p: BreezePalette, on: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = flat(p, false)(theme, status);
        if on && status == button::Status::Active {
            style.background = Some(p.pressed_bg.into());
            style.border = border(p.header_line, 5.0);
        }
        style
    }
}

/// Raised push button.
pub(crate) fn push_style(p: BreezePalette) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: Some(Background::Color(if status == button::Status::Pressed { p.accent_soft } else { p.button_bg })),
        text_color: p.fg,
        border: border(if status == button::Status::Hovered { p.accent } else { p.border }, 4.0),
        ..Default::default()
    }
}

/// Full-width list row.
fn row_style(p: BreezePalette, selected: bool, base: Color) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let background = match status {
            _ if selected => Color { a: 0.4, ..p.accent },
            button::Status::Hovered | button::Status::Pressed => p.accent_soft,
            _ => base,
        };
        button::Style { background: Some(background.into()), text_color: p.fg, ..Default::default() }
    }
}

fn scroll_style(p: BreezePalette) -> impl Fn(&iced::Theme, scrollable::Status) -> scrollable::Style {
    move |_, status| {
        let active = !matches!(status, scrollable::Status::Active);
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color: if active { p.accent } else { Color { a: 0.6, ..p.fg_muted } },
                border: Border { radius: 4.0.into(), ..Default::default() },
            },
        };
        scrollable::Style { container: container::Style::default(), vertical_rail: rail, horizontal_rail: rail, gap: None }
    }
}

pub(crate) fn vscroll<'a>(p: BreezePalette, content: impl Into<Element<'a, Message>>) -> scrollable::Scrollable<'a, Message> {
    scrollable(content)
        .direction(Direction::Vertical(Scrollbar::new().width(8).scroller_width(8).margin(6).spacing(0)))
        .style(scroll_style(p))
}

fn input<'a>(p: BreezePalette, id: &'static str, hint: &str, value: &str) -> text_input::TextInput<'a, Message> {
    text_input(hint, value).id(text_input::Id::new(id)).size(UI_SIZE).padding([4, 7]).style(move |_, status| {
        let frame = match status {
            text_input::Status::Focused | text_input::Status::Hovered => p.accent,
            _ => p.border,
        };
        text_input::Style {
            background: p.view_bg.into(),
            border: border(frame, 4.0),
            icon: p.fg_muted,
            placeholder: p.fg_muted,
            value: p.fg,
            selection: Color { a: 0.5, ..p.accent },
        }
    })
}

fn check<'a>(p: BreezePalette, name: &'static str, on: bool, msg: Message) -> Element<'a, Message> {
    checkbox(t(name), on).text_shaping(Shaping::Advanced)
        .on_toggle(move |_| msg.clone())
        .size(16)
        .spacing(5)
        .text_size(UI_SIZE)
        .style(move |_, status| {
            let hovered = matches!(status, checkbox::Status::Hovered { .. });
            checkbox::Style {
                background: if on { Color { a: 0.4, ..p.accent } } else { p.button_bg }.into(),
                icon_color: p.fg,
                border: border(if on || hovered { p.accent } else { p.fg_muted }, 3.0),
                text_color: Some(p.fg),
            }
        })
        .into()
}

fn push_button<'a>(p: BreezePalette, name: &'static str, msg: Message) -> button::Button<'a, Message> {
    button(container(label(t(name), p.fg)).center_y(Length::Fill)).height(26).padding([0, 9]).style(push_style(p)).on_press(msg)
}

/// List row with an optional icon.
fn list_row<'a>(
    p: BreezePalette,
    which: Option<Icon>,
    content: String,
    indent: f32,
    selected: bool,
    base: Color,
    msg: Message,
) -> Element<'a, Message> {
    let mut r = row![Space::with_width(indent)].spacing(5).align_y(Alignment::Center).height(Length::Fill);
    if let Some(i) = which {
        r = r.push(icon(i, 16.0, p.fg));
    }
    button(r.push(label(content, p.fg)))
        .width(Length::Fill)
        .height(24)
        .padding(Padding { left: 1.0, right: 4.0, ..Padding::ZERO })
        .clip(true)
        .style(row_style(p, selected, base))
        .on_press(msg)
        .into()
}

// ---------------------------------------------------------------- layout

impl App {
    fn bottom_height(&self) -> f32 {
        let mut h = BOTTOM_BAR_H;
        if self.bottom.is_some() {
            h += BOTTOM_PANEL_H;
        }
        if self.prefs.show_status {
            h += STATUS_BAR_H;
        }
        if self.find_open {
            h += self.find_bar_height();
        }
        h
    }

    fn find_bar_height(&self) -> f32 {
        match (self.find_show_replace, self.find_is_narrow()) {
            (false, _) => FIND_BAR_H,
            (true, false) => REPLACE_BAR_H,
            (true, true) => REPLACE_BAR_H + 38.0,
        }
    }

    /// Whether the Replace bar's buttons need a row of their own.
    fn find_is_narrow(&self) -> bool {
        self.window_size.width - self.center_x() < 760.0
    }

    /// Where the find bar and the panes start: after the side bar and any open tool view.
    fn center_x(&self) -> f32 {
        self.side_bar_w() + if self.left.is_some() { LEFT_PANEL_W + THICK } else { 0.0 }
    }

    /// Window rectangle of one pane, without its tab and path bars.
    pub fn view_rect(&self, vs_id: ViewSpaceId) -> Rectangle {
        fn find(node: &SplitNode, r: Rectangle, id: ViewSpaceId) -> Option<Rectangle> {
            match node {
                SplitNode::Leaf(leaf) => (*leaf == id).then_some(r),
                SplitNode::Split { orientation, ratio, first, second } => {
                    let (a, b) = match orientation {
                        SplitOrientation::Vertical => {
                            let w = (r.width - 1.0) * ratio;
                            (Rectangle { width: w, ..r }, Rectangle { x: r.x + w + 1.0, width: r.width - w - 1.0, ..r })
                        }
                        SplitOrientation::Horizontal => {
                            let h = (r.height - 1.0) * ratio;
                            (Rectangle { height: h, ..r }, Rectangle { y: r.y + h + 1.0, height: r.height - h - 1.0, ..r })
                        }
                    };
                    find(first, a, id).or_else(|| find(second, b, id))
                }
            }
        }
        let x = self.center_x();
        let y = self.top_bars_h();
        // Qt counts a window in whole units.
        let window = Size::new(self.window_size.width.round(), self.window_size.height.round());
        let area = Rectangle {
            x,
            y,
            width: (window.width - x).max(1.0),
            height: (window.height - y - self.bottom_height()).max(1.0),
        };
        let r = find(&self.split_root, area, vs_id).unwrap_or(area);
        let bars = if self.prefs.show_tabs { TAB_BAR_H } else { 0.0 } + if self.prefs.show_path { PATH_BAR_H } else { 0.0 };
        Rectangle { y: r.y + bars, height: (r.height - bars).max(1.0), ..r }
    }

    /// Whole lines that fit in a pane.
    pub fn visible_lines(&self, vs_id: ViewSpaceId) -> usize {
        ((self.view_rect(vs_id).height / line_height(self.font_size)) as usize).max(1)
    }

    /// The palette, as Kate shows it with and without the keyboard focus.
    pub(crate) fn colors(&self) -> BreezePalette {
        if self.window_focused { self.palette } else { self.palette.unfocused() }
    }

    pub fn view(&self) -> Element<'_, Message> {
        let p = self.colors();
        let mut center = row![].height(Length::Fill);
        if self.prefs.show_sidebars {
            center = center.push(self.side_bar()).push(vline(p.border));
        }
        if let Some(tab) = self.left {
            center = center.push(self.left_panel(tab)).push(fill(Space::new(THICK, Length::Fill), p.border));
        }
        let mut main = column![self.split_node(&self.split_root)].width(Length::Fill).height(Length::Fill);
        if self.find_open {
            main = main.push(self.find_bar());
        }
        if let Some(tab) = self.bottom {
            main = main.push(self.bottom_panel(tab));
        }
        center = center.push(main);

        let mut page = column![];
        if self.prefs.show_menubar {
            page = page.push(self.menu_bar());
        }
        if self.prefs.show_toolbar {
            page = page.push(self.toolbar());
        }
        page = page.push(center);
        page = page.push(self.bottom_bar());
        if self.prefs.show_status {
            page = page.push(self.status_bar());
        }

        let page = container(page).height(self.window_size.height.round());
        let mut layers = stack![fill(page, p.window_bg).width(Length::Fill).height(Length::Fill)];
        if self.quick_open_open {
            layers = layers.push(dismiss_layer(0.0)).push(self.quick_open());
        }
        if let Some(list) = self.completion_list() {
            layers = layers.push(list);
        }
        if let Some(id) = self.menu {
            let bar = self.prefs.show_menubar && id != MenuId::Context;
            layers = layers.push(dismiss_layer(if bar { MENU_BAR_H } else { 0.0 }));
            for popup in self.menu_popups(id) {
                layers = layers.push(popup);
            }
        }
        if let Some(dialog) = self.dialog {
            layers = layers.push(opaque(container(self.dialog_box(dialog)).center(Length::Fill).style(|_| {
                container::Style { background: Some(Color { a: 0.4, ..Color::BLACK }.into()), ..Default::default() }
            })));
        }
        if let Some(prompt) = self.save_prompt {
            layers = layers.push(opaque(container(self.save_dialog(prompt.doc)).center(Length::Fill).style(|_| {
                container::Style { background: Some(Color { a: 0.4, ..Color::BLACK }.into()), ..Default::default() }
            })));
        }
        layers.into()
    }

    /// "Close Document" question, with Kate's three answers. Enter saves and Esc cancels.
    fn save_dialog(&self, id: DocId) -> Element<'_, Message> {
        let p = self.colors();
        let name = self.docs.get(id).map(doc_title).unwrap_or_default();
        let question = tf("The document \"{}\" has been modified. Do you want to save your changes or discard them?", &[&name]);
        let save = push_button(p, "Save", Message::PromptSave).style(move |theme, status| {
            let mut style = push_style(p)(theme, status);
            style.border.color = p.accent; // default answer
            style
        });
        container(
            column![
                text(t("Close Document")).shaping(Shaping::Advanced).size(15).color(p.fg),
                row![
                    icon(Icon::Diagnostics, 32.0, p.fg),
                    text(question).size(UI_SIZE).color(p.fg).shaping(Shaping::Advanced).width(Length::Fill),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
                row![
                    horizontal_space(),
                    save,
                    push_button(p, "Discard", Message::PromptDiscard),
                    push_button(p, "Cancel", Message::Escape),
                ]
                .spacing(6),
            ]
            .spacing(14),
        )
        .width(440)
        .padding(16)
        .style(move |_| container::Style { background: Some(p.window_bg.into()), border: border(p.border, 6.0), ..Default::default() })
        .into()
    }

    // ------------------------------------------------------------ menus and toolbar

    fn menu_bar(&self) -> Element<'_, Message> {
        let p = self.colors();
        let mut r = row![];
        for (id, name) in MENU_BAR {
            let open = self.menu == Some(id);
            let title = button(container(label(t(name), p.fg)).center(Length::Fill))
                .width(menu_title_width(name))
                .height(if open { MENU_BAR_H } else { MENU_BAR_H - 4.0 })
                .padding(0)
                .style(move |theme, status| if open {
                    button::Style { background: Some(p.accent.into()), text_color: p.fg, ..Default::default() }
                } else {
                    flat(p, false)(theme, status)
                })
                .on_press(Message::OpenMenu(Some(id)));
            let top = if open { 0.0 } else { 2.0 };
            r = r.push(mouse_area(container(title).padding(Padding { top, ..Padding::ZERO })).on_enter(Message::HoverMenu(id)));
        }
        fill(r, p.header_bg).height(MENU_BAR_H).width(Length::Fill).into()
    }

    fn side_bar_w(&self) -> f32 {
        if self.prefs.show_sidebars { SIDE_BAR_W } else { 0.0 }
    }

    fn top_bars_h(&self) -> f32 {
        (if self.prefs.show_menubar { MENU_BAR_H } else { 0.0 }) + if self.prefs.show_toolbar { TOOLBAR_H } else { 0.0 }
    }

    /// Where a menu opens: the corner of its frame.
    fn menu_origin(&self, id: MenuId) -> (f32, f32) {
        let bar = if self.prefs.show_menubar { MENU_BAR_H } else { 0.0 };
        if id == MenuId::SearchMode {
            return (self.center_x() + 52.6, self.window_size.height);
        }
        if id == MenuId::Context {
            return self.context_at;
        }
        if id == MenuId::Recent {
            return (9.0 + self.tool_button_width("New"), bar + TOOLBAR_H - 8.0);
        }
        let x: f32 = MENU_BAR.iter().take_while(|(m, _)| *m != id).map(|(_, n)| menu_title_width(n)).sum();
        ((x - 1.0).max(0.0), (bar - 1.0).max(0.0))
    }

    /// The open menu and its open submenus, each placed over the window.
    fn menu_popups(&self, id: MenuId) -> Vec<Element<'_, Message>> {
        let mut popups = Vec::new();
        let mut entries = self.menu_entries(id);
        let (mut x, mut y) = self.menu_origin(id);
        let mut parent: Option<(f32, f32)> = None;
        for level in 0.. {
            let shape = MenuShape::of(&entries);
            // Beside its parent: to the left of it when there is no room on the right.
            if let Some((left, width)) = parent {
                x = left + width - 4.8;
                if x + shape.width > self.window_size.width {
                    x = left - shape.width + 4.8;
                }
            }
            let x_at = x.min(self.window_size.width - shape.width).max(0.0);
            let height = shape.height.min(self.window_size.height - 4.0);
            let y_at = if parent.is_some() || matches!(id, MenuId::SearchMode | MenuId::Context) { y.min(self.window_size.height - height).max(0.0) } else { y };
            let next = self.submenu.get(level).copied().filter(|&i| matches!(entries.get(i), Some(Entry::Item(item)) if item.sub.as_ref().is_some_and(|s| !s.is_empty())));
            let popup = self.menu_box(&entries, &shape, level, next, (self.window_size.height - y_at).max(60.0));
            popups.push(container(opaque(popup)).padding(Padding { top: y_at, left: x_at, ..Padding::ZERO }).into());
            let Some(i) = next else { break };
            let above: f32 = entries[..i].iter().map(entry_height).sum();
            (parent, y) = (Some((x_at, shape.width)), y_at + above);
            let Entry::Item(item) = entries.swap_remove(i) else { break };
            entries = item.sub.unwrap_or_default();
        }
        popups
    }

    /// The words on offer, in a box under the cursor, or over it near the bottom.
    fn completion_list(&self) -> Option<Element<'_, Message>> {
        const ROWS: usize = 10;
        const ROW_H: f32 = 22.0;
        let list = self.completing()?;
        let doc = self.docs.get(list.doc)?;
        let p = self.colors();
        let vs = self.viewspaces.get(&self.active_vs)?;
        let top = vs.view_states.get(&list.doc).map_or((0, 0), |s| (s.scroll_line, s.scroll_row));
        let rows = self.line_rows(self.active_vs, list.doc, doc, list.from.line);
        let row = wrap::row_of(&rows, list.from.col);
        // Screen rows between the top of the view and the word.
        let mut down = 0;
        let mut line = doc.buffer.shown_at_or_before(top.0);
        while line < list.from.line && down < 1000 {
            down += self.line_rows(self.active_vs, list.doc, doc, line).len();
            line = doc.buffer.next_shown(line);
        }
        let down = (down + row).saturating_sub(top.1);
        let rect = self.view_rect(self.active_vs);
        let text = Self::row_text(doc.buffer.line(list.from.line), &rows, row, 4096);
        let size = self.font_size;
        let left = rect.x + gutter_width(doc.buffer.len_lines(), size, self.is_code(list.doc)) + text_gap(self.is_code(list.doc));
        let indent = rows[row].indent as f32 * cell_width(size);
        let x = left + indent + column_x(&text, list.from.col.saturating_sub(rows[row].ch), size);
        // The ten around the chosen one.
        let first = list.selected.saturating_sub(ROWS - 1).min(list.words.len().saturating_sub(ROWS));
        let shown = &list.words[first..(first + ROWS).min(list.words.len())];
        let longest = shown.iter().map(|w| w.chars().count()).max().unwrap_or(0);
        let width = (longest as f32 * 8.0 + 32.0).clamp(160.0, 420.0);
        let height = shown.len() as f32 * ROW_H + 2.0;
        let below = rect.y + (down + 1) as f32 * line_height(size);
        let y = if below + height > self.window_size.height { (below - line_height(size) - height).max(0.0) } else { below };
        let x = x.min(self.window_size.width - width).max(0.0);
        let mut col = column![].width(width - 2.0);
        for (i, word) in shown.iter().enumerate() {
            let index = first + i;
            let lit = index == list.selected;
            let entry = button(container(label(word.clone(), p.fg)).height(Length::Fill).align_y(Alignment::Center))
                .width(Length::Fill)
                .height(ROW_H)
                .padding(Padding { left: 8.0, ..Padding::ZERO })
                .style(move |_, status| button::Style {
                    background: (lit || matches!(status, button::Status::Hovered)).then(|| p.menu_hover.into()),
                    text_color: p.fg,
                    ..Default::default()
                })
                .on_press(Message::PickCompletion(index));
            col = col.push(entry);
        }
        let body = container(col)
            .padding(1)
            .style(move |_| container::Style { background: Some(p.menu_bg.into()), border: border(p.border, 4.0), ..Default::default() });
        let placed = column![Space::with_height(y), row![Space::with_width(x), opaque(body)]];
        Some(placed.into())
    }

    fn menu_box<'a>(&self, entries: &[Entry], shape: &MenuShape, level: usize, open: Option<usize>, room: f32) -> Element<'a, Message> {
        let p = self.colors();
        let mut col = column![].width(shape.width - 2.0 * MENU_FRAME);
        for (i, entry) in entries.iter().enumerate() {
            let Entry::Item(item) = entry else {
                col = col.push(container(hline(p.border)).padding(Padding { left: 9.0 - MENU_FRAME, right: 9.0 - MENU_FRAME, top: 3.0, bottom: 3.0 }).height(MENU_RULE_H));
                continue;
            };
            let color = if item.enabled() { p.fg } else { Color { a: DISABLED, ..p.fg } };
            let mut line = row![].height(Length::Fill).align_y(Alignment::Center);
            line = line.push(Space::with_width(11.2 - MENU_FRAME));
            if shape.marks {
                line = line.push(container(mark_box(p, item.mark, item.enabled())).width(24));
            }
            if shape.icons {
                let art: Element<'a, Message> = match item.icon {
                    Some(which) => icon(which, 16.0, color).into(),
                    None => Space::with_width(16).into(),
                };
                line = line.push(container(art).width(20));
            }
            line = line.push(Space::with_width(1.6));
            line = line.push(label(item.label.clone(), color)).push(horizontal_space());
            if item.sub.is_some() {
                line = line.push(icon(Icon::Right, 12.0, color)).push(Space::with_width(18.4 - 6.0 - MENU_FRAME));
            } else {
                if !item.shortcut.is_empty() {
                    line = line.push(label(shortcut_text(item.shortcut), Color { a: color.a * 0.7, ..p.fg }));
                }
                line = line.push(Space::with_width(32.8 - MENU_FRAME));
            }
            let lit = open == Some(i);
            let has_sub = item.sub.as_ref().is_some_and(|s| !s.is_empty());
            let press = match &item.action {
                _ if has_sub => Some(Message::HoverEntry(level, Some(i))),
                Some(action) => Some(Message::MenuPick(Box::new(action.clone()))),
                None => None,
            };
            let row = button(line).width(Length::Fill).height(MENU_ITEM_H).padding(0).style(move |_, status| {
                let on = lit || matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: on.then(|| p.menu_hover.into()),
                    text_color: p.fg,
                    border: border(if on { p.menu_hover_edge } else { Color::TRANSPARENT }, 5.0),
                    ..Default::default()
                }
            });
            let row = row.on_press_maybe(press);
            col = col.push(mouse_area(row).on_enter(Message::HoverEntry(level, has_sub.then_some(i))));
        }
        let body: Element<'a, Message> = if shape.height > room { vscroll(p, col).height(room - 8.0).into() } else { col.into() };
        // Two lines make the frame.
        let inner = container(body).padding(MENU_FRAME - 1.0).style(move |_| container::Style { border: border(p.menu_shade, 4.0), ..Default::default() });
        container(inner)
            .padding(1)
            .style(move |_| container::Style { background: Some(p.menu_bg.into()), border: border(p.border, 5.0), ..Default::default() })
            .into()
    }

    /// The Configure box, or the About box.
    fn dialog_box(&self, dialog: Dialog) -> Element<'_, Message> {
        let p = self.colors();
        let title = |s: String| text(s).shaping(Shaping::Advanced).size(15).color(p.fg);
        let body = match dialog {
            Dialog::Configure => {
                let mut col = column![title(tf("Configure {}...", &[&"Crate"])), label(t("Plugins"), p.fg_muted)].spacing(8);
                for (on, m) in self.plugins.manifests() {
                    let line = row![mark_box(p, Mark::Check(on), true), label(m.name, p.fg)].spacing(8).align_y(Alignment::Center);
                    col = col.push(button(line).padding([2, 4]).style(flat(p, false)).on_press(Message::TogglePlugin(m.id, !on)));
                }
                col.push(push_button(p, "Load Plugins from ./plugins", Message::LoadExternalPlugins))
            }
            Dialog::About => column![
                row![icon(Icon::AppLogo, 48.0, p.fg), title(format!("Crate {}", env!("CARGO_PKG_VERSION")))].spacing(12).align_y(Alignment::Center),
                label(t("Crate - Advanced Text Editor"), p.fg),
                label("MIT OR Apache-2.0", p.fg_muted),
            ]
            .spacing(8),
        };
        container(column![body, row![horizontal_space(), push_button(p, "Close", Message::CloseDialog)]].spacing(14))
            .width(380)
            .padding(16)
            .style(move |_| container::Style { background: Some(p.window_bg.into()), border: border(p.border, 6.0), ..Default::default() })
            .into()
    }

    fn tool_button_width(&self, name: &'static str) -> f32 {
        tool_text_width(name) + 42.0
    }

    fn toolbar(&self) -> Element<'_, Message> {
        let p = self.colors();
        // Like Kate, drop to icons only when the labels do not fit.
        let all: f32 = ["New", "Open...", "Save", "Save As...", "Undo", "Redo"].iter().map(|n| self.tool_button_width(n)).sum();
        let compact = all + 45.0 > self.window_size.width;
        let tool = |which: Icon, name: &'static str, msg: Option<Message>| {
            let dim = |a| if msg.is_some() { p.fg } else { Color { a, ..p.fg } };
            let color = dim(DISABLED);
            let mut content = row![icon(which, 22.0, dim(0.15))].spacing(4).height(Length::Fill).align_y(Alignment::Center);
            if !compact {
                content = content.push(label(t(name), color));
            }
            button(content)
                .width(if compact { 38.0 } else { self.tool_button_width(name) })
                .height(34)
                .padding(Padding { left: 8.0, ..Padding::ZERO })
                .style(flat(p, false))
                .on_press_maybe(msg)
        };
        let separator = || container(fill(Space::new(THICK, Length::Fill), p.header_line)).height(33.6).padding(Padding { left: 2.0, right: 4.0 - THICK, ..Padding::ZERO });
        let recent = button(container(icon(Icon::Down, 13.6, p.fg)).center(Length::Fill).padding(Padding { top: LOWER, ..Padding::ZERO }))
            .width(18)
            .height(34)
            .padding(0)
            .style(flat(p, self.menu == Some(MenuId::Recent)))
            .on_press(Message::OpenMenu(Some(MenuId::Recent)));

        let mut r = row![
            tool(Icon::New, "New", Some(Message::NewDoc)),
            tool(Icon::Open, "Open...", Some(Message::OpenFileDialog)),
            recent,
        ]
        .spacing(2)
        .align_y(Alignment::Center);
        if let Some(doc) = self.active_doc_id().and_then(|id| self.docs.get(id)) {
            let ctrl = |key| Message::Shortcut(key, iced::keyboard::Modifiers::CTRL);
            r = r
                .push(separator())
                .push(tool(Icon::Save, "Save", Some(Message::SaveDoc)))
                .push(tool(Icon::SaveAs, "Save As...", Some(Message::SaveDocAs)))
                .push(separator())
                .push(tool(Icon::Undo, "Undo", doc.buffer.can_undo().then(|| ctrl("z"))))
                .push(tool(Icon::Redo, "Redo", doc.buffer.can_redo().then(|| ctrl("y"))));
        }
        let bar = fill(r, p.header_bg)
            .width(Length::Fill)
            .height(TOOLBAR_H)
            .padding(Padding { left: 7.0, bottom: 1.0, ..Padding::ZERO })
            .align_y(Alignment::Center)
            .clip(true);
        // Kate's line sits one screen pixel above the end of the bar.
        stack![bar, column![Space::with_height(TOOLBAR_H - 1.2), hline(p.header_line)]].into()
    }

    // ------------------------------------------------------------ side and bottom tool views

    fn side_bar(&self) -> Element<'_, Message> {
        let p = self.colors();
        let tab = |which: Icon, size: f32, tab: LeftTab| {
            button(container(icon(which, size, p.fg)).center(Length::Fill))
                .width(41.6)
                .height(41.6)
                .padding(0)
                .style(stays(p, self.left == Some(tab)))
                .on_press(Message::ToggleLeft(tab))
        };
        let mut col = column![].spacing(2.4);
        for (name, which, view) in [
            ("Documents", Icon::Documents, LeftTab::Documents),
            ("Projects", Icon::Project, LeftTab::Project),
            ("Git", Icon::Git, LeftTab::Git),
            ("Symbol Outline", Icon::Symbols, LeftTab::Symbols),
        ] {
            if self.shows_button(name) {
                col = col.push(tab(which, 32.0, view));
            }
        }
        container(col).width(SIDE_BAR_W - 1.0).height(Length::Fill).padding(Padding { top: 2.2, left: 1.2, right: 1.2, bottom: 4.0 }).into()
    }

    fn bottom_bar(&self) -> Element<'_, Message> {
        let p = self.colors();
        let tab = |which: Icon, name: &'static str, tab: BottomTab| {
            button(row![icon(which, 16.0, p.fg), container(label(t(name), p.fg)).center_x(label_width(t(name)).ceil()).padding(Padding { top: LOWER, ..Padding::ZERO })].spacing(6).height(Length::Fill).align_y(Alignment::Center))
                .width(label_width(t(name)).ceil() + 34.0)
                .height(26)
                .padding([0, 6])
                .style(stays(p, self.bottom == Some(tab)))
                .on_press(Message::ToggleBottom(tab))
        };
        let mut r = row![].align_y(Alignment::Center);
        for (which, name, view) in [
            (Icon::Output, "Output", BottomTab::Output),
            (Icon::Diagnostics, "Diagnostics", BottomTab::Diagnostics),
            (Icon::Find, "Search", BottomTab::Search),
            (Icon::ProjectInfo, "Project", BottomTab::Project),
            (Icon::Terminal, "Terminal", BottomTab::Terminal),
        ] {
            if self.shows_button(name) {
                r = r.push(tab(which, name, view));
            }
        }
        r = r.push(horizontal_space());
        if self.toast_at.is_some() {
            r = r.push(container(label(self.status_msg.as_str(), p.fg_muted)).max_width(self.window_size.width * 0.45).clip(true));
        }
        if self.vi.enabled {
            r = r.push(Space::with_width(14)).push(label(self.vi_label(), p.accent));
        }
        let bar = container(r)
            .width(Length::Fill)
            .height(BOTTOM_BAR_H - 1.0)
            .padding(Padding { right: 10.0, ..Padding::ZERO })
            .align_y(Alignment::Center);
        column![hline(p.bottom_line), bar].into()
    }

    fn vi_label(&self) -> String {
        if self.vi.mode == ViMode::Command {
            format!(":{}", self.vi.command_buf)
        } else {
            format!("VI: {}", self.vi.mode.label())
        }
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let p = self.colors();
        let mut r = row![].spacing(16).align_y(Alignment::Center);
        if let Some((id, doc)) = self.active_doc_id().and_then(|id| Some((id, self.docs.get(id)?))) {
            let cur = self.active_cursor();
            r = r.push(label(format!("{} {}, {} {}", t("Line"), cur.line + 1, t("Column"), cur.col + 1), p.fg));
            if doc.buffer.modified {
                r = r.push(label(t("Modified"), p.modified));
            }
            r = r.push(horizontal_space());
            if let Some((_, _, b)) = self.git_blame.as_ref().filter(|(d, l, _)| (*d, *l) == (id, cur.line)) {
                r = r.push(label(format!("{} {}: {}", b.hash, b.author, b.summary), p.fg_muted));
            }
            if let Some(c) = self.doc_configs.get(&id) {
                let indent = if c.replace_tabs { format!("Spaces: {}", c.indent_width) } else { format!("Tabs: {}", c.tab_width) };
                r = r.push(label(indent, p.fg_muted));
            }
            r = r.push(label(self.doc_langs.get(&id).map_or("Plain Text", |l| l.display_name()), p.fg));
            r = r.push(label(doc.buffer.eol.label(), p.fg_muted));
            r = r.push(label(doc.buffer.encoding.label(), p.fg_muted));
        }
        let bar = container(r).width(Length::Fill).height(STATUS_BAR_H - 1.0).padding([0, 10]).align_y(Alignment::Center);
        column![hline(p.border), bar].into()
    }

    // ------------------------------------------------------------ find bar and quick open

    /// Kate's Find bar, or with `find_show_replace` its Replace bar.
    fn find_bar(&self) -> Element<'_, Message> {
        let p = self.colors();
        // Green with a match and red without, as Kate tints the field.
        let tint = (!self.find_query.is_empty()).then(|| if self.find_matches.is_empty() { p.not_found_bg } else { p.found_bg });
        let flat_icon = |which: Icon, on: bool, msg: Option<Message>| {
            let color = if msg.is_some() { p.fg } else { Color { a: DISABLED, ..p.fg } };
            button(container(icon(which, 16.0, color)).center(Length::Fill))
                .width(26)
                .height(26)
                .padding(0)
                .style(move |theme, status| {
                    let mut style = flat(p, false)(theme, status);
                    if on {
                        style.background = Some(p.pressed_bg.into());
                        style.border = border(p.border, 4.0);
                    }
                    style
                })
                .on_press_maybe(msg)
        };
        let field = |id: &'static str, value: &str, tint: Option<Color>, height: f32, on_input: fn(String) -> Message, on_submit: Message| -> Element<'_, Message> {
            let back = fill(Space::new(Length::Fill, Length::Fill), p.view_bg).width(Length::Fill).height(Length::Fill);
            let tinted = container(fill(Space::new(Length::Fill, Length::Fill), tint.unwrap_or(Color::TRANSPARENT))).padding(Padding { top: 3.0, bottom: 3.0, left: 4.0, right: 4.0 });
            let entry = text_input("", value)
                .id(text_input::Id::new(id))
                .size(UI_SIZE)
                .padding(Padding { top: (height - UI_SIZE * 1.3) / 2.0, bottom: (height - UI_SIZE * 1.3) / 2.0, left: 7.2, right: 52.0 })
                .style(move |_, status| text_input::Style {
                    background: Color::TRANSPARENT.into(),
                    border: border(if matches!(status, text_input::Status::Focused) { p.accent } else { p.border }, 5.0),
                    icon: p.fg_muted,
                    placeholder: p.fg_muted,
                    value: p.fg,
                    selection: p.accent,
                })
                .on_input(on_input)
                .on_submit(on_submit);
            let mut inside = row![horizontal_space()].spacing(8).align_y(Alignment::Center);
            if !value.is_empty() {
                let clear = button(icon(Icon::ClearLocation, 16.0, p.fg)).padding(0).style(|_, _| button::Style::default()).on_press(on_input(String::new()));
                inside = inside.push(clear);
            }
            inside = inside.push(icon(Icon::Down, 12.0, Color { a: 0.4, ..p.fg })).push(Space::with_width(6));
            stack![back, tinted, entry, container(inside).height(Length::Fill).align_y(Alignment::Center)].height(height).into()
        };
        let search = field(crate::FIND_INPUT_ID, &self.find_query, tint, if self.find_show_replace { 32.0 } else { 32.8 }, Message::FindQueryChanged, Message::FindSubmit);
        let case = flat_icon(Icon::Superscript, self.find_case_sensitive, Some(Message::FindToggleCase));
        let next = flat_icon(Icon::Down, false, Some(Message::FindNext));
        let previous = flat_icon(Icon::Up, false, Some(Message::FindPrev));
        let options = flat_icon(Icon::Options, self.find_show_replace, Some(Message::ToggleFind(!self.find_show_replace)));
        let close = flat_icon(Icon::TabClose, false, Some(Message::CloseFind));

        if !self.find_show_replace {
            let bar = row![
                Space::with_width(7),
                label(t("F&ind:").replace('&', ""), p.fg),
                Space::with_width(5.6),
                search,
                Space::with_width(7),
                next,
                Space::with_width(7),
                previous,
                Space::with_width(8.4),
                case,
                Space::with_width(20),
                options,
                Space::with_width(8),
                close,
                Space::with_width(0.6),
            ]
            .align_y(Alignment::Center);
            return container(bar).height(FIND_BAR_H).padding(Padding { top: 2.4, ..Padding::ZERO }).into();
        }

        let names = [t("F&ind:").replace('&', ""), t("Replace:").to_owned(), t("Mode:").to_owned()];
        let label_w = names.iter().map(|n| label_width(n)).fold(46.2, f32::max);
        let tag = |name: &'static str, height: f32| container(label(t(name), p.fg)).width(label_w).height(height).align_x(Alignment::End).align_y(Alignment::Center);
        let line = |name: &'static str, height: f32, content: Element<'static, Message>, end: Element<'static, Message>| {
            row![tag(name, height), Space::with_width(6.4), content, container(end).width(34).center_x(34)].height(height).align_y(Alignment::Center)
        };
        let replace = field("replace-input", &self.find_replace, None, 31.2, Message::FindReplaceChanged, Message::ReplaceCurrent);
        let mode_name = crate::menu::SEARCH_MODES.iter().find(|m| m.0 == self.find_mode).map_or("Plain text", |m| m.1);
        let mode = button(row![label(t(mode_name), p.fg), horizontal_space(), icon(Icon::Down, 12.0, p.fg)].align_y(Alignment::Center).height(Length::Fill))
            .width(148.8)
            .height(30.4)
            .padding([0, 8])
            .style(push_style(p))
            .on_press(Message::OpenMenu(Some(MenuId::SearchMode)));
        let push = |name: &'static str, which: Option<Icon>, msg: Message| {
            let wide = label_width(t(name)).ceil() + if which.is_some() { 36.0 } else { 15.0 };
            let mut content = row![].spacing(6).align_y(Alignment::Center);
            if let Some(which) = which {
                content = content.push(icon(which, 16.0, p.fg));
            }
            button(container(content.push(label(t(name), p.fg))).center(Length::Fill)).width(wide.max(82.4)).height(30.4).padding(0).style(push_style(p)).on_press(msg)
        };
        let left = row![mode, case, flat_icon(Icon::SelectAll, false, None)].spacing(8).align_y(Alignment::Center);
        let right = row![next, previous, push("Replace", None, Message::ReplaceCurrent), push("Replace All", None, Message::ReplaceAll), push("Find All", Some(Icon::Find), Message::FindAll), options]
            .spacing(8)
            .align_y(Alignment::Center);
        let mut col = column![
            line("Find:", 32.0, search, close.into()),
            Space::with_height(6.4),
            line("Replace:", 31.2, replace, Space::new(0, 0).into()),
            Space::with_height(8),
        ];
        if self.find_is_narrow() {
            col = col.push(line("Mode:", 30.4, left.push(horizontal_space()).into(), Space::new(0, 0).into()));
            col = col.push(Space::with_height(7.6)).push(line("", 30.4, row![horizontal_space(), right].into(), Space::new(0, 0).into()));
        } else {
            col = col.push(line("Mode:", 30.4, left.push(horizontal_space()).push(right).into(), Space::new(0, 0).into()));
        }
        container(col).height(self.find_bar_height()).padding(Padding { top: 3.2, ..Padding::ZERO }).into()
    }

    /// Kate's centered popup below the toolbar.
    fn quick_open(&self) -> Element<'_, Message> {
        const MAX_SHOWN: usize = 12;
        let p = self.colors();
        let (query, _) = parse_quick_open_query(&self.quick_open_query);
        let mut list = column![];
        for (i, (_, id, path)) in self.quick_open_candidates(query).into_iter().take(MAX_SHOWN).enumerate() {
            let Some(doc) = id.and_then(|id| self.docs.get(id)) else { continue };
            let text = path.as_deref().map_or_else(|| doc_title(doc), recent_label);
            // Untitled documents have no path, so documents are selected by id.
            let msg = Message::QuickOpenDoc(doc.id);
            list = list.push(list_row(p, Some(Icon::for_file(&doc.title)), text, 0.0, i == 0, p.view_bg, msg));
        }
        let width = (self.window_size.width * 0.5).clamp(360.0, 700.0);
        let popup = container(
            column![
                input(p, crate::QUICK_OPEN_ID, t("File name, or :line"), &self.quick_open_query)
                    .on_input(Message::QuickOpenInput)
                    .on_submit(Message::QuickOpenAccept)
                    .padding(7),
                fill(list, p.view_bg).width(Length::Fill),
            ]
            .spacing(4),
        )
        .width(width)
        .padding(6)
        .style(move |_| container::Style { background: Some(p.window_bg.into()), border: border(p.border, 5.0), ..Default::default() });
        let left = (self.window_size.width - width) / 2.0;
        container(opaque(popup)).padding(Padding { top: MENU_BAR_H + TOOLBAR_H, left, ..Padding::ZERO }).into()
    }

    // ------------------------------------------------------------ panes

    fn split_node(&self, node: &SplitNode) -> Element<'_, Message> {
        let p = self.colors();
        match node {
            SplitNode::Leaf(id) => self.pane(*id),
            SplitNode::Split { orientation, ratio, first, second } => {
                let (a, b) = (self.split_node(first), self.split_node(second));
                let part = |share: f32| Length::FillPortion((share * 1000.0).round().max(1.0) as u16);
                match orientation {
                    SplitOrientation::Vertical => row![container(a).width(part(*ratio)), vline(p.border), container(b).width(part(1.0 - ratio))].width(Length::Fill).height(Length::Fill).into(),
                    SplitOrientation::Horizontal => column![container(a).height(part(*ratio)), hline(p.border), container(b).height(part(1.0 - ratio))].width(Length::Fill).height(Length::Fill).into(),
                }
            }
        }
    }

    fn pane(&self, vs_id: ViewSpaceId) -> Element<'_, Message> {
        let Some(vs) = self.viewspaces.get(&vs_id) else {
            return Space::new(Length::Fill, Length::Fill).into();
        };
        let doc = vs.active_doc.and_then(|id| Some((id, self.docs.get(id)?)));
        let body = match doc {
            Some((id, doc)) => {
                let text = self.editor(vs_id, vs, id, doc);
                if self.prefs.show_path { column![self.path_bar(doc), text].into() } else { text }
            }
            None => self.welcome(vs_id),
        };
        let mut pane = column![].width(Length::Fill).height(Length::Fill);
        if self.prefs.show_tabs {
            pane = pane.push(self.tab_bar(vs_id, vs));
        }
        pane.push(body).into()
    }

    fn tab_bar<'a>(&'a self, vs_id: ViewSpaceId, vs: &'a ViewSpace) -> Element<'a, Message> {
        const END_W: f32 = 56.0;
        let p = self.colors();
        let focused = vs_id == self.active_vs;
        let here = move |msg: Message| Message::InView(vs_id, Box::new(msg));

        let tab = |which: Icon, title: String, modified: bool, active: bool, select: Message, close: Message| {
            let top = if active && focused { p.highlight } else { Color::TRANSPARENT };
            let color = if active { p.fg } else { p.fg_muted };
            let title_w = label_width(&title).ceil();
            let shown = if modified { Icon::Save } else { which };
            let face = button(
                row![
                    container(icon(shown, 16.0, p.fg)).padding(Padding { bottom: 1.0, ..Padding::ZERO }),
                    container(label(title, color)).center_x(title_w).padding(Padding { top: LOWER, ..Padding::ZERO }),
                    button(icon(Icon::TabClose, 16.0, Color { a: 0.45, ..p.fg })).padding(0).style(flat(p, false)).on_press(here(close.clone())),
                ]
                .spacing(8)
                .height(Length::Fill)
                .align_y(Alignment::Center),
            )
            .height(Length::Fill)
            .padding(Padding { left: 7.0, right: 7.0, ..Padding::ZERO })
            .style(move |_, status| button::Style {
                background: Some(Background::Color(match status {
                    _ if active => p.window_bg,
                    button::Status::Hovered => p.accent_soft,
                    _ => Color::TRANSPARENT,
                })),
                text_color: color,
                ..Default::default()
            })
            .on_press(here(select));
            // The rounded bar on top of the current tab, line by line.
            let line = |inset: f32, alpha: f32| {
                let color = Color { a: top.a * alpha, ..top };
                container(fill(Space::new(Length::Fill, 0.8), color)).padding(Padding { left: inset, right: inset, ..Padding::ZERO })
            };
            let accent = active.then(|| {
                column![Space::with_height(0.4), line(2.4, 1.0), line(1.4, 1.0), line(0.8, 1.0), line(0.8, 0.26)].height(Length::Fill)
            });
            // The rounding, too small to see, keeps the line soft like Kate's instead of on whole pixels.
            let side = move || {
                container(Space::new(1, Length::Fill)).style(move |_| container::Style {
                    background: active.then_some(p.border.into()),
                    border: Border { radius: 0.01.into(), ..Default::default() },
                    ..Default::default()
                })
            };
            let bottom = hline(if active { p.window_bg } else { p.border });
            mouse_area(
                // `Shrink` columns take the width of the tab itself.
                column![
                    stack![row![side(), face, side()]].push_maybe(accent).height(TAB_BAR_H - 1.0),
                    bottom,
                ]
                .width(Length::Shrink),
            )
            .on_middle_press(here(close))
        };

        let mut tabs = row![];
        for &id in &vs.tabs {
            if let Some(doc) = self.docs.get(id) {
                tabs = tabs.push(tab(
                    Icon::for_file(&doc.title),
                    doc_title(doc),
                    doc.buffer.modified,
                    vs.active_doc == Some(id),
                    Message::SelectDoc(id),
                    Message::CloseDoc(id),
                ));
            }
        }
        if vs.active_doc.is_none() {
            tabs = tabs.push(tab(Icon::AppLogo, t("Welcome").to_owned(), false, true, Message::ShowWelcome, Message::CloseWelcome));
        }
        let tabs = scrollable(tabs)
            .direction(Direction::Horizontal(Scrollbar::new().width(0).scroller_width(0)))
            .height(TAB_BAR_H);

        let nav = |which, msg: Option<Message>| {
            let color = if msg.is_some() { p.fg } else { Color { a: 0.5, ..p.fg } };
            // Kate's arrows are drawn smaller than its icons.
            let size = if matches!(which, Icon::Left | Icon::Right) { 12.8 } else { 16.0 };
            button(container(icon(which, size, color)).center(Length::Fill))
                .width(27)
                .height(27)
                .padding(0)
                .style(flat(p, false))
                .on_press_maybe(msg.map(here))
        };
        let back = vs.history.can_go_back().then_some(Message::HistoryBack);
        let forward = vs.history.can_go_forward().then_some(Message::HistoryForward);
        let left = row![nav(Icon::Left, back), nav(Icon::Right, forward)].spacing(1);
        let right = row![nav(Icon::QuickOpen, Some(Message::ToggleQuickOpen)), nav(Icon::Split, Some(Message::SplitVertical))].spacing(1);
        let end = |r: Row<'a>| container(r).padding(Padding { left: 1.0, ..Padding::ZERO }).width(END_W).height(TAB_BAR_H - 1.0).align_y(Alignment::Center);
        // The line under the tabs is interrupted by the active tab, which is drawn over it.
        let line = row![Space::with_width(END_W), hline(p.border), Space::with_width(END_W)];
        let strip = stack![
            column![Space::with_height(TAB_BAR_H - 1.0), line],
            row![end(left), container(tabs).width(Length::Fill), end(right)],
        ];
        container(strip).height(TAB_BAR_H).into()
    }

    fn path_bar<'a>(&'a self, doc: &'a Document) -> Element<'a, Message> {
        let p = self.colors();
        let shown: Element<'_, Message> = match &doc.path {
            Some(path) => {
                // Like Kate: from the project's folder, or else the whole path without the drive.
                let base = self.project.as_ref().map(|_| &self.workspace_root);
                let rel = base.and_then(|root| path.strip_prefix(root).ok()).unwrap_or(path);
                let mut parts = row![Space::with_width(3)].align_y(Alignment::Center);
                let names = rel.components().filter_map(|c| match c {
                    std::path::Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                    _ => None,
                });
                let mut gap = 0.0;
                for (i, name) in names.enumerate() {
                    if i > 0 {
                        parts = parts.push(container(icon(Icon::Right, 8.0, p.path_fg)).padding(Padding { left: 5.0 + gap, right: 5.0, ..Padding::ZERO }));
                    }
                    if Some(name.as_str()) == path.file_name().and_then(|n| n.to_str()) {
                        parts = parts.push(icon(Icon::for_file(&name), 16.0, p.fg)).push(Space::with_width(6));
                    }
                    // Qt gives a label a whole number of units.
                    gap = label_width(&name).round() - label_width(&name);
                    parts = parts.push(label(name, p.path_fg));
                }
                parts.into()
            }
            None => label(doc_title(doc), p.path_fg).into(),
        };
        container(shown).height(PATH_BAR_H).width(Length::Fill).align_y(Alignment::Center).clip(true).into()
    }

    fn editor<'a>(&'a self, vs_id: ViewSpaceId, vs: &'a ViewSpace, doc_id: DocId, doc: &'a Document) -> Element<'a, Message> {
        let p = self.colors();
        let size = self.font_size;
        let tab_width = self.use_tabs_of(doc_id);
        let lh = line_height(size);
        let focused = vs_id == self.active_vs;
        let st = vs.view_states.get(&doc_id).cloned().unwrap_or_default();
        let rect = self.view_rect(vs_id);
        let total = doc.buffer.len_lines().max(1);
        let start = doc.buffer.shown_at_or_before(st.scroll_line.min(total - 1));

        let spans = self.hl_cache.get(&doc_id).map_or(&[][..], Vec::as_slice);
        let rainbow_on = self.plugins.is_enabled("rainbow-parens");
        let bookmarks_on = self.plugins.is_enabled("bookmarks");
        let diagnostics = doc.url.as_ref().and_then(|u| self.lsp_diagnostics.get(u)).map_or(&[][..], Vec::as_slice);
        let carets = if focused { self.carets(doc_id) } else { vec![(st.anchor, st.cursor)] };
        let selections: Vec<(usize, usize)> = if focused {
            carets.iter().map(|&c| crate::carets::chosen(&doc.buffer, c)).filter(|r| r.0 < r.1).collect()
        } else {
            Vec::new()
        };
        let matches = if focused && self.find_open { self.find_matches.as_slice() } else { &[] };
        let gutter_w = gutter_width(doc.buffer.len_lines(), size, self.is_code(doc_id));
        let block_caret = self.vi.enabled && !matches!(self.vi.mode, ViMode::Insert);
        // Cells across the text, and a bound on the characters that can show without word wrap.
        let cell = cell_width(size);
        let columns = self.text_cols(vs_id, doc) + 8;
        let max_rows = (rect.height / lh).ceil() as usize;
        let marks = doc.buffer.marks();

        // Only the colours and matches that can reach the screen: searching the whole list again
        // for every row is far too slow on a huge line.
        let view_start = doc.buffer.line_to_byte(start);
        let last_seen = (1..max_rows).fold(start, |l, _| doc.buffer.next_shown(l).min(total));
        let view_end = doc.buffer.line_to_byte((last_seen + 1).min(total));
        // Made when a line of ordinary length first needs it: with a huge line it would be a copy of
        // nearly every span.
        let near = std::cell::OnceCell::new();
        let near_matches: Vec<(usize, usize)> = matches.iter().copied().filter(|&(s, e)| s < view_end && e > view_start).collect();

        let brackets: Vec<usize> = focused.then(|| doc.buffer.bracket_pair(st.cursor)).flatten().map_or_else(Vec::new, |(a, b)| vec![a, b]);
        let mut rows = Vec::with_capacity(max_rows);
        let mut depth = 0usize;
        let mut line = start;
        while line < total && rows.len() < max_rows {
            let parts = self.line_rows(vs_id, doc_id, doc, line);
            let slice = doc.buffer.line(line);
            let first = if line == start { st.scroll_row.min(parts.len() - 1) } else { 0 };
            if first > 0 && rainbow_on {
                depth = self.depth_at(doc_id, doc, line, parts[first].byte, depth);
            }
            let line_byte = doc.buffer.line_to_byte(line);
            let current = st.cursor.line == line;
            let mut drawn = first;
            // A line much longer than the screen: narrow to what its drawn rows cover.
            let long = (slice.byte_len() > MAX_STYLED_LINE).then(|| {
                let from = line_byte + parts[first].byte;
                let to = parts.get(first + max_rows).map_or(line_byte + slice.byte_len(), |r| line_byte + r.byte);
                let matches: Vec<_> = near_matches.iter().copied().filter(|&(s, e)| s < to && e > from).collect();
                (spans_between(spans, from, to), matches)
            });
            let (line_spans, line_matches) = match &long {
                Some((spans, matches)) => (spans, matches),
                None => (near.get_or_init(|| spans_between(spans, view_start, view_end)), &near_matches),
            };
            for i in first..parts.len() {
                if rows.len() == max_rows {
                    break;
                }
                let part = parts[i];
                let limit = if self.prefs.wrap { usize::MAX } else { columns };
                let content = Self::row_text(slice, &parts, i, limit);
                let content = content.as_str();
                let byte = line_byte + part.byte;

                // Continuation rows have no number or mark.
                let mark = (i == 0)
                    .then(|| {
                        diagnostics
                            .iter()
                            .find(|d| d.line == line)
                            .map(|d| {
                                let error = d.severity == DiagnosticSeverity::Error;
                                (if error { Icon::Error } else { Icon::Diagnostics }, if error { p.diag_error } else { p.diag_warn })
                            })
                            .or_else(|| (bookmarks_on && doc.bookmarks.contains(&line)).then_some((Icon::Bookmark, p.bookmark)))
                    })
                    .flatten()
                    .map(|(which, color)| icons::handle(which, editor_view::MARK_SIZE, color));
                let change = marks.get(line).filter(|_| doc.path.is_some()).map(|saved| if saved { p.line_saved } else { p.line_changed });
                let rainbow = if rainbow_on {
                    let (brackets, next) = rainbow_brackets_for_line(content, depth);
                    depth = next;
                    brackets
                } else {
                    Vec::new()
                };
                let row_carets = carets
                    .iter()
                    .filter(|c| focused && c.1.line == line && wrap::row_of(&parts, c.1.col) == i)
                    .filter_map(|c| {
                        let (width, color) = if block_caret { ((size * 0.6).round(), Color { a: 0.5, ..p.cursor_fg }) } else { (THICK, p.cursor_fg) };
                        Some((column_x(content, c.1.col.checked_sub(part.ch)?, size), width, color))
                    })
                    .collect();
                let mut spans = highlighted_line(content, byte, line_spans, &rainbow, &selections, line_matches, &brackets, &p);
                // What is folded away is shown by a mark after the line that stays.
                if i + 1 == parts.len() && doc.buffer.folds().iter().any(|f| f.0 == line) {
                    spans.push(iced::widget::text::Span::new(" \u{2026}").color(p.line_number_active).background(p.selection_bg));
                }
                rows.push(editor_view::Row {
                    line,
                    row: i,
                    number: if i == 0 { line + 1 } else { 0 },
                    number_color: if current && focused { p.line_number_active } else { p.line_number },
                    mark,
                    change,
                    background: (current && focused).then_some(p.active_line_bg),
                    spans,
                    indent: (part.indent as f32 * cell).floor(),
                    tabs: wrap::tabs(content, part.indent),
                    carets: row_carets,
                });
                drawn = i + 1;
            }
            // Brackets past the part drawn still count for the lines below.
            let unseen = slice.byte_len() > parts[0].byte && !self.prefs.wrap;
            // Only worth counting if a line below is still to be drawn.
            if rainbow_on && rows.len() < max_rows && (unseen || drawn < parts.len()) {
                let from = if self.prefs.wrap { parts[drawn.min(parts.len() - 1)].byte } else { parts[0].byte };
                let seen = if self.prefs.wrap { 0 } else { Self::row_text(slice, &parts, 0, columns).len() };
                depth = depth_after(slice.byte_slice((from + seen).min(slice.byte_len())..), depth);
            }
            let next = doc.buffer.next_shown(line);
            if rainbow_on && rows.len() < max_rows && next < total {
                for hidden in line + 1..next {
                    depth = depth_after(doc.buffer.line(hidden), depth);
                }
            }
            line = next;
        }

        let text_area = Element::from(EditorView {
            rows,
            font: EDITOR_FONT,
            size,
            line_height: lh,
            gutter_width: gutter_w,
            text_gap: text_gap(self.is_code(doc_id)),
            number_gap: if self.is_code(doc_id) { FOLDING_W } else { 0.0 },
            background: p.editor_bg,
            gutter_background: p.gutter_bg,
            gutter_line: p.gutter_line,
            wrap_indent: p.wrap_indent,
            tab_mark: p.tab_mark,
            tab_width,
            cell,
            gutter_line_width: if self.is_code(doc_id) { 1.0 } else { THICK },
            dragging: self.dragging.is_some(),
            on_press: Box::new(move |line, row| Message::LineMouseDown(vs_id, doc_id, line, row)),
            on_drag: Box::new(move |line, row| Message::LineMouseDrag(vs_id, doc_id, line, row)),
            on_right_press: Box::new(move |line, row| Message::LineRightPress(vs_id, doc_id, line, row)),
            on_scroll: Box::new(move |delta| Message::Wheel(vs_id, delta)),
        });
        if !self.shows_minimap(rect.width) {
            return text_area;
        }
        let map = container(self.minimap(vs_id, doc, start, rect)).width(MINIMAP_W);
        let area = row![container(text_area).width(rect.width - MINIMAP_W), map].width(Length::Fill).height(Length::Fill);
        area.into()
    }

    fn minimap<'a>(&self, vs_id: ViewSpaceId, doc: &Document, scroll_line: usize, rect: Rectangle) -> Minimap<'a, Message> {
        let p = self.colors();
        let total = doc.buffer.len_lines();
        let (fit, x) = map_place(rect, total);
        let map = self.maps.get(&vs_id).filter(|m| m.suits(doc.id, fit, x, p.is_dark));
        Minimap {
            total_lines: total,
            scroll_line,
            page: self.visible_lines(vs_id),
            last_top: self.last_top(vs_id, doc),
            content: map.map(|m| (m.content.picture.clone(), m.content.fit)),
            background: p.editor_bg,
            groove: p.groove_bg,
            groove_edge: p.groove_edge,
            end_line: p.minimap_end,
            accent: p.highlight,
            on_scroll: Box::new(move |line| Message::InView(vs_id, Box::new(Message::ScrollTo(line)))),
        }
    }

    /// The panes whose mini-map does not show the current text, and whether it shows something else
    /// altogether, or nothing.
    fn stale_maps(&self) -> impl Iterator<Item = (ViewSpaceId, DocId, bool)> + '_ {
        self.viewspaces.iter().filter_map(|(&vs_id, vs)| {
            let doc = self.docs.get(vs.active_doc?)?;
            let rect = self.view_rect(vs_id);
            let (fit, x) = map_place(rect, doc.buffer.len_lines());
            let map = self.maps.get(&vs_id);
            let current = map.is_some_and(|m| m.serial == doc.buffer.serial() && m.suits(doc.id, fit, x, self.palette.is_dark));
            let same = map.is_some_and(|m| (m.doc, m.dark, m.x) == (doc.id, self.palette.is_dark, x));
            (self.shows_minimap(rect.width) && !current).then_some((vs_id, doc.id, !same))
        })
    }

    pub fn maps_are_stale(&self) -> bool {
        self.stale_maps().next().is_some()
    }

    /// Draws the mini-maps that are missing, if that takes no time worth noticing.
    pub fn add_missing_maps(&mut self) {
        const QUICK: usize = 200_000;
        for (vs_id, doc_id, missing) in self.stale_maps().collect::<Vec<_>>() {
            if missing && self.docs.get(doc_id).is_some_and(|d| d.buffer.len_bytes() < QUICK) {
                self.draw_map(vs_id, doc_id);
            }
        }
    }

    /// Draws the mini-maps again once their text has been left alone for a tick.
    pub fn refresh_maps(&mut self) {
        for (vs_id, doc_id, missing) in self.stale_maps().collect::<Vec<_>>() {
            let Some(serial) = self.docs.get(doc_id).map(|d| d.buffer.serial()) else { continue };
            if missing || self.map_seen.insert(vs_id, serial) == Some(serial) {
                self.draw_map(vs_id, doc_id);
            }
        }
        self.maps.retain(|id, _| self.viewspaces.contains_key(id));
    }

    fn draw_map(&mut self, vs_id: ViewSpaceId, doc_id: DocId) {
        const BATCH: usize = 100_000;
        let Some(doc) = self.docs.get(doc_id) else { return };
        let (p, total) = (self.palette, doc.buffer.len_lines());
        let (fit, x) = map_place(self.view_rect(vs_id), total);
        let lang = self.doc_langs.get(&doc_id).copied().unwrap_or(LangId::PlainText);
        let coloured = lang != LangId::PlainText && total <= COLOURED_MAP;
        let plain = rgb8(p.editor_fg);
        // Colours are asked for in batches of lines, not for each line on its own.
        let mut spans: (std::ops::Range<usize>, Vec<HighlightSpan>) = (0..0, Vec::new());
        let syntax = &mut self.syntax;
        let line = |line: usize| {
            let text: Vec<char> = doc.buffer.line_prefix(line, 2 * minimap::COLUMNS * fit.overlaid).chars().collect();
            if !coloured || text.is_empty() {
                return minimap::line(&text, &[], plain, fit.overlaid);
            }
            let start = doc.buffer.line_to_byte(line);
            if !spans.0.contains(&start) {
                let size = doc.buffer.len_bytes();
                let end = doc.buffer.line_to_byte(doc.buffer.byte_to_cursor((start + BATCH).min(size)).line + 1).max(start + 1);
                spans = (start..end, syntax.highlight(doc_id, lang, doc.buffer.rope(), start..end.min(size)));
            }
            minimap::line(&text, &colour_runs(&text, start, &spans.1, &p), plain, fit.overlaid)
        };
        let unmarked = LineMarks::default();
        let marks = if doc.path.is_some() { doc.buffer.marks() } else { &unmarked };
        let content = minimap::draw(fit, x, total, line, marks, map_marks(&p));
        let serial = doc.buffer.serial();
        self.maps.insert(vs_id, Map { doc: doc_id, serial, dark: p.is_dark, x, content });
    }

    // ------------------------------------------------------------ welcome page

    fn welcome(&self, vs_id: ViewSpaceId) -> Element<'_, Message> {
        const GAP: f32 = 20.0;
        const LIST_H: f32 = 200.0;
        const HEADER_H: f32 = 139.0;
        const BODY_H: f32 = 530.0;
        let p = self.colors();
        let area = self.view_rect(vs_id);
        let area = Size::new(area.width, area.height + PATH_BAR_H);
        // Kate's sizes, unless the language needs more room.
        let fit = |min: f32, names: &[&'static str]| names.iter().map(|n| label_width(t(n))).fold(min, f32::max);
        let side_w = fit(113.0, &["New File", "Open File...", "Open Folder...", "New Session", "Manage Sessions..."]) + 16.0;
        let help_w = fit(97.0, &["Visit homepage", "Get involved", "Read handbook"]) + 1.0;
        let show_help = area.width > side_w + 400.0 + help_w + 4.0 * GAP;
        let help_space = if show_help { help_w + GAP } else { 0.0 };
        let list_w = (area.width - side_w - GAP - help_space - 2.0 * GAP).clamp(240.0, 631.0);
        let here = move |msg: Message| Message::InView(vs_id, Box::new(msg));

        let side = |name: &'static str, msg: Message| {
            button(container(label(t(name), p.fg)).center(Length::Fill))
                .width(side_w)
                .height(31)
                .padding(0)
                .style(push_style(p))
                .on_press(here(msg))
        };
        let heading = |name: &'static str| text(t(name)).shaping(Shaping::Advanced).size(15).color(p.fg);
        let framed = move |content: Element<'static, Message>| {
            container(content).width(list_w).height(LIST_H).padding(1).style(move |_| container::Style {
                background: Some(p.view_bg.into()),
                border: border(p.border, 4.0),
                ..Default::default()
            })
        };
        let placeholder = |name: &'static str| -> Element<'static, Message> {
            container(text(t(name)).shaping(Shaping::Advanced).size(UI_SIZE * 1.3).color(Color { a: 0.5, ..p.fg })).center(Length::Fill).into()
        };
        let rows = |items: Vec<(Icon, String, Message)>| -> Element<'static, Message> {
            let rows = items.into_iter().enumerate().map(|(i, (which, name, msg))| {
                let base = if i % 2 == 0 { p.view_bg } else { p.view_alt_bg };
                list_row(p, Some(which), name, 0.0, false, base, here(msg))
            });
            vscroll(p, column(rows).width(Length::Fill)).height(Length::Fill).into()
        };

        let recent = if self.prefs.recent.is_empty() {
            placeholder("No recent documents or projects")
        } else {
            rows(
                self.prefs
                    .recent
                    .iter()
                    .map(|path| {
                        // A path without an extension may be a folder; the icon is only a hint.
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let which = if path.extension().is_none() { Icon::Folder } else { Icon::for_file(&name) };
                        (which, recent_label(path), Message::OpenRecent(path.clone()))
                    })
                    .collect(),
            )
        };
        let sessions = if self.sessions.is_empty() {
            placeholder("No saved sessions")
        } else {
            rows(self.sessions.iter().map(|(n, path)| (Icon::Documents, n.clone(), Message::OpenSession(path.clone()))).collect())
        };

        let clear = button(container(icon(Icon::ClearHistory, 16.0, p.fg)).center(Length::Fill))
            .width(29)
            .height(29)
            .padding(0)
            .style(push_style(p))
            .on_press_maybe((!self.prefs.recent.is_empty()).then_some(Message::ClearRecent));
        let mut top = row![
            Space::with_width(side_w),
            row![heading("Recent Documents and Projects"), horizontal_space(), clear].width(list_w).align_y(Alignment::End),
        ]
        .spacing(GAP)
        .align_y(Alignment::End);
        let mut middle = row![
            column![
                side("New File", Message::NewDoc),
                side("Open File...", Message::OpenFileDialog),
                side("Open Folder...", Message::OpenFolder),
            ]
            .spacing(7),
            framed(recent),
        ]
        .spacing(GAP);
        if show_help {
            let link = |name: &'static str, url: &'static str| {
                button(Rich::with_spans([Span::<Message, Font>::new(t(name)).underline(true)]).size(UI_SIZE).color(p.link))
                    .padding(0)
                    .style(|_, _| button::Style::default())
                    .on_press(Message::OpenUrl(url))
            };
            top = top.push(container(heading("Help")).width(help_w));
            middle = middle.push(
                column![
                    link("Visit homepage", crate::URL_HOMEPAGE),
                    link("Get involved", crate::URL_CONTRIBUTE),
                    link("Read handbook", crate::URL_HANDBOOK),
                ]
                .spacing(6)
                .width(help_w),
            );
        }
        let bottom = row![
            column![side("New Session", Message::CloseAll), side("Manage Sessions...", Message::ManageSessions)].spacing(7),
            framed(sessions),
        ]
        .spacing(GAP);
        let sessions_heading = row![Space::with_width(side_w), heading("Saved Sessions")].spacing(GAP);
        let body = column![
            top,
            Space::with_height(7),
            middle,
            Space::with_height(20),
            sessions_heading,
            Space::with_height(6),
            bottom,
        ];

        let mut page = column![].align_x(Alignment::Center);
        if area.height > HEADER_H + BODY_H {
            let bold = Font { weight: font::Weight::Bold, ..UI_FONT };
            page = page
                .push(
                    row![
                        icon(Icon::AppLogo, 106.0, p.fg),
                        column![
                            text(t("Welcome to Crate")).shaping(Shaping::Advanced).size(21).font(bold).color(p.fg),
                            text(t("Crate - Advanced Text Editor")).shaping(Shaping::Advanced).size(UI_SIZE).color(p.fg),
                        ]
                        .spacing(6),
                    ]
                    .spacing(16)
                    .align_y(Alignment::Center),
                )
                .push(Space::with_height(32));
        }
        page = page.push(body).push(Space::with_height(22)).push(check(
            p,
            "Show the welcome page for new windows",
            self.prefs.show_welcome,
            Message::ToggleShowWelcome,
        ));
        if area.height < BODY_H {
            let page = container(page).center_x(Length::Fill).padding(10);
            return vscroll(p, page).width(Length::Fill).height(Length::Fill).into();
        }
        container(page).center(Length::Fill).padding(Padding { top: 8.0, ..Padding::ZERO }).into()
    }
}

/// Invisible layer that closes the open popup when anything behind it is clicked.
fn dismiss_layer<'a>(top: f32) -> Element<'a, Message> {
    column![
        Space::with_height(top),
        mouse_area(Space::new(Length::Fill, Length::Fill))
            .on_press(Message::Escape)
            .on_right_press(Message::Escape)
            .interaction(mouse::Interaction::Idle),
    ]
    .into()
}

// ---------------------------------------------------------------- editor text

/// Bracket nesting depth after a line, counted as `rainbow_brackets_for_line` counts it.
pub fn depth_after(line: crate_core::buffer::RopeSlice<'_>, depth: usize) -> usize {
    // A block at a time: one byte at a time through the rope is too slow on a huge line.
    line.chunks().fold(depth, |depth, chunk| {
        chunk.bytes().fold(depth, |d, b| match b {
            b'(' | b'[' | b'{' => d + 1,
            b')' | b']' | b'}' => d.saturating_sub(1),
            _ => d,
        })
    })
}

/// The spans, sorted by start, that overlap the bytes `from..to`.
fn spans_between(spans: &[HighlightSpan], from: usize, to: usize) -> Vec<HighlightSpan> {
    let end = spans.partition_point(|s| s.start_byte < to);
    spans[..end].iter().copied().filter(|s| s.end_byte > from).collect()
}

/// How a document fits a pane's mini-map, and the map's left edge.
fn map_place(pane: Rectangle, lines: usize) -> (Fit, f32) {
    (Fit::new(pane.height, lines), pane.x + pane.width - MINIMAP_W)
}

fn rgb8(color: Color) -> [u8; 3] {
    let [r, g, b, _] = color.into_rgba8();
    [r, g, b]
}

/// The colours of a line in the mini-map, as `(end, color)` in characters.
fn colour_runs(text: &[char], start: usize, spans: &[HighlightSpan], p: &BreezePalette) -> Vec<(usize, [u8; 3])> {
    let mut runs: Vec<(usize, [u8; 3])> = Vec::new();
    let mut spans = spans[spans.partition_point(|s| s.end_byte <= start)..].iter().peekable();
    let mut byte = start;
    let mut inside = None;
    for (i, c) in text.iter().enumerate() {
        while spans.next_if(|s| s.end_byte <= byte).is_some() {}
        let here = spans.peek().filter(|s| s.start_byte <= byte).map(|s| s.start_byte);
        if i == 0 || here != inside {
            runs.push((i, here.map_or(rgb8(p.editor_fg), |_| rgb8(p.code_style(spans.peek().unwrap().kind).0))));
            inside = here;
        }
        if let Some(run) = runs.last_mut() {
            run.0 = i + 1;
        }
        byte += c.len_utf8();
    }
    runs
}

/// The colours of changed and of saved lines in the mini-map: those beside the text, made to stand
/// out from the background.
fn map_marks(p: &BreezePalette) -> [[u8; 3]; 2] {
    let background = rgb8(p.editor_bg).into_iter().max().unwrap_or(0);
    let value = f32::from(255 - background / 3);
    [(p.line_changed, 1.0), (p.line_saved, 100.0 / 255.0)].map(|(color, saturation)| {
        let parts = [color.r, color.g, color.b];
        let (most, least) = (parts.iter().copied().fold(0.0, f32::max), parts.iter().copied().fold(1.0, f32::min));
        parts.map(|c| (value * (1.0 - saturation * (most - c) / (most - least).max(0.001))).round() as u8)
    })
}

/// How a character is drawn: its color, its `BOLD`, `ITALIC` and `UNDERLINE`, and the color behind it.
type Look = (Color, u8, Option<Color>);

fn code_look(span: &HighlightSpan, p: &BreezePalette) -> Look {
    let (color, bold, behind) = p.code_style(span.kind);
    let bold = (bold && span.font & LIGHT == 0) || span.font & BOLD != 0;
    let line = if span.kind == Style::Error { UNDERLINE } else { 0 };
    let font = (span.font & (ITALIC | UNDERLINE)) | line | if bold { BOLD } else { 0 };
    (color, font, behind)
}

#[allow(clippy::too_many_arguments)]
fn highlighted_line(
    line: &str,
    line_start: usize,
    spans: &[HighlightSpan],
    rainbow: &[RainbowBracket],
    selections: &[(usize, usize)],
    matches: &[(usize, usize)],
    brackets: &[usize],
    p: &BreezePalette,
) -> Vec<Span<'static, Message, Font>> {
    let line_end = line_start + line.len();
    let touches = |s: usize, e: usize| s < line_end && e > line_start;
    let spans: Vec<&HighlightSpan> = if line.len() > MAX_STYLED_LINE {
        Vec::new()
    } else {
        spans.iter().filter(|s| touches(s.start_byte, s.end_byte)).collect()
    };
    let matches: Vec<(usize, usize)> = matches.iter().copied().filter(|&(s, e)| touches(s, e)).collect();

    // Spans are in order and do not overlap, so one pass along the line meets them all.
    let mut spans = spans.into_iter().peekable();
    let mut look_at = |rel: usize| -> Look {
        let abs = line_start + rel;
        let inside = |&(s, e): &(usize, usize)| abs >= s && abs < e;
        while spans.next_if(|s| s.end_byte <= abs).is_some() {}
        let (color, font, behind) = match rainbow.iter().find(|r| r.byte_pos == rel) {
            Some(r) => (p.rainbow[r.depth % p.rainbow.len()], 0, None),
            None => spans.peek().filter(|s| s.start_byte <= abs).map_or((p.editor_fg, 0, None), |s| code_look(s, p)),
        };
        let behind = if selections.iter().any(inside) {
            Some(p.selection_bg)
        } else if matches.iter().any(inside) {
            Some(p.match_bg)
        } else if brackets.contains(&abs) {
            Some(p.bracket_bg)
        } else {
            behind
        };
        (color, font, behind)
    };

    let mut out: Vec<Span<'static, Message, Font>> = Vec::new();
    let mut push = |from: usize, to: usize, (color, look, behind): Look| {
        let weight = if look & BOLD != 0 { font::Weight::Bold } else { font::Weight::Normal };
        let style = if look & ITALIC != 0 { font::Style::Italic } else { font::Style::Normal };
        let font = (look & (BOLD | ITALIC) != 0).then_some(Font { weight, style, ..EDITOR_FONT });
        let span = Span::new(line[from..to].to_owned()).color(color).font_maybe(font).underline(look & UNDERLINE != 0);
        out.push(match behind {
            Some(behind) => span.background(behind),
            None => span,
        });
    };
    let mut run: Option<(usize, Look)> = None;
    for (byte, _) in line.char_indices() {
        let style = look_at(byte);
        match run {
            Some((_, prev)) if prev == style => {}
            Some((from, prev)) => {
                push(from, byte, prev);
                run = Some((byte, style));
            }
            None => run = Some((byte, style)),
        }
    }
    if let Some((from, style)) = run {
        push(from, line.len(), style);
    }
    // Show that a selection continues past the end of the line.
    if selections.iter().any(|&(s, e)| s <= line_end && e > line_end) {
        out.push(Span::new(" ").background(p.selection_bg));
    } else if out.is_empty() {
        out.push(Span::new(" "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_and_positions_agree() {
        let line = "let año = \"  x\";";
        for col in 0..=line.chars().count() {
            let x = column_x(line, col, 12.0);
            assert_eq!(column_at(line, 12.0, x + 0.5), col, "column {col} at {x}");
        }
    }

    #[test]
    fn matching_brackets_are_lit() {
        let p = BreezePalette::DARK;
        let lit: Vec<String> = highlighted_line("(ab)", 10, &[], &[], &[], &[], &[10, 13], &p)
            .iter()
            .filter(|s| s.highlight.is_some_and(|h| h.background == p.bracket_bg.into()))
            .map(|s| s.text.to_string())
            .collect();
        assert_eq!(lit, ["(", ")"]);
    }

    #[test]
    fn untitled_documents_are_numbered_from_the_second() {
        let title = |n| doc_title(&Document::untitled(1, n));
        assert_eq!(title(1), t("Untitled"));
        assert_eq!(title(2), format!("{} (2)", t("Untitled")));
    }
}
