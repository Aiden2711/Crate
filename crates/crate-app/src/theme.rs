use crate_syntax::Style;
use iced::Color;

const fn rgb(hex: u32) -> Color {
    rgba(hex, 0xff)
}

const fn rgba(hex: u32, alpha: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: alpha as f32 / 255.0,
    }
}

/// Colors Kate shows with the Breeze Dark / Breeze Light schemes. Interface colors come from
/// `BreezeDark.colors` / `BreezeLight.colors`, editor and syntax colors from the
/// KSyntaxHighlighting themes of the same name.
#[derive(Debug, Clone, Copy)]
pub struct BreezePalette {
    pub is_dark: bool,
    pub window_bg: Color,
    pub header_bg: Color,
    pub view_bg: Color,
    pub view_alt_bg: Color,
    pub button_bg: Color,
    pub editor_bg: Color,
    pub gutter_bg: Color,
    pub gutter_line: Color,
    pub active_line_bg: Color,
    pub selection_bg: Color,
    /// Behind a bracket and its partner.
    pub bracket_bg: Color,
    pub match_bg: Color,
    pub border: Color,
    /// Lines on the menu and tool bar.
    pub header_line: Color,
    /// Line above the bottom bar.
    pub bottom_line: Color,
    /// The strips of the mini-map above and below the document.
    pub groove_bg: Color,
    pub groove_edge: Color,
    /// Below the end of the document in the mini-map.
    pub minimap_end: Color,
    /// Hatching before the rows of a wrapped line.
    pub wrap_indent: Color,
    pub tab_mark: Color,
    pub menu_bg: Color,
    /// The second line of a menu's frame.
    pub menu_shade: Color,
    pub menu_hover: Color,
    pub menu_hover_edge: Color,
    /// An unchecked box, and a checked one.
    pub box_bg: Color,
    pub box_on: Color,
    /// Behind the text of a search, with a match and without.
    pub found_bg: Color,
    pub not_found_bg: Color,
    /// A button that stays pressed.
    pub pressed_bg: Color,
    /// A button that cannot be used now.
    pub button_off: Color,
    pub button_off_edge: Color,
    /// The open document in the Documents list.
    pub current_document: Color,
    pub accent: Color,
    pub accent_soft: Color,
    /// Marks the current tab and the visible part of the mini-map; dimmer in an unfocused window.
    pub highlight: Color,
    /// Path above the text. Kate shows it brighter in an unfocused window.
    pub path_fg: Color,
    pub link: Color,
    pub fg: Color,
    pub fg_muted: Color,
    pub line_number: Color,
    pub line_number_active: Color,
    pub editor_fg: Color,
    pub bookmark: Color,
    pub modified: Color,
    /// Lines changed since the document was opened, and those saved since.
    pub line_changed: Color,
    pub line_saved: Color,
    pub diag_error: Color,
    pub diag_warn: Color,
    pub cursor_fg: Color,
    pub rainbow: [Color; 4],
}

impl BreezePalette {
    pub const DARK: Self = Self {
        is_dark: true,
        window_bg: rgb(0x202326),
        header_bg: rgb(0x292c30),
        view_bg: rgb(0x141618),
        view_alt_bg: rgb(0x1d1f22),
        button_bg: rgb(0x292c30),
        editor_bg: rgb(0x232629),
        gutter_bg: rgb(0x31363b),
        gutter_line: rgb(0x3f4347),
        active_line_bg: rgb(0x2a2e32),
        selection_bg: rgb(0x2d5c76),
        bracket_bg: rgb(0x000000),
        match_bg: rgb(0x414857),
        border: rgb(0x4c4e51),
        header_line: rgb(0x535659),
        bottom_line: rgb(0x2d3033),
        groove_bg: rgb(0x141618),
        groove_edge: rgb(0x424445),
        minimap_end: rgb(0x373a3b),
        wrap_indent: rgb(0x3a3f44),
        tab_mark: rgb(0x4d4d4d),
        menu_bg: rgb(0x1c1f22),
        menu_shade: rgb(0x282b2d),
        menu_hover: rgb(0x264a5e),
        menu_hover_edge: rgb(0x4a96bd),
        box_bg: rgb(0x292c30),
        box_on: rgb(0x284f65),
        found_bg: rgb(0x0d2c1b),
        not_found_bg: rgb(0x3c161a),
        pressed_bg: rgb(0x3c3f41),
        button_off: rgb(0x272a2e),
        button_off_edge: rgb(0x35383b),
        current_document: rgb(0x676ac6),
        accent: rgb(0x3daee9),
        accent_soft: rgba(0x3daee9, 0x38),
        highlight: rgb(0x3daee9),
        path_fg: rgb(0xa1a9b1),
        link: rgb(0x1d99f3),
        fg: rgb(0xfcfcfc),
        fg_muted: rgb(0xa1a9b1),
        line_number: rgb(0x7a7c7d),
        line_number_active: rgb(0xa5a6a8),
        editor_fg: rgb(0xcfcfc2),
        bookmark: rgb(0x3daee9),
        modified: rgb(0xf67400),
        line_changed: rgb(0xc04900),
        line_saved: rgb(0x1c8042),
        diag_error: rgb(0xda4453),
        diag_warn: rgb(0xf67400),
        cursor_fg: rgb(0xd5d1cd),
                                                rainbow: [rgb(0xfdbc4b), rgb(0x3daee9), rgb(0xb877eb), rgb(0x27ae60)],
    };

    /// The colors of a window without focus.
    pub fn unfocused(self) -> Self {
        Self {
            header_bg: self.window_bg,
            header_line: self.border,
            highlight: if self.is_dark { rgb(0x1b4155) } else { rgb(0xc2e0f5) },
            path_fg: self.fg,
            ..self
        }
    }

    pub const LIGHT: Self = Self {
        is_dark: false,
        window_bg: rgb(0xeff0f1),
        header_bg: rgb(0xdee0e2),
        view_bg: rgb(0xffffff),
        view_alt_bg: rgb(0xf7f7f7),
        button_bg: rgb(0xfcfcfc),
        editor_bg: rgb(0xffffff),
        gutter_bg: rgb(0xf0f0f0),
        gutter_line: rgb(0xd5d5d5),
        active_line_bg: rgb(0xf8f7f6),
        selection_bg: rgb(0x94caef),
        bracket_bg: rgb(0xffff00),
        match_bg: rgb(0xffff00),
        border: rgb(0xbcbec0),
        header_line: rgb(0xb2b4b6),
        bottom_line: rgb(0xdfe0e1),
        groove_bg: rgb(0xe0e0e0),
        groove_edge: rgb(0xc8c8c8),
        minimap_end: rgb(0xe4e4e4),
        wrap_indent: rgb(0xededed),
        tab_mark: rgb(0xd2d2d2),
        menu_bg: rgb(0xf7f7f7),
        menu_shade: rgb(0xeff0f1),
        menu_hover: rgb(0xd7eefb),
        menu_hover_edge: rgb(0x3daee9),
        box_bg: rgb(0xfcfcfc),
        box_on: rgb(0xcfeafa),
        found_bg: rgb(0xd9efe0),
        not_found_bg: rgb(0xf9dfe1),
        pressed_bg: rgb(0xd1d3d5),
        button_off: rgb(0xeff0f1),
        button_off_edge: rgb(0xd5d6d8),
        current_document: rgb(0x9b9ee0),
        accent: rgb(0x3daee9),
        accent_soft: rgba(0x3daee9, 0x2e),
        highlight: rgb(0x3daee9),
        path_fg: rgb(0x707d8a),
        link: rgb(0x2980b9),
        fg: rgb(0x232629),
        fg_muted: rgb(0x707d8a),
        line_number: rgb(0xa0a0a0),
        line_number_active: rgb(0x1e1e1e),
        editor_fg: rgb(0x1f1c1b),
        bookmark: rgb(0x2980b9),
        modified: rgb(0xb65619),
        line_changed: rgb(0xfdbc4b),
        line_saved: rgb(0x2ecc71),
        diag_error: rgb(0xda4453),
        diag_warn: rgb(0xb65619),
        cursor_fg: rgb(0x232629),
                                                rainbow: [rgb(0xb08000), rgb(0x0057ae), rgb(0x8e44ad), rgb(0x006e28)],
    };

    /// Color of a style of code, whether it is bold, and the color behind it.
    pub fn code_style(&self, style: Style) -> (Color, bool, Option<Color>) {
        let (dark, light) = match style {
            Style::Normal => (0xcfcfc2, 0x1f1c1b),
            Style::Keyword => (0xcfcfc2, 0x1f1c1b),
            Style::ControlFlow => (0xfdbc4b, 0x1f1c1b),
            Style::Function => (0x8e44ad, 0x644a9b),
            Style::Variable => (0x27aeae, 0x0057ae),
            Style::Operator => (0x3f8058, 0xca60ca),
            Style::BuiltIn => (0x609ca0, 0x644a9b),
            Style::Extension => (0x0099ff, 0x0095ff),
            Style::Preprocessor => (0x27ae60, 0x006e28),
            Style::Attribute => (0x2980b9, 0x0057ae),
            Style::Char => (0x3daee9, 0x924c9d),
            Style::SpecialChar => (0x3daee9, 0x3daee9),
            Style::String => (0xf44f4f, 0xbf0303),
            Style::VerbatimString => (0xda4453, 0xe31616),
            Style::SpecialString => (0xda4453, 0xff5500),
            Style::Import => (0x27ae60, 0xff5500),
            Style::DataType => (0x2980b9, 0x0057ae),
            Style::Number => (0xf67400, 0xb08000),
            Style::Constant => (0x27aeae, 0xaa5500),
            Style::Comment => (0x7a7c7d, 0x898887),
            Style::CommentVar => (0x7f8c8d, 0x0095ff),
            Style::Annotation => (0x3f8058, 0xca60ca),
            Style::RegionMarker => (0x2980b9, 0x0057ae),
            Style::Information => (0xc45b00, 0xb08000),
            Style::Warning => (0xda4453, 0xbf0303),
            Style::Alert => (0x95da4c, 0xbf0303),
            Style::Error => (0xda4453, 0xbf0303),
            Style::Others => (0x27ae60, 0x006e28),
            // Kate's rules set these themselves, the same for every theme.
            Style::AlertHigh => (0xe85848, 0xe85848),
            Style::AlertMiddle => (0xca9219, 0xca9219),
            Style::AlertLow => (0x81ca2d, 0x81ca2d),
            Style::Internal => (0x808080, 0x808080),
        };
        let bold = match style {
            Style::Keyword | Style::ControlFlow | Style::Extension => true,
            Style::Alert | Style::AlertHigh | Style::AlertMiddle | Style::AlertLow => true,
            Style::Constant => self.is_dark,
            Style::BuiltIn => !self.is_dark,
            _ => false,
        };
        let behind = match style {
            Style::Alert | Style::AlertLow => Some((0x4d1f24, 0xf7e6e6)),
            Style::AlertHigh | Style::AlertMiddle => Some((0x451e1a, 0x451e1a)),
            Style::RegionMarker => Some((0x153042, 0xe0e9f8)),
            _ => None,
        };
        let pick = |(dark, light)| rgb(if self.is_dark { dark } else { light });
        (pick((dark, light)), bold, behind.map(pick))
    }
}
