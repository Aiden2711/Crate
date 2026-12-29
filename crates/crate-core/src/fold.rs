//! Code folding: what an open bracket encloses, or, in languages that nest by indentation, the
//! deeper lines that follow. A fold is its first line, which stays in view, and the last one it hides.

use crate::buffer::TextBuffer;

/// Longer lines are not searched for brackets.
const LONG_LINE: usize = 8192;

/// Follows the brackets of one line, skipping those in quotes and comments.
fn brackets(line: &str, comment: &mut bool, mut bracket: impl FnMut(bool)) {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if *comment {
            if b[i..].starts_with(b"*/") {
                *comment = false;
                i += 1;
            }
        } else if b[i..].starts_with(b"//") {
            return;
        } else if b[i..].starts_with(b"/*") {
            *comment = true;
            i += 1;
        } else if matches!(b[i], b'"' | b'`') || (b[i] == b'\'' && (b.get(i + 1) == Some(&b'\\') || b[i + 1..].iter().take(5).any(|&c| c == b'\''))) {
            // A lone quote is a lifetime or an apostrophe, not the start of a string.
            let quote = b[i];
            i += 1;
            while i < b.len() && b[i] != quote {
                i += usize::from(b[i] == b'\\') + 1;
            }
        } else if matches!(b[i], b'(' | b'[' | b'{') {
            bracket(true);
        } else if matches!(b[i], b')' | b']' | b'}') {
            bracket(false);
        }
        i += 1;
    }
}

impl TextBuffer {
    fn short_line(&self, line: usize) -> Option<String> {
        let slice = self.line(line);
        (slice.byte_len() <= LONG_LINE).then(|| slice.to_string())
    }

    /// The blanks before a line's text; none for a blank line.
    fn indent_of(&self, line: usize) -> Option<usize> {
        self.line(line).chars().enumerate().find(|(_, c)| !c.is_whitespace()).map(|(i, _)| i)
    }

    /// The last line folding `line` would hide, if it would hide any.
    pub fn fold_end(&self, line: usize, by_indent: bool) -> Option<usize> {
        let lines = self.len_lines();
        if line >= lines {
            return None;
        }
        if by_indent {
            let own = self.indent_of(line)?;
            let mut end = line;
            for next in line + 1..lines {
                match self.indent_of(next) {
                    Some(deeper) if deeper > own => end = next,
                    Some(_) => break,
                    None => {}
                }
            }
            return (end > line).then_some(end);
        }
        let (mut open, mut comment) = (0usize, false);
        brackets(&self.short_line(line)?, &mut comment, |opens| open = if opens { open + 1 } else { open.saturating_sub(1) });
        if open == 0 {
            return None;
        }
        // The line that closes the outermost of them.
        let mut depth = 1usize;
        let mut inner = open - 1;
        for next in line + 1..lines {
            let Some(text) = self.short_line(next) else { continue };
            let mut closed = false;
            brackets(&text, &mut comment, |opens| {
                if opens {
                    inner += 1;
                } else if inner > 0 {
                    inner -= 1;
                } else if depth > 0 {
                    depth -= 1;
                    closed = true;
                }
            });
            if closed {
                return (next > line + 1).then(|| next - 1);
            }
        }
        None
    }

    /// The folded parts, by their first line.
    pub fn folds(&self) -> &[(usize, usize)] {
        &self.folds
    }

    pub fn fold(&mut self, line: usize, end: usize) {
        if let Err(at) = self.folds.binary_search_by_key(&line, |f| f.0) {
            self.folds.insert(at, (line, end));
        }
    }

    pub fn unfold(&mut self, line: usize) -> bool {
        let found = self.folds.binary_search_by_key(&line, |f| f.0);
        found.map(|at| self.folds.remove(at)).is_ok()
    }

    pub fn unfold_all(&mut self) {
        self.folds.clear();
    }

    /// Opens whatever keeps `line` out of view.
    pub fn reveal(&mut self, line: usize) {
        self.folds.retain(|&(start, end)| line <= start || line > end);
    }

    pub fn is_hidden(&self, line: usize) -> bool {
        self.folds.iter().take_while(|f| f.0 < line).any(|f| line <= f.1)
    }

    /// The first line after `line` that is in view; past the end if there is none.
    pub fn next_shown(&self, line: usize) -> usize {
        let mut next = line + 1;
        for &(start, end) in &self.folds {
            if start < next && next <= end {
                next = end + 1;
            }
        }
        next
    }

    /// `line`, or the first line of the fold that hides it.
    pub fn shown_at_or_before(&self, line: usize) -> usize {
        self.folds.iter().find(|f| f.0 < line && line <= f.1).map_or(line, |f| f.0)
    }

    /// Keeps folds with their text when lines `first..=last` become `added + 1` lines. A change
    /// that reaches into a fold opens it, unless it stays on the first line.
    pub(crate) fn move_folds(&mut self, first: usize, last: usize, added: usize, at_line_start: bool) {
        let removed = last - first;
        self.folds.retain_mut(|(start, end)| {
            if first > *end {
                return true;
            }
            let above = last < *start || (at_line_start && removed == 0 && first == *start);
            if above {
                *start = *start + added - removed;
                *end = *end + added - removed;
                return true;
            }
            first == *start && removed == 0 && added == 0
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_enclose_what_folds_and_quoted_ones_do_not_count() {
        let b = TextBuffer::from_str("fn a() {\n    let s = \"{\";\n    // }\n    if x {\n        y('}');\n    }\n}\nfn b() {}\nlet v = [\n];\n");
        assert_eq!(b.fold_end(0, false), Some(5), "the closing bracket stays in view");
        assert_eq!(b.fold_end(3, false), Some(4));
        assert_eq!(b.fold_end(1, false), None);
        assert_eq!(b.fold_end(7, false), None, "closed on its own line");
        assert_eq!(b.fold_end(8, false), None, "nothing between");
        assert_eq!(b.fold_end(99, false), None);
    }

    #[test]
    fn indentation_encloses_the_deeper_lines() {
        let b = TextBuffer::from_str("def f():\n    a\n\n    if x:\n        b\n\nc\n");
        assert_eq!(b.fold_end(0, true), Some(4), "blank lines at the end stay in view");
        assert_eq!(b.fold_end(3, true), Some(4));
        assert_eq!(b.fold_end(1, true), None);
        assert_eq!(b.fold_end(2, true), None);
        assert_eq!(b.fold_end(6, true), None);
    }
}
