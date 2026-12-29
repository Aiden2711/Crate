//! Colours for code. Each language has a small highlighter that reads a line at a time and gives every
//! word the style that Kate gives it, so that Kate's colour themes apply unchanged.

mod code;
mod lex;
mod markdown;
mod script;
mod text;

use crop::{Rope, RopeSlice};
use std::collections::HashMap;
use std::path::Path;
use text::Cursor;

/// The styles of Kate's colour themes. `Internal` is the one grey its C++ rules set themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Normal,
    Keyword,
    ControlFlow,
    Function,
    Variable,
    Operator,
    BuiltIn,
    Extension,
    Preprocessor,
    Attribute,
    Char,
    SpecialChar,
    String,
    VerbatimString,
    SpecialString,
    Import,
    DataType,
    Number,
    Constant,
    Comment,
    CommentVar,
    Annotation,
    RegionMarker,
    Information,
    Warning,
    Alert,
    AlertHigh,
    AlertMiddle,
    AlertLow,
    Error,
    Others,
    Internal,
}

/// Changes a language makes to how a style is drawn, for `HighlightSpan::font`.
pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
pub const UNDERLINE: u8 = 4;
/// Not bold, even if the style is.
pub const LIGHT: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HighlightSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub kind: Style,
    pub font: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RainbowBracket {
    pub byte_pos: usize,
    pub depth: usize,
    pub ch: char,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LangId {
    PlainText,
    Rust,
    Toml,
    Json,
    C,
    Cpp,
    Python,
    JavaScript,
    TypeScript,
    Markdown,
}

impl LangId {
    pub fn from_path(path: Option<&Path>) -> Self {
        let Some(p) = path else {
            return LangId::PlainText;
        };
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.eq_ignore_ascii_case(".kateproject")
                || name.eq_ignore_ascii_case(".kateproject.local")
            {
                return LangId::Json;
            }
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "rs" => LangId::Rust,
            "toml" => LangId::Toml,
            "json" | "kateproject" | "local" => LangId::Json,
            "c" | "h" => LangId::C,
            "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => LangId::Cpp,
            "py" | "pyi" => LangId::Python,
            "js" | "mjs" | "cjs" | "jsx" => LangId::JavaScript,
            "ts" | "mts" | "cts" | "tsx" => LangId::TypeScript,
            "md" | "markdown" => LangId::Markdown,
            _ => LangId::PlainText,
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            LangId::PlainText => "Plain Text",
            LangId::Rust => "Rust",
            LangId::Toml => "TOML",
            LangId::Json => "JSON",
            LangId::C => "C",
            LangId::Cpp => "C++",
            LangId::Python => "Python",
            LangId::JavaScript => "JavaScript",
            LangId::TypeScript => "TypeScript",
            LangId::Markdown => "Markdown",
        }
    }
}

/// The one replaced region between two versions of a text.
#[derive(Debug, Clone, Copy)]
struct TextEdit {
    start_byte: usize,
    old_end_byte: usize,
    new_end_byte: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Code(Vec<code::Open>),
    Script(script::State),
    Markdown(markdown::State),
}

/// Highlights a document line by line.
#[derive(Clone, Debug, PartialEq)]
pub struct Lexer {
    lang: LangId,
    state: State,
}

impl Lexer {
    pub fn new(lang: LangId) -> Self {
        let state = match lang {
            LangId::JavaScript | LangId::TypeScript => State::Script(script::State::default()),
            LangId::Markdown => State::Markdown(markdown::State::default()),
            _ => State::Code(Vec::new()),
        };
        Self { lang, state }
    }

    /// Adds the spans of the next line, which starts at `base` in the document.
    pub fn line(&mut self, line: &[u8], base: usize, out: &mut Vec<HighlightSpan>) {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let c = &mut Cursor { s: line, i: 0, base, out };
        match &mut self.state {
            State::Code(open) => code::line(self.lang, open, c),
            State::Script(state) => script::line(self.lang == LangId::TypeScript, state, c),
            State::Markdown(state) => markdown::line(state, c),
        }
    }

    /// Whether nothing is open, so that the next line can be read without this one.
    #[cfg(test)]
    fn at_rest(&self) -> bool {
        match &self.state {
            State::Code(open) => open.is_empty(),
            State::Script(state) => state.open.is_empty(),
            State::Markdown(state) => state.at_rest(),
        }
    }
}

/// Longer lines are left plain: colouring them would cost time on every key, for text nobody reads.
const MAX_LINE: usize = 16 * 1024;
/// How far above the view reading starts at least, in a file where that is not the top.
const LEAD: usize = 4 * 1024;
/// Up to here a file is read from its top.
const NEAR_TOP: usize = 32 * 1024;
/// A view this large holds giant lines.
const MAX_VIEW: usize = 256 * 1024;

#[derive(Default)]
struct DocState {
    lang: Option<LangId>,
    /// The text the points belong to.
    read: Rope,
    /// Lines found so far that can be read without the ones above them.
    points: Vec<usize>,
}

impl DocState {
    fn update(&mut self, lang: LangId, text: &Rope, range: std::ops::Range<usize>) -> Vec<HighlightSpan> {
        let end = range.end.min(text.byte_len());
        let start = range.start.min(end);
        if self.lang != Some(lang) {
            *self = Self { lang: Some(lang), ..Self::default() };
        }
        if lang == LangId::PlainText || start == end || end - start > MAX_VIEW {
            return Vec::new();
        }
        let base = self.base(text, start);
        self.read = text.clone();
        let mut lexer = Lexer::new(lang);
        let (mut out, mut at) = (Vec::new(), base);
        let mut joined = Vec::new();
        for line in text.byte_slice(base..).raw_lines() {
            if at >= end {
                break;
            }
            let len = line.byte_len();
            if len <= MAX_LINE {
                let mut chunks = line.chunks();
                // Nearly every line is in one piece already.
                let first = chunks.next().unwrap_or_default().as_bytes();
                if first.len() == len {
                    lexer.line(first, at, &mut out);
                } else {
                    joined.clear();
                    line.chunks().for_each(|chunk| joined.extend_from_slice(chunk.as_bytes()));
                    lexer.line(&joined, at, &mut out);
                }
                // What is above the view is only read for what it leaves open.
                if at + len <= start {
                    out.clear();
                }
            }
            at += len;
        }
        out.retain(|span| span.end_byte > start && span.start_byte < end);
        out
    }

    /// Where reading starts for a view beginning at `view`.
    fn base(&mut self, text: &Rope, view: usize) -> usize {
        // Points before the first change still hold.
        if !self.points.is_empty() {
            let same = common_prefix(&self.read, text);
            if same < self.read.byte_len() || same < text.byte_len() {
                let keep = self.points.partition_point(|&p| p + 2 < same);
                self.points.truncate(keep);
            }
        }
        if view < NEAR_TOP {
            return 0;
        }
        let Some(lang) = self.lang else { return 0 };
        lex::extend(&mut self.points, lang, text, view - LEAD);
        let before = self.points.partition_point(|&p| p <= view - LEAD);
        before.checked_sub(1).map_or(0, |i| self.points[i])
    }
}

fn common_prefix(a: &Rope, b: &Rope) -> usize {
    let max = a.byte_len().min(b.byte_len());
    common(a.chunks().map(str::as_bytes), b.chunks().map(str::as_bytes), max, false)
}

#[cfg(test)]
fn floor_boundary(rope: &Rope, mut byte: usize) -> usize {
    while !rope.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

/// Length of the common run of bytes of two chunk streams, at most `max`.
fn common<'a>(
    mut a: impl Iterator<Item = &'a [u8]>,
    mut b: impl Iterator<Item = &'a [u8]>,
    max: usize,
    backwards: bool,
) -> usize {
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut same = 0;
    while same < max {
        if x.is_empty() {
            let Some(next) = a.next() else { break };
            x = next;
        }
        if y.is_empty() {
            let Some(next) = b.next() else { break };
            y = next;
        }
        let n = x.len().min(y.len()).min(max - same);
        let (i, j) = if backwards { (x.len() - n, y.len() - n) } else { (0, 0) };
        let (p, q) = (&x[i..i + n], &y[j..j + n]);
        if !std::ptr::eq(p, q) && p != q {
            return same
                + if backwards {
                    p.iter().rev().zip(q.iter().rev()).take_while(|(a, b)| a == b).count()
                } else {
                    p.iter().zip(q).take_while(|(a, b)| a == b).count()
                };
        }
        same += n;
        if backwards {
            (x, y) = (&x[..i], &y[..j]);
        } else {
            (x, y) = (&x[n..], &y[n..]);
        }
    }
    same
}

/// The one replaced region that turns `a` into `b`.
fn diff<'a>(a: RopeSlice<'a>, b: RopeSlice<'a>) -> Option<TextEdit> {
    let (old_len, new_len) = (a.byte_len(), b.byte_len());
    let max = old_len.min(new_len);
    let head = common(a.chunks().map(str::as_bytes), b.chunks().map(str::as_bytes), max, false);
    if head == old_len && head == new_len {
        return None;
    }
    let tail = common(a.chunks().rev().map(str::as_bytes), b.chunks().rev().map(str::as_bytes), max - head, true);
    // The ends of the region may fall inside a character; widen to whole characters.
    let mut start = head;
    while !b.is_char_boundary(start) {
        start -= 1;
    }
    let mut old_end = old_len - tail;
    let mut new_end = new_len - tail;
    while !a.is_char_boundary(old_end) || !b.is_char_boundary(new_end) {
        old_end += 1;
        new_end += 1;
    }
    Some(TextEdit { start_byte: start, old_end_byte: old_end, new_end_byte: new_end })
}

/// Move highlight spans along with an edit, so unchanged text keeps its colours until the reparse.
pub fn shift_spans(spans: &mut Vec<HighlightSpan>, old: &Rope, new: &Rope) {
    let Some(e) = diff(old.byte_slice(..), new.byte_slice(..)) else { return };
    let moved = |x: usize| x - e.old_end_byte + e.new_end_byte;
    spans.retain_mut(|s| {
        if s.start_byte >= e.old_end_byte {
            s.start_byte = moved(s.start_byte);
        } else if s.start_byte > e.start_byte {
            s.start_byte = e.start_byte;
        }
        if s.end_byte > e.start_byte {
            s.end_byte = if s.end_byte >= e.old_end_byte { moved(s.end_byte) } else { e.new_end_byte };
        }
        s.start_byte < s.end_byte
    });
}

/// What is known about the open documents.
#[derive(Default)]
pub struct SyntaxCache {
    docs: HashMap<u64, DocState>,
}

impl SyntaxCache {
    /// Colour spans for `range` of a document's current text.
    pub fn highlight(&mut self, doc_id: u64, lang: LangId, text: &Rope, range: std::ops::Range<usize>) -> Vec<HighlightSpan> {
        self.docs.entry(doc_id).or_default().update(lang, text, range)
    }

    /// Forget a closed document.
    pub fn forget(&mut self, doc_id: u64) {
        self.docs.remove(&doc_id);
    }
}

/// Compute rainbow-parenthesis depths over a line slice (`rainbow-parens` addon).
pub fn rainbow_brackets_for_line(line: &str, start_depth: usize) -> (Vec<RainbowBracket>, usize) {
    let mut out = Vec::new();
    let mut depth = start_depth;
    for (idx, ch) in line.char_indices() {
        match ch {
            '(' | '[' | '{' => {
                out.push(RainbowBracket {
                    byte_pos: idx,
                    depth,
                    ch,
                });
                depth += 1;
            }
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                out.push(RainbowBracket {
                    byte_pos: idx,
                    depth,
                    ch,
                });
            }
            _ => {}
        }
    }
    (out, depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(lang: LangId, text: &str) -> Vec<HighlightSpan> {
        let (mut lexer, mut out, mut at) = (Lexer::new(lang), Vec::new(), 0);
        for line in text.split_inclusive('\n') {
            lexer.line(line.as_bytes(), at, &mut out);
            at += line.len();
        }
        out
    }

    fn clip(spans: &[HighlightSpan], view: &std::ops::Range<usize>) -> Vec<(usize, usize, Style, u8)> {
        spans
            .iter()
            .map(|h| (h.start_byte.max(view.start), h.end_byte.min(view.end), h.kind, h.font))
            .filter(|h| h.0 < h.1)
            .collect()
    }

    /// One letter per character, as `tests/kate/*.style` files hold them.
    fn letters(lang: LangId, text: &str) -> String {
        let mut out: Vec<u8> = text.bytes().map(|b| if b.is_ascii_whitespace() { b } else { b'.' }).collect();
        for span in whole(lang, text) {
            let letter = match span.kind {
                Style::ControlFlow => b'G',
                Style::DataType | Style::Attribute => b't',
                Style::Function => b'f',
                Style::BuiltIn => b'b',
                Style::Preprocessor | Style::Import | Style::Others => b'i',
                Style::Char | Style::SpecialChar => b'e',
                Style::String => b's',
                Style::VerbatimString | Style::SpecialString => b'q',
                Style::Variable | Style::Constant => b'k',
                Style::Number | Style::AlertMiddle => b'n',
                Style::Operator | Style::Annotation => b'o',
                Style::Comment => b'c',
                Style::Alert => b'!',
                _ => b'.',
            };
            for at in span.start_byte..span.end_byte {
                if !out[at].is_ascii_whitespace() {
                    out[at] = letter;
                }
            }
        }
        String::from_utf8(out).unwrap()
    }

    /// The samples as Kate 25.12 colours them, read off its window letter by letter.
    #[test]
    fn samples_are_coloured_like_kate() {
        macro_rules! sample {
            ($lang:ident, $file:literal) => {
                (LangId::$lang, include_str!(concat!("../tests/kate/", $file)), include_str!(concat!("../tests/kate/", $file, ".style")))
            };
        }
        let samples = [
            sample!(Rust, "sample.rs"),
            sample!(Cpp, "sample.cpp"),
            sample!(C, "sample.c"),
            sample!(Python, "sample.py"),
            sample!(JavaScript, "sample.js"),
            sample!(Toml, "sample.toml"),
            sample!(Json, "sample.json"),
        ];
        let mut wrong = String::new();
        for (lang, text, want) in samples {
            for ((source, got), want) in text.lines().zip(letters(lang, text).lines()).zip(want.lines()) {
                if got.trim_end() != want.trim_end() {
                    wrong.push_str(&format!("{lang:?}\n  {source}\n  {got}\n  {want}\n"));
                }
            }
        }
        assert!(wrong.is_empty(), "the text, its colours in Crate, and in Kate:\n{wrong}");
    }

    #[test]
    fn markdown_marks_have_their_styles() {
        let text = "# Title\n\nSome *slanted* and **bold** `code`.\n\n> quoted\n\n- one\n\n```rust\nfn a() {}\n```\n| a | b |\n";
        let spans = whole(LangId::Markdown, text);
        let of = |word: &str| {
            let at = text.find(word).unwrap();
            spans.iter().find(|s| s.start_byte <= at && at < s.end_byte).map(|s| (s.kind, s.font))
        };
        assert_eq!(of("Title"), Some((Style::Function, BOLD)));
        assert_eq!(of("slanted"), Some((Style::Normal, ITALIC)));
        assert_eq!(of("bold"), Some((Style::Normal, BOLD)));
        assert_eq!(of("code"), Some((Style::Information, 0)));
        assert_eq!(of("quoted"), Some((Style::Attribute, 0)));
        assert_eq!(of("- one"), Some((Style::SpecialString, BOLD)));
        assert_eq!(of("fn a"), Some((Style::Keyword, 0)));
        assert_eq!(of("| a"), Some((Style::Preprocessor, 0)));
        assert_eq!(of("Some"), None);
    }

    /// Whatever the text, spans stay in order, inside it, and on whole characters.
    #[test]
    fn any_text_gives_sound_spans() {
        let bits = ["\"", "'", "`", "\\", "/*", "*/", "//", "#", "[[", "]", "{", "}", "(", ")", "${", "r#\"", "\"#", "fn", "é", "0x", "1.", "e", "%", "{:", "\n", " ", "<", "!", "@", "\"\"\"", "\'\'\'", "R\"(", "-", "*", "_", ":", "|", "```", "if", "=", ".", "0b", "\t", "std::", "f'"];
        let langs = [LangId::Rust, LangId::Toml, LangId::Json, LangId::C, LangId::Cpp, LangId::Python, LangId::JavaScript, LangId::TypeScript, LangId::Markdown];
        let mut seed = 7u64;
        for round in 0..4000 {
            let mut text = String::new();
            for _ in 0..24 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                text.push_str(bits[(seed >> 33) as usize % bits.len()]);
            }
            let lang = langs[round % langs.len()];
            let mut last = 0;
            for span in whole(lang, &text) {
                assert!(last <= span.start_byte && span.start_byte < span.end_byte, "{lang:?} {text:?}");
                assert!(text.get(span.start_byte..span.end_byte).is_some(), "{lang:?} {text:?} {span:?}");
                last = span.end_byte;
            }
        }
    }

    /// Editing must colour exactly as reading the whole text again does.
    #[test]
    fn edits_match_a_fresh_reading() {
        let mut text = Rope::from("fn a() { let s = \"é\"; }\n".repeat(12_000).as_str());
        let mut state = DocState::default();
        let edits: [(usize, usize, &str); 6] = [(0, 0, "// x\n"), (5, 0, "/*"), (5, 2, ""), (18, 3, "pub "), (200_000, 0, "\"ñ"), (40, 0, "é")];
        for (at, remove, insert) in edits {
            let at = floor_boundary(&text, at);
            let end = floor_boundary(&text, at + remove);
            text.delete(at..end);
            text.insert(at, insert);
            let view = at.saturating_sub(500)..(at + 2_000).min(text.byte_len());
            let got = state.update(LangId::Rust, &text, view.clone());
            assert_eq!(clip(&got, &view), clip(&whole(LangId::Rust, &text.to_string()), &view), "after editing at {at}");
        }
    }

    #[test]
    fn languages_are_known_by_file_name() {
        assert_eq!(LangId::from_path(Some(Path::new(".kateproject"))), LangId::Json);
        assert_eq!(LangId::from_path(Some(Path::new("a/b.PY"))), LangId::Python);
        assert_eq!(LangId::from_path(None), LangId::PlainText);
    }

    /// Deep in a large file, comments and strings far longer than the window must not be read as code.
    #[test]
    fn long_comments_and_strings_stay_exact_deep_in_a_file() {
        let filler = |line: &str, bytes: usize| line.repeat(bytes / line.len() + 1);
        // (language, plain code, opening and closing of a long comment or string, a line inside it)
        let cases = [
            (LangId::Rust, "fn a() { let s = \"é /* \\\" \"; let c = '\"'; let l: &'static str = r#\"//\"#; }\n\n", "/* /* n */\n", "*/\n", "fn not_code() { \"x\n\n"),
            (LangId::Rust, "fn a() { 1 }\n\n", "const S: &str = r#\"\n", "\"#;\n", "fn not_code() {} // \"\n\n"),
            (LangId::Python, "def a():\n    return '#\"\"\"'  # it's\n\n", "S = \"\"\"\n", "\"\"\"\n", "def not_code():\n\n"),
            (LangId::C, "int a(void) { return '\"'; } // /*\n\n", "/*\n", "*/\n", "int not_code;\n\n"),
            (LangId::Cpp, "int a = 1'000; // it's\n\n", "auto s = R\"x(\n", ")x\";\n", "int not_code; )\"\n\n"),
            (LangId::JavaScript, "const re = /[\"'`]+/; const t = `a ${ {b:1}.b } c`;\n\n", "const s = `\n", "`;\n", "function notCode() { ${1} }\n\n"),
            (LangId::TypeScript, "const n: number = 4 / 2; // `\n\n", "/*\n", "*/\n", "const notCode = 1;\n\n"),
            (LangId::Toml, "a = \"#\\\"\" # \"\"\"\n\n", "s = \"\"\"\n", "\"\"\"\n", "not = 1\n\n"),
        ];
        for (lang, code, open, close, inside) in cases {
            let text = [filler(code, 600_000), open.to_owned(), filler(inside, 200_000), close.to_owned(), filler(code, 200_000)].concat();
            let rope = Rope::from(text.as_str());
            let fresh = whole(lang, &text);
            let mut state = DocState::default();
            // Inside the long comment or string, past it, and at the end of the file.
            for at in [700_000, 850_000, text.len() - 3_000] {
                let start = rope.byte_of_line(rope.line_of_byte(floor_boundary(&rope, at)));
                let view = start..floor_boundary(&rope, start + 2_000);
                let got = state.update(lang, &rope, view.clone());
                assert_eq!(clip(&got, &view), clip(&fresh, &view), "{lang:?} at {at}");
                assert!(!state.points.is_empty(), "{lang:?} at {at} read the whole file");
            }
        }
        assert!(Lexer::new(LangId::Rust).at_rest());
    }
}
