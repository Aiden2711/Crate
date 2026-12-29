//! Finds places deep in a large file where parsing can start and still colour correctly: line starts
//! that are outside every comment and string. Only that much of each language is read, which is far
//! cheaper than parsing it.

use crate::LangId;
use crop::Rope;

/// Safe points are kept at least this far apart.
const SPACING: usize = 16 * 1024;
/// Without a top-level line for this long, any line outside comments and strings will do.
const SETTLE_FOR_ANY_LINE: usize = 64 * 1024;

enum State {
    Code,
    /// Depth, for languages whose block comments nest.
    Block(u32),
    Quote(u8),
    Triple(u8),
    RustRaw(usize),
    CppRaw(Vec<u8>),
    Template,
    /// Markdown fence: its character and length.
    Fence(u8, usize),
}

struct Lexer {
    lang: LangId,
    state: State,
    /// Brace depth at each `${` of a JavaScript template still open.
    templates: Vec<u32>,
    braces: u32,
}

impl Lexer {
    fn at_rest(&self) -> bool {
        matches!(self.state, State::Code) && self.templates.is_empty()
    }

    fn line(&mut self, s: &[u8]) {
        use LangId::{Cpp, JavaScript, Json, Markdown, Python, Rust, Toml, TypeScript, C};
        let lang = self.lang;
        let script = matches!(lang, JavaScript | TypeScript);
        let slashes = matches!(lang, Rust | C | Cpp) || script;
        if lang == Markdown {
            let text = &s[s.iter().take_while(|b| **b == b' ').count().min(3)..];
            let mark = text.first().copied().filter(|b| matches!(b, b'`' | b'~'));
            let run = mark.map_or(0, |m| text.iter().take_while(|b| **b == m).count());
            match self.state {
                State::Fence(c, n) if mark == Some(c) && run >= n => self.state = State::Code,
                State::Code if run >= 3 => self.state = State::Fence(mark.unwrap_or(b'`'), run),
                _ => {}
            }
            return;
        }
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        // The last character of code before a `/`, which tells a regular expression from a division.
        let mut before = 0u8;
        let mut i = 0;
        while i < s.len() {
            let c = s[i];
            match &mut self.state {
                State::Block(depth) => {
                    if c == b'*' && at(i + 1) == b'/' {
                        *depth -= 1;
                        if *depth == 0 {
                            self.state = State::Code;
                        }
                        i += 1;
                    } else if lang == Rust && c == b'/' && at(i + 1) == b'*' {
                        *depth += 1;
                        i += 1;
                    }
                }
                State::Quote(q) => {
                    if c == b'\\' {
                        i += 1;
                    } else if c == *q {
                        self.state = State::Code;
                        before = c;
                    }
                }
                State::Triple(q) => {
                    if c == b'\\' {
                        i += 1;
                    } else if c == *q && at(i + 1) == c && at(i + 2) == c {
                        self.state = State::Code;
                        i += 2;
                    }
                }
                State::RustRaw(hashes) => {
                    if c == b'"' && s[i + 1..].iter().take_while(|b| **b == b'#').count() >= *hashes {
                        i += *hashes;
                        self.state = State::Code;
                    }
                }
                State::CppRaw(end) => {
                    if s[i..].starts_with(end) {
                        i += end.len() - 1;
                        self.state = State::Code;
                    }
                }
                State::Template => {
                    if c == b'\\' {
                        i += 1;
                    } else if c == b'`' {
                        self.state = State::Code;
                        before = c;
                    } else if c == b'$' && at(i + 1) == b'{' {
                        self.templates.push(self.braces);
                        self.state = State::Code;
                        before = b'{';
                        i += 1;
                    }
                }
                State::Fence(..) => {}
                State::Code => {
                    if slashes && c == b'/' && at(i + 1) == b'/' {
                        return;
                    }
                    if matches!(lang, Python | Toml) && c == b'#' {
                        return;
                    }
                    if slashes && c == b'/' && at(i + 1) == b'*' {
                        self.state = State::Block(1);
                        i += 1;
                    } else if script && c == b'/' && (before == 0 || b"(,=:[!&|?{};+-*%<>~^".contains(&before)) {
                        // A regular expression: skip it, as it may hold quotes.
                        let mut class = false;
                        i += 1;
                        while i < s.len() && (class || s[i] != b'/') {
                            match s[i] {
                                b'\\' => i += 1,
                                b'[' => class = true,
                                b']' => class = false,
                                _ => {}
                            }
                            i += 1;
                        }
                        before = b'/';
                    } else if script && c == b'`' {
                        self.state = State::Template;
                    } else if lang == Rust && c == b'r' && (i == 0 || !word(s[i - 1]) || s[i - 1] == b'b') && matches!(at(i + 1), b'"' | b'#') {
                        let hashes = s[i + 1..].iter().take_while(|b| **b == b'#').count();
                        if at(i + 1 + hashes) == b'"' {
                            self.state = State::RustRaw(hashes);
                            i += 1 + hashes;
                        }
                    } else if lang == Cpp && c == b'R' && at(i + 1) == b'"' {
                        let delimiter: Vec<u8> = s[i + 2..].iter().copied().take_while(|b| *b != b'(').collect();
                        i += 2 + delimiter.len();
                        self.state = State::CppRaw([b")", &delimiter[..], b"\""].concat());
                    } else if lang == Rust && c == b'\'' {
                        // A character literal; a lifetime has no closing quote.
                        if at(i + 1) == b'\\' {
                            i += 2;
                            while i < s.len() && s[i] != b'\'' {
                                i += 1;
                            }
                        } else {
                            let width = match at(i + 1) {
                                0xf0.. => 4,
                                0xe0.. => 3,
                                0xc0.. => 2,
                                _ => 1,
                            };
                            if at(i + 1 + width) == b'\'' {
                                i += 1 + width;
                            }
                        }
                    } else if c == b'"' || (c == b'\'' && !matches!(lang, Json | Rust)) {
                        // `1'000` in C++ separates digits.
                        if lang == Cpp && c == b'\'' && i > 0 && s[i - 1].is_ascii_digit() {
                        } else if matches!(lang, Python | Toml) && at(i + 1) == c && at(i + 2) == c {
                            self.state = State::Triple(c);
                            i += 2;
                        } else {
                            self.state = State::Quote(c);
                        }
                    } else {
                        if c == b'{' {
                            self.braces += 1;
                        } else if c == b'}' {
                            if self.templates.last() == Some(&self.braces) {
                                self.templates.pop();
                                self.state = State::Template;
                            } else {
                                self.braces = self.braces.saturating_sub(1);
                            }
                        }
                        if !c.is_ascii_whitespace() {
                            before = c;
                        }
                    }
                }
            }
            i += 1;
        }
        // Ordinary strings end with their line unless it is continued; Rust's and TOML's do not.
        if matches!(self.state, State::Quote(_)) && lang != Rust && s.last() != Some(&b'\\') {
            self.state = State::Code;
        }
    }
}

/// How far past `until` to look for a safe point before giving up: the longest comment or string
/// that is followed to its end.
const REACH: usize = 1024 * 1024;

/// Adds safe points to `points` (sorted line starts, all valid for `text`) until one is at or past
/// `until`, or there is none within `REACH` of it.
pub fn extend(points: &mut Vec<usize>, lang: LangId, text: &Rope, until: usize) {
    let from = points.last().copied().unwrap_or(0);
    if from >= until {
        return;
    }
    let mut lexer = Lexer { lang, state: State::Code, templates: Vec::new(), braces: 0 };
    let mut line = Vec::new();
    let mut at = from;
    let mut last = from;
    let mut blank_before = false;
    for raw in text.byte_slice(from..).raw_lines() {
        if last >= until || at > until + REACH {
            break;
        }
        line.clear();
        for chunk in raw.chunks() {
            line.extend_from_slice(chunk.as_bytes());
        }
        let length = line.len();
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line.pop();
        }
        if at >= last + SPACING && lexer.at_rest() {
            let top_level = blank_before && line.first().is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'#' | b'['));
            if top_level || at >= last + SETTLE_FOR_ANY_LINE {
                points.push(at);
                last = at;
            }
        }
        blank_before = line.iter().all(u8::is_ascii_whitespace);
        lexer.line(&line);
        at += length;
    }
}
