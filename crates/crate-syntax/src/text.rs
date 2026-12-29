//! What the highlighters of all languages share: a position in a line, and the pieces that look alike
//! everywhere, such as comments, numbers and `printf` codes.

use crate::{HighlightSpan, Style, BOLD, ITALIC};

pub struct Cursor<'a> {
    pub s: &'a [u8],
    pub i: usize,
    /// Where the line starts in the document.
    pub base: usize,
    pub out: &'a mut Vec<HighlightSpan>,
}

pub fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

pub fn is_start(b: u8) -> bool {
    is_word(b) && !b.is_ascii_digit()
}

/// Whether a space-separated list has the word.
pub fn listed(list: &str, word: &[u8]) -> bool {
    !word.is_empty() && list.split_ascii_whitespace().any(|w| w.as_bytes() == word)
}

impl<'a> Cursor<'a> {
    pub fn at(&self, i: usize) -> u8 {
        self.s.get(i).copied().unwrap_or(0)
    }

    pub fn peek(&self, ahead: usize) -> u8 {
        self.at(self.i + ahead)
    }

    pub fn done(&self) -> bool {
        self.i >= self.s.len()
    }

    pub fn looking_at(&self, text: &str) -> bool {
        self.s[self.i.min(self.s.len())..].starts_with(text.as_bytes())
    }

    /// The first byte that is not a space, from `i` on.
    pub fn skip_spaces(&self, mut i: usize) -> usize {
        while matches!(self.at(i), b' ' | b'\t') {
            i += 1;
        }
        i
    }

    /// Whether only spaces come before the position.
    pub fn first(&self) -> bool {
        self.skip_spaces(0) >= self.i
    }

    pub fn word_end(&self, mut i: usize) -> usize {
        while is_word(self.at(i)) {
            i += 1;
        }
        i
    }

    pub fn word(&self) -> &'a [u8] {
        &self.s[self.i..self.word_end(self.i)]
    }

    /// Colours up to `to` and goes on from there.
    pub fn put(&mut self, to: usize, style: Style, font: u8) {
        let mut to = to.min(self.s.len());
        // Never end inside a character.
        while to < self.s.len() && self.s[to] & 0xc0 == 0x80 {
            to += 1;
        }
        if to > self.i && (style != Style::Normal || font != 0) {
            let (start, end) = (self.base + self.i, self.base + to);
            match self.out.last_mut() {
                Some(last) if last.end_byte == start && (last.kind, last.font) == (style, font) => last.end_byte = end,
                _ => self.out.push(HighlightSpan { start_byte: start, end_byte: end, kind: style, font }),
            }
        }
        self.i = to.max(self.i);
    }

    pub fn put_len(&mut self, len: usize, style: Style) {
        self.put(self.i + len, style, 0);
    }

    /// Text of a comment up to `to`, where words such as TODO stand out.
    pub fn comment(&mut self, to: usize, style: Style) {
        const HIGH: &str = "ALERT ATTENTION DANGER HACK SECURITY";
        const MIDDLE: &str = "BUG CAUTION DEPRECATED FIXME NOLINT NOQA TASK TBD TODO WARNING";
        const LOW: &str = "NOTE NOTICE TEST TESTING";
        let to = to.min(self.s.len());
        let mut i = self.i;
        while i < to {
            let rest = &self.s[i..to];
            let (end, alert) = if rest.starts_with(b"###") {
                (i + 3, Some(Style::AlertLow))
            } else if rest.starts_with(b"{{{") || rest.starts_with(b"}}}") {
                (i + 3, Some(Style::RegionMarker))
            } else if is_word(self.s[i]) {
                let end = self.word_end(i).min(to);
                let word = &self.s[i..end];
                let alert = if !word[0].is_ascii_uppercase() {
                    None
                } else if listed(HIGH, word) {
                    Some(Style::AlertHigh)
                } else if listed(MIDDLE, word) {
                    Some(Style::AlertMiddle)
                } else if listed(LOW, word) {
                    Some(Style::AlertLow)
                } else if matches!(word, b"BEGIN" | b"END") {
                    Some(Style::RegionMarker)
                } else {
                    None
                };
                (end, alert)
            } else {
                (i + 1, None)
            };
            if let Some(alert) = alert {
                self.put(i, style, 0);
                self.put(end, alert, 0);
            }
            i = end;
        }
        self.put(to, style, 0);
    }

    /// Text of a documentation comment up to `to`, with its `@tags`.
    pub fn doc_comment(&mut self, to: usize) {
        const WITH_WORD: &str = "a anchor b c cite cond copybrief copydetails copydoc def dir e elseif em enum example exception exceptions extends file if ifnot implements include link memberof n namespace p package property related relates retval sa see throw throws tparam param verbinclude version xmlonly since";
        let to = to.min(self.s.len());
        while self.i < to {
            let rest = &self.s[self.i..to];
            let Some(at) = rest.iter().position(|b| matches!(b, b'@' | b'\\')) else { break };
            self.comment(self.i + at, Style::Comment);
            let end = self.word_end(self.i + 1).min(to);
            let tag = &self.s[self.i + 1..end];
            match tag {
                b"" => self.put_len(1, Style::Comment),
                b"note" => self.put(end, Style::Information, BOLD),
                b"warning" => self.put(end, Style::Warning, BOLD),
                _ => self.put(end, Style::Annotation, BOLD),
            }
            if listed(WITH_WORD, tag) {
                self.put(self.skip_spaces(self.i).min(to), Style::Comment, 0);
                let word = self.s[self.i..to].iter().position(|b| b.is_ascii_whitespace() || b",?;()[]".contains(b));
                self.put(word.map_or(to, |n| self.i + n), Style::CommentVar, BOLD);
            }
        }
        self.comment(to, Style::Comment);
    }

    /// Length of the digits `ok` accepts from `i`, with single separators between them.
    pub fn digits(&self, i: usize, separator: u8, ok: fn(u8) -> bool) -> usize {
        let mut n = 0;
        while ok(self.at(i + n)) || (n > 0 && self.at(i + n) == separator && ok(self.at(i + n + 1))) {
            n += 1;
        }
        n
    }

    /// The end of a decimal number from the position: digits, fraction and exponent.
    pub fn decimal_end(&self, separator: u8) -> usize {
        let digit = |b: u8| b.is_ascii_digit();
        let mut end = self.i + self.digits(self.i, separator, digit);
        if self.at(end) == b'.' && (end > self.i || digit(self.at(end + 1))) {
            end += 1 + self.digits(end + 1, separator, digit);
        }
        if matches!(self.at(end), b'e' | b'E') {
            let sign = usize::from(matches!(self.at(end + 1), b'+' | b'-'));
            let n = self.digits(end + 1 + sign, separator, digit);
            if n > 0 {
                end += 1 + sign + n;
            }
        }
        end
    }

    /// Length of a `printf` code such as `%-5.2lf` here, or 0.
    pub fn printf(&self) -> usize {
        if self.peek(0) != b'%' {
            return 0;
        }
        let mut i = self.i + 1;
        while b"-+ #0".contains(&self.at(i)) {
            i += 1;
        }
        let number = |c: &Self, i: usize| if c.at(i) == b'*' { i + 1 } else { i + c.digits(i, 0, |b| b.is_ascii_digit()) };
        i = number(self, i);
        if self.at(i) == b'.' {
            i = number(self, i + 1);
        }
        for size in ["hh", "ll", "h", "l", "j", "z", "t", "L"] {
            if self.s[i.min(self.s.len())..].starts_with(size.as_bytes()) {
                i += size.len();
                break;
            }
        }
        if self.at(i) != 0 && b"dioxXubnfFeEaAgGcsp%".contains(&self.at(i)) { i + 1 - self.i } else { 0 }
    }

    /// Length of a replacement field such as `{0:>5}` or `{}` here, or 0.
    pub fn field(&self) -> usize {
        if self.peek(0) != b'{' {
            return 0;
        }
        let mut i = self.i + 1;
        while is_word(self.at(i)) || b".[]".contains(&self.at(i)) {
            i += 1;
        }
        if self.at(i) == b'!' && b"rsa".contains(&self.at(i + 1)) {
            i += 2;
        }
        if self.at(i) == b':' {
            i += 1;
            while self.at(i).is_ascii_alphanumeric() || (self.at(i) != 0 && b"<>=^+- #,._%*".contains(&self.at(i))) {
                i += 1;
            }
        }
        if self.at(i) == b'}' { i + 1 - self.i } else { 0 }
    }

    /// Length of a backslash code here: `simple` lists the letters that stand alone.
    pub fn escape(&self, simple: &[u8]) -> usize {
        let hex = |from: usize, most: usize| (0..most).take_while(|n| self.peek(from + n).is_ascii_hexdigit()).count();
        match self.peek(1) {
            b'x' => 2 + hex(2, 2),
            b'u' if self.peek(2) == b'{' => {
                let n = hex(3, 8);
                if self.peek(3 + n) == b'}' { 4 + n } else { 2 }
            }
            b'u' => 2 + hex(2, 4),
            b'U' => 2 + hex(2, 8),
            b'0'..=b'7' => 1 + (0..3).take_while(|n| matches!(self.peek(1 + n), b'0'..=b'7')).count(),
            c if c != 0 && simple.contains(&c) => 2,
            _ => 0,
        }
    }

    /// A string or character up to its closing `quote`, both included if it is there.
    pub fn quoted_end(&self, quote: u8) -> usize {
        let mut i = self.i + 1;
        while i < self.s.len() && self.s[i] != quote {
            i += if self.s[i] == b'\\' { 2 } else { 1 };
        }
        (i + 1).min(self.s.len())
    }
}

pub const PLAIN: u8 = 0;
pub const SLANTED: u8 = ITALIC;
