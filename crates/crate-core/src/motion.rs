//! Where word movement, double clicks, Enter and bracket matching lead, as in Kate.

use crate::buffer::{Cursor, TextBuffer};

/// How far a partner bracket is looked for, so a huge file costs no more on every frame.
const BRACKET_REACH: usize = 256 * 1024;

/// Blanks, letters of words, and the signs between them.
fn class(c: char) -> u8 {
    match c {
        c if c.is_whitespace() => 0,
        c if c.is_alphanumeric() || c == '_' => 1,
        _ => 2,
    }
}

fn blanks(chars: &[char]) -> usize {
    chars.iter().take_while(|&&c| c == ' ' || c == '\t').count()
}

/// How far on each side of the cursor words are looked for.
const REACH: usize = 1 << 18;

impl TextBuffer {
    /// Words that start like `prefix`, whatever their case, before the word at `cursor` (or after it,
    /// with `below`), nearest first.
    pub fn words_like(&self, prefix: &str, cursor: Cursor, below: bool) -> Vec<String> {
        let rope = self.rope();
        let at = self.cursor_to_byte(cursor);
        // Only the text near the cursor: a huge file is too slow to search on every key.
        let from = self.floor_char_boundary(if below { at } else { at.saturating_sub(REACH) });
        let to = self.floor_char_boundary(if below { at.saturating_add(REACH) } else { at });
        let text = rope.byte_slice(from..to).to_string();
        // The word the cursor is in is not one to offer.
        let (before, after) = (rope.byte_slice(..at), rope.byte_slice(at..));
        let in_word = |c: &char| class(*c) == 1;
        let text = if below {
            let rest: usize = after.chars().take_while(in_word).map(char::len_utf8).sum();
            &text[rest.min(text.len())..]
        } else {
            let typed: usize = before.chars().rev().take_while(in_word).map(char::len_utf8).sum();
            &text[..text.len().saturating_sub(typed)]
        };
        // Compared letter by letter: this runs on every key, over every word in reach.
        let lower: Vec<char> = prefix.chars().flat_map(char::to_lowercase).collect();
        let starts = |w: &str| {
            let mut letters = w.chars().flat_map(char::to_lowercase);
            lower.iter().all(|&c| letters.next() == Some(c))
        };
        let mut words: Vec<&str> = if below {
            text.split(|c| class(c) != 1).filter(|w| w.len() > prefix.len() && !w.starts_with(|c: char| c.is_numeric()) && starts(w)).collect()
        } else {
            text.split(|c| class(c) != 1).rev().filter(|w| w.len() > prefix.len() && !w.starts_with(|c: char| c.is_numeric()) && starts(w)).collect()
        };
        let mut seen = std::collections::HashSet::new();
        words.retain(|w| seen.insert(*w));
        words
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    /// The start of the word or group of signs before a cursor.
    pub fn word_left(&self, cursor: Cursor) -> Cursor {
        let line: Vec<char> = self.line_text(cursor.line).chars().collect();
        let mut col = cursor.col.min(line.len());
        if col == 0 {
            return match cursor.line.checked_sub(1) {
                Some(above) => Cursor::new(above, self.line_len(above)),
                None => cursor,
            };
        }
        while col > 0 && class(line[col - 1]) == 0 {
            col -= 1;
        }
        if col > 0 {
            let run = class(line[col - 1]);
            while col > 0 && class(line[col - 1]) == run {
                col -= 1;
            }
        }
        Cursor::new(cursor.line, col)
    }

    /// The start of what follows the word or group of signs at a cursor.
    pub fn word_right(&self, cursor: Cursor) -> Cursor {
        let line: Vec<char> = self.line_text(cursor.line).chars().collect();
        let mut col = cursor.col.min(line.len());
        if col == line.len() {
            return if cursor.line + 1 < self.len_lines() { Cursor::new(cursor.line + 1, 0) } else { cursor };
        }
        let run = class(line[col]);
        while run != 0 && col < line.len() && class(line[col]) == run {
            col += 1;
        }
        while col < line.len() && class(line[col]) == 0 {
            col += 1;
        }
        Cursor::new(cursor.line, col)
    }

    /// The columns of the word a cursor is in or beside.
    pub fn word_around(&self, cursor: Cursor) -> Option<(usize, usize)> {
        let line: Vec<char> = self.line_text(cursor.line).chars().collect();
        let is_word = |i: usize| line.get(i).is_some_and(|&c| class(c) == 1);
        let mut start = cursor.col.min(line.len());
        let mut end = start;
        while start > 0 && is_word(start - 1) {
            start -= 1;
        }
        while is_word(end) {
            end += 1;
        }
        (start < end).then_some((start, end))
    }

    /// For Enter at a cursor: what the new line starts with, and how many blanks after the cursor go.
    pub fn newline_indent(&self, cursor: Cursor) -> (String, usize) {
        let line: Vec<char> = self.line_text(cursor.line).chars().collect();
        let (before, after) = line.split_at(cursor.col.min(line.len()));
        let strip = blanks(after);
        let lead = blanks(before);
        let mut indent: String = before[..lead].iter().collect();
        // A line with nothing on it says nothing about the indentation: the ones above do.
        if lead == before.len() && strip == after.len() {
            if let Some(above) = (0..=cursor.line).rev().map(|l| self.line_text(l)).find(|l| !l.trim().is_empty()) {
                indent = above.chars().take_while(|&c| c == ' ' || c == '\t').collect();
            }
        }
        (indent, strip)
    }

    /// The bytes of the bracket after or before a cursor and of its partner.
    pub fn bracket_pair(&self, cursor: Cursor) -> Option<(usize, usize)> {
        const PAIRS: [(u8, u8); 3] = [(b'(', b')'), (b'[', b']'), (b'{', b'}')];
        let rope = self.rope();
        let at = self.cursor_to_byte(cursor);
        [Some(at), at.checked_sub(1)].into_iter().flatten().filter(|&i| i < rope.byte_len()).find_map(|from| {
            let bracket = rope.byte(from);
            let partner = |bytes: &mut dyn Iterator<Item = u8>, same: u8, other: u8| {
                let mut depth = 0usize;
                bytes.take(BRACKET_REACH).position(|b| {
                    depth += usize::from(b == same);
                    depth -= usize::from(b == other);
                    depth == 0
                })
            };
            if let Some(&(open, close)) = PAIRS.iter().find(|p| p.0 == bracket) {
                partner(&mut rope.byte_slice(from..).bytes(), open, close).map(|n| (from, from + n))
            } else if let Some(&(open, close)) = PAIRS.iter().find(|p| p.1 == bracket) {
                partner(&mut rope.byte_slice(..=from).bytes().rev(), close, open).map(|n| (from, from - n))
            } else {
                None
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: usize, col: usize) -> Cursor {
        Cursor::new(line, col)
    }

    #[test]
    fn words_are_jumped_one_at_a_time_and_across_lines() {
        let b = TextBuffer::from_str("foo.bar  baz_1\n  año");
        let mut right = vec![at(0, 0)];
        while *right.last().unwrap() != at(1, 5) && right.len() < 20 {
            right.push(b.word_right(*right.last().unwrap()));
        }
        assert_eq!(right, [at(0, 0), at(0, 3), at(0, 4), at(0, 9), at(0, 14), at(1, 0), at(1, 2), at(1, 5)]);
        let mut left = vec![at(1, 5)];
        while *left.last().unwrap() != at(0, 0) && left.len() < 20 {
            left.push(b.word_left(*left.last().unwrap()));
        }
        assert_eq!(left, [at(1, 5), at(1, 2), at(1, 0), at(0, 14), at(0, 9), at(0, 4), at(0, 3), at(0, 0)]);
    }

    #[test]
    fn a_double_click_takes_the_word_under_or_before_it() {
        let b = TextBuffer::from_str("let año_2 = (x);");
        assert_eq!(b.word_around(at(0, 5)), Some((4, 9)));
        assert_eq!(b.word_around(at(0, 9)), Some((4, 9)), "just past its end");
        assert_eq!(b.word_around(at(0, 13)), Some((13, 14)));
        assert_eq!(b.word_around(at(0, 11)), None, "between blanks and signs");
    }

    #[test]
    fn a_new_line_keeps_the_indentation() {
        let b = TextBuffer::from_str("    one two\n\n\t\tx\n    \nflat");
        assert_eq!(b.newline_indent(at(0, 11)), ("    ".into(), 0));
        assert_eq!(b.newline_indent(at(0, 7)), ("    ".into(), 1), "the blank before `two` goes");
        assert_eq!(b.newline_indent(at(0, 2)), ("  ".into(), 2), "Enter inside the indentation keeps the text where it was");
        assert_eq!(b.newline_indent(at(1, 0)), ("    ".into(), 0), "an empty line takes it from above");
        assert_eq!(b.newline_indent(at(2, 3)), ("\t\t".into(), 0));
        assert_eq!(b.newline_indent(at(3, 4)), ("\t\t".into(), 0));
        assert_eq!(b.newline_indent(at(4, 4)), (String::new(), 0));
        assert_eq!(b.newline_indent(at(0, 0)), (String::new(), 4));
    }

    #[test]
    fn brackets_find_their_partner_from_either_side() {
        let b = TextBuffer::from_str("a(b[c]\n{d}e)f ]");
        let pair = |line, col| b.bracket_pair(at(line, col));
        assert_eq!(pair(0, 1), Some((1, 11)), "before the opening one");
        assert_eq!(pair(0, 2), Some((1, 11)), "after it");
        assert_eq!(pair(1, 4), Some((11, 1)), "before the closing one");
        assert_eq!(pair(0, 3), Some((3, 5)));
        assert_eq!(pair(1, 0), Some((7, 9)));
        assert_eq!(pair(0, 0), None);
        assert_eq!(pair(1, 7), None, "a bracket without a partner");
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;

    #[test]
    #[ignore = "a timing, not a check"]
    fn time_words_like() {
        let b = TextBuffer::from_str(&"let value_of_thing = other_value + compute(alpha, beta);\n".repeat(40_000));
        let at = b.byte_to_cursor(b.len_bytes() / 2);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            std::hint::black_box((b.words_like("val", at, false), b.words_like("val", at, true)));
        }
        println!("per key: {:?}", start.elapsed() / 20);
    }

    #[test]
    fn words_of_the_document_come_nearest_first_and_only_once() {
        let b = TextBuffer::from_str("alpha almond\nbeta Also al\nalmond alps");
        let at = Cursor::new(1, 12);
        assert_eq!(b.words_like("al", at, false), ["Also", "almond", "alpha"], "above, nearest first");
        assert_eq!(b.words_like("al", at, true), ["almond", "alps"]);
        assert_eq!(b.words_like("alps", Cursor::new(2, 11), false), [""; 0], "not the word being typed");
        let numbers = TextBuffer::from_str("x2 10 2nd\n");
        assert_eq!(numbers.words_like("", Cursor::new(1, 0), false), ["x2"], "numbers are not words");
    }
}
