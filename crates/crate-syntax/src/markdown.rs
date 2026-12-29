//! Highlighter for Markdown, with the styles Kate gives its marks. Fenced code is coloured in its own
//! language when Crate knows it.

use crate::text::{is_word, Cursor, PLAIN, SLANTED};
use crate::{LangId, Lexer, Style, BOLD, UNDERLINE};
use Style::*;

#[derive(Clone, Debug, PartialEq)]
enum Mode {
    Text,
    /// Its mark, how many of them, and the highlighter for what is inside.
    Fence(u8, usize, Box<Lexer>),
    Comment,
    Quote,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    mode: Mode,
    /// The line before was empty, which an indented block of code needs.
    blank: bool,
    list: bool,
}

impl Default for State {
    fn default() -> Self {
        Self { mode: Mode::Text, blank: true, list: false }
    }
}

impl State {
    #[cfg(test)]
    pub fn at_rest(&self) -> bool {
        self.mode == Mode::Text
    }
}

fn language(name: &str) -> LangId {
    match name.trim().to_ascii_lowercase().as_str() {
        "rust" | "rs" => LangId::Rust,
        "toml" => LangId::Toml,
        "json" | "json5" => LangId::Json,
        "c" | "h" => LangId::C,
        "cpp" | "c++" | "cxx" | "cc" | "hpp" | "hh" => LangId::Cpp,
        "python" | "python3" | "py" => LangId::Python,
        "javascript" | "js" | "mjs" | "jsx" => LangId::JavaScript,
        "typescript" | "ts" | "tsx" => LangId::TypeScript,
        "markdown" | "md" => LangId::Markdown,
        _ => LangId::PlainText,
    }
}

pub fn line(state: &mut State, c: &mut Cursor<'_>) {
    let start = c.skip_spaces(0);
    let first = c.at(start);
    let run = |b: u8| c.s[start..].iter().take_while(|x| **x == b).count();
    if let Mode::Fence(mark, len, inner) = &mut state.mode {
        if first == *mark && run(*mark) >= *len && c.s[start..].iter().all(|b| b == mark || *b == b' ') {
            c.i = start;
            c.put(c.s.len(), Information, PLAIN);
            state.mode = Mode::Text;
            state.blank = false;
        } else if inner.lang == LangId::PlainText {
            c.put(c.s.len(), Information, PLAIN);
        } else {
            inner.line(c.s, c.base, c.out);
        }
        return;
    }
    if state.mode == Mode::Comment {
        return comment(state, c);
    }
    let empty = start == c.s.len();
    let was_blank = std::mem::replace(&mut state.blank, empty);
    if empty {
        state.mode = Mode::Text;
        return;
    }
    if was_blank && start < 4 {
        state.list &= matches!(first, b'*' | b'+' | b'-' | b'0'..=b'9') || start > 0;
    }
    if was_blank && !state.list && (start >= 4 || c.at(0) == b'\t') {
        return c.put(c.s.len(), Information, PLAIN);
    }
    if matches!(first, b'`' | b'~') && run(first) >= 3 && !c.s[start + run(first)..].contains(&first) {
        let len = run(first);
        let name = std::string::String::from_utf8_lossy(&c.s[start + len..]).into_owned();
        c.i = start;
        c.put(c.s.len(), Information, PLAIN);
        state.mode = Mode::Fence(first, len, Box::new(Lexer::new(language(&name))));
        return;
    }
    if c.at(0) == b'#' && (1..=6).contains(&run(b'#')) && matches!(c.at(run(b'#')), b' ' | b'\t') {
        state.mode = Mode::Text;
        return c.put(c.s.len(), Function, BOLD);
    }
    // `***`, `___` and `- - -`; `===` marks the line above as a title.
    let marks = c.s[start..].iter().filter(|b| !b.is_ascii_whitespace()).collect::<Vec<_>>();
    let same = marks.iter().all(|b| **b == first);
    if same && (matches!(first, b'*' | b'_' | b'-') && marks.len() >= 3 || first == b'=' && marks.len() >= 2) {
        c.i = start;
        return c.put(c.s.len(), if first == b'=' { Function } else { Normal }, BOLD);
    }
    if first == b'>' {
        state.mode = Mode::Quote;
        while matches!(c.peek(0), b'>' | b' ') && !c.done() {
            c.put_len(1, Attribute);
        }
    }
    let numbered = c.s[start..].iter().take_while(|b| b.is_ascii_digit()).count();
    if matches!(first, b'*' | b'+' | b'-') && matches!(c.at(start + 1), b' ' | b'\t') {
        state.list = true;
        c.i = start;
        c.put(c.skip_spaces(start + 1), SpecialString, BOLD);
        // `[ ]` and `[x]`
        if c.peek(0) == b'[' && matches!(c.peek(1), b' ' | b'x' | b'X') && c.peek(2) == b']' {
            c.put_len(3, Variable);
        }
    } else if numbered > 0 && c.at(start + numbered) == b'.' && c.at(start + numbered + 1) == b' ' {
        state.list = true;
        c.i = start;
        c.put(c.skip_spaces(start + numbered + 1), SpecialString, PLAIN);
    }
    let base = if state.mode == Mode::Quote { Attribute } else { Normal };
    // Only a line that starts with a bar is a table; a quote may hold one anywhere.
    let table = first == b'|' || state.mode == Mode::Quote;
    inline(state, c, base, table);
}

fn comment(state: &mut State, c: &mut Cursor<'_>) {
    match c.s[c.i..].windows(3).position(|w| w == b"-->") {
        Some(n) => {
            c.comment(c.i + n + 3, Style::Comment);
            state.mode = Mode::Text;
            inline(state, c, Normal, false);
        }
        None => c.comment(c.s.len(), Style::Comment),
    }
}

fn find(c: &Cursor<'_>, from: usize, text: &[u8]) -> Option<usize> {
    c.s.get(from..)?.windows(text.len()).position(|w| w == text).map(|n| from + n)
}

/// The end of `[...]` or `(...)` from its opening at `i`, past the closing mark.
fn group(c: &Cursor<'_>, i: usize, close: u8) -> Option<usize> {
    let mut at = i + 1;
    while at < c.s.len() {
        match c.s[at] {
            b'\\' => at += 1,
            b if b == close => return Some(at + 1),
            _ => {}
        }
        at += 1;
    }
    None
}

fn inline(state: &mut State, c: &mut Cursor<'_>, base: Style, table: bool) {
    while !c.done() {
        let b = c.peek(0);
        let before = c.i.checked_sub(1).map_or(0, |i| c.s[i]);
        let run = c.s[c.i..].iter().take_while(|x| **x == b).count();
        match b {
            b'\\' if c.peek(1).is_ascii_punctuation() => c.put_len(2, SpecialChar),
            b'`' => {
                let end = (c.i + run..c.s.len()).find(|&i| {
                    c.s[i] == b'`' && c.s[i - 1] != b'`' && c.s[i..].iter().take_while(|x| **x == b'`').count() == run
                });
                match end {
                    Some(end) => c.put(end + run, Information, PLAIN),
                    None => c.put(c.i + run, base, PLAIN),
                }
            }
            b'*' | b'_' => {
                let font = [SLANTED, BOLD, BOLD | SLANTED][run.min(3) - 1];
                let mark = &c.s[c.i..c.i + run.min(3)];
                let opens = !matches!(c.peek(run), 0 | b' ' | b'\t') && !(b == b'_' && is_word(before));
                let closes = |i: usize| c.s[i - 1] != b' ' && !(b == b'_' && is_word(c.at(i + mark.len())));
                let mut end = if opens { find(c, c.i + run + 1, mark) } else { None };
                while let Some(at) = end.filter(|&at| !closes(at)) {
                    end = find(c, at + 1, mark);
                }
                match end {
                    Some(end) => {
                        let run = c.s[end..].iter().take_while(|x| **x == b).count().min(run);
                        c.put(end + run, base, font);
                    }
                    None => c.put(c.i + run, base, PLAIN),
                }
            }
            b'~' | b'=' if run == 2 => match find(c, c.i + 3, &[b, b]) {
                Some(end) => c.put(end + 2, if b == b'=' { Alert } else { base }, PLAIN),
                None => c.put_len(2, base),
            },
            b'!' if c.peek(1) == b'[' => {
                let text = group(c, c.i + 1, b']');
                let end = text.and_then(|t| match c.at(t) {
                    b'(' => group(c, t, b')'),
                    b'[' => group(c, t, b']'),
                    _ => None,
                });
                c.put(end.unwrap_or(c.i + 1), if end.is_some() { Alert } else { base }, crate::LIGHT);
            }
            b'[' => link(c, base),
            b'<' if c.looking_at("<!--") => {
                state.mode = Mode::Comment;
                c.comment(c.i + 4, Style::Comment);
                return comment(state, c);
            }
            b'<' => {
                let end = find(c, c.i, b">").map(|n| n + 1);
                let inside = end.map_or(&b""[..], |end| &c.s[c.i + 1..end - 1]);
                let name = inside.strip_prefix(b"/").unwrap_or(inside);
                if inside.starts_with(b"http://") || inside.starts_with(b"https://") || inside.starts_with(b"ftp://") {
                    c.put_len(1, Others);
                    c.put(c.i + inside.len(), Others, UNDERLINE);
                    c.put_len(1, Others);
                } else if inside.contains(&b'@') && !inside.contains(&b' ') {
                    c.put(c.i + 1, Others, PLAIN);
                    c.put(c.i + inside.len(), Others, SLANTED | UNDERLINE);
                    c.put_len(1, Others);
                } else if name.first().is_some_and(u8::is_ascii_alphabetic) {
                    tag(c, end.unwrap_or(c.s.len()));
                } else {
                    c.put_len(1, base);
                }
            }
            b'&' => {
                let end = (c.i + 1..c.s.len()).find(|&i| !is_word(c.s[i]) && c.s[i] != b'#').filter(|&i| c.s[i] == b';' && i > c.i + 1);
                c.put(end.map_or(c.i + 1, |e| e + 1), if end.is_some() { Number } else { base }, PLAIN);
            }
            b':' if is_word(c.peek(1)) && !is_word(before) => {
                let end = c.word_end(c.i + 1);
                if c.at(end) == b':' { c.put(end + 1, SpecialChar, PLAIN) } else { c.put_len(1, base) }
            }
            b'|' if table => {
                let mut end = c.i + 1;
                loop {
                    let from = c.skip_spaces(end);
                    let dashes = from + usize::from(c.at(from) == b':');
                    let n = c.s[dashes.min(c.s.len())..].iter().take_while(|b| **b == b'-').count();
                    if n >= 3 {
                        end = dashes + n + usize::from(c.at(dashes + n) == b':');
                    }
                    let bar = c.skip_spaces(end);
                    if n < 3 || c.at(bar) != b'|' {
                        break;
                    }
                    c.put(end, Preprocessor, PLAIN);
                    c.put(bar, base, PLAIN);
                    end = bar + 1;
                }
                c.put(end, Preprocessor, PLAIN);
            }
            b'h' | b'f' if !is_word(before) && (c.looking_at("http://") || c.looking_at("https://") || c.looking_at("ftp://")) => {
                let mut end = c.s[c.i..].iter().position(|b| b"\">` \t)".contains(b)).map_or(c.s.len(), |n| c.i + n);
                while b"!'(*,.:;<?~]}\\".contains(&c.at(end - 1)) {
                    end -= 1;
                }
                c.put(end, base, UNDERLINE);
            }
            b' ' if c.i + 2 == c.s.len() && c.peek(1) == b' ' => c.i += 2,
            _ => {
                let end = c.s[c.i + 1..].iter().position(|b| b.is_ascii_punctuation() || b"hf ".contains(b));
                c.put(end.map_or(c.s.len(), |n| c.i + 1 + n), base, PLAIN);
            }
        }
    }
}

/// `[text](address)`, `[text][name]`, `[^note]` and `[name]: address`.
fn link(c: &mut Cursor<'_>, base: Style) {
    let Some(end) = group(c, c.i, b']') else { return c.put_len(1, base) };
    if c.peek(1) == b'^' {
        return c.put(end, Others, SLANTED);
    }
    if c.first() && c.at(end) == b':' && c.at(end + 1) == b' ' {
        let from = c.skip_spaces(end + 1);
        c.put(from, Others, PLAIN);
        let to = c.s[from..].iter().position(|b| *b == b' ').map_or(c.s.len(), |n| from + n);
        c.put(to, Others, UNDERLINE);
        return c.put(c.s.len(), Others, PLAIN);
    }
    c.put_len(1, Style::Comment);
    c.put(end - 1, Others, UNDERLINE);
    let after = match c.at(end) {
        b'(' => group(c, end, b')'),
        b'[' => group(c, end, b']'),
        _ => None,
    };
    c.put(after.unwrap_or(end), Style::Comment, PLAIN);
}

/// An HTML tag with its attributes.
fn tag(c: &mut Cursor<'_>, end: usize) {
    let slash = usize::from(c.peek(1) == b'/');
    c.put(c.word_end(c.i + 1 + slash), Keyword, PLAIN);
    while c.i < end {
        match c.peek(0) {
            b'>' | b'/' => c.put_len(1, Keyword),
            b'"' | b'\'' => c.put(c.quoted_end(c.peek(0)).min(end), String, PLAIN),
            b'=' => c.put_len(1, Others),
            b if is_word(b) => c.put(c.word_end(c.i).min(end), Others, PLAIN),
            _ => c.i += 1,
        }
    }
}
