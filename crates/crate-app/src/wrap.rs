//! Splits a line into the rows it is shown on. Widths are counted in character cells of the
//! monospaced editor font, so no text has to be shaped to know where a line breaks.

use crate_core::buffer::RopeSlice;
use iced_tiny_skia::graphics::text::cosmic_text::TAB_WIDTH;
use std::sync::atomic::Ordering;

/// One screen row of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Row {
    /// Where the row starts in its line.
    pub byte: usize,
    pub ch: usize,
    /// Cells left empty before the text, to line continuation rows up with the line's indentation.
    pub indent: usize,
}

/// Tab stops are the same for everything measured and drawn until the next document is dealt with.
pub fn tab_width() -> usize {
    usize::from(TAB_WIDTH.load(Ordering::Relaxed)).max(1)
}

pub fn set_tab_width(width: usize) {
    TAB_WIDTH.store(width.clamp(1, 200) as u16, Ordering::Relaxed);
}

/// Cells taken by a character that starts `at` cells into its row.
pub fn width(c: char, at: usize) -> usize {
    match c {
        '\t' => tab_width() - at % tab_width(),
        '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' => 0,
        '\u{1100}'..='\u{115f}'
        | '\u{2e80}'..='\u{a4cf}'
        | '\u{ac00}'..='\u{d7a3}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff00}'..='\u{ff60}'
        | '\u{ffe0}'..='\u{ffe6}'
        | '\u{1f300}'..='\u{1faff}'
        | '\u{20000}'..='\u{3fffd}' => 2,
        _ => 1,
    }
}

/// Whether a row may end between two characters, the first of them the last that is not white space.
/// These are Unicode's line breaking rules as far as they matter in code and prose.
fn may_break(before: char, spaces: bool, after: char) -> bool {
    let closes = |c| matches!(c, ')' | ']' | '}' | '!' | '?' | '/' | ',' | '.' | ':' | ';' | '\u{3001}' | '\u{3002}' | '\u{ff0c}' | '\u{ff0e}' | '\u{ff09}' | '\u{300d}');
    let opens = |c| matches!(c, '(' | '[' | '{' | '\u{ff08}' | '\u{300c}');
    let quotes = |c| matches!(c, '"' | '\'' | '\u{ab}' | '\u{bb}' | '\u{2018}'..='\u{201f}');
    let wide = |c| width(c, 0) == 2;
    if closes(after) || opens(before) {
        return false;
    }
    if spaces {
        return true;
    }
    let hyphen = |c| matches!(c, '-' | '|' | '\u{2010}' | '\u{2012}' | '\u{2013}' | '\u{ad}');
    if hyphen(after) || quotes(before) || quotes(after) || matches!(before, '\u{a0}') || matches!(after, '\u{a0}' | '\u{2026}') {
        return false;
    }
    if before == '\u{2014}' || after == '\u{2014}' {
        return before != after;
    }
    if wide(before) || wide(after) {
        return true;
    }
    let sign = |c| matches!(c, '$' | '%' | '+' | '\\' | '\u{20ac}' | '\u{a3}');
    match before {
        '-' => !after.is_ascii_digit(),
        '|' | '\u{2010}' | '\u{2012}' | '\u{2013}' | '\u{ad}' | '\u{2026}' => true,
        '}' => !sign(after),
        ')' | ']' => opens(after),
        '!' | '?' => true,
        '/' => !after.is_ascii_digit(),
        ',' | '.' | ':' | ';' => opens(after) || sign(after),
        _ => false,
    }
}

/// The rows of a line (with or without its line ending) in a view `cols` cells wide. Breaks where
/// Unicode allows it, else wherever the row is full. White space at the end of a row may stick out.
pub fn rows(line: RopeSlice<'_>, cols: usize) -> Vec<Row> {
    rows_past(line, cols, usize::MAX, 0, 0).0
}

/// The first rows of a line, at least `count` of them and `margin` starting after character `ch`,
/// and whether that is all of them. Splitting a whole line of megabytes is too slow for every key.
pub fn rows_past(line: RopeSlice<'_>, cols: usize, ch_wanted: usize, count: usize, margin: usize) -> (Vec<Row>, bool) {
    rows_after(line, cols, vec![Row::default()], ch_wanted, count, margin)
}

/// The rows of `old` that an edit at byte `from` cannot have changed, to carry on from. The row
/// before the edited one is redone too, since a shortened word may now fit at its end.
pub fn unchanged(line: RopeSlice<'_>, old: &[Row], from: usize) -> Option<Vec<Row>> {
    let keep = old.partition_point(|r| r.byte <= from).saturating_sub(2);
    // Tab widths depend on where a row started, so a line with tabs is wrapped from the top.
    let tabs = || line.chunks().any(|chunk| chunk.as_bytes().contains(&b'\t'));
    (keep > 1 && !tabs()).then(|| old[..keep].to_vec())
}

/// Like `rows_past`, starting from rows already known; the last one is wrapped again.
pub fn rows_after(line: RopeSlice<'_>, cols: usize, mut out: Vec<Row>, ch_wanted: usize, count: usize, margin: usize) -> (Vec<Row>, bool) {
    let cols = cols.max(8);
    let indent = line.chars().take_while(|c| matches!(c, ' ' | '\t')).fold(0, |x, c| x + width(c, x));
    let indent = if indent > cols * 4 / 5 { 0 } else { indent };
    let from = out.last().copied().unwrap_or_default();
    let (mut byte, mut ch, mut x) = (from.byte, from.ch, if out.len() > 1 { from.indent } else { 0 });
    // The last place the current row could break: byte, character, and cells used up to there.
    let mut last: Option<(usize, usize, usize)> = None;
    // The last character that is not white space, and whether any followed it.
    let mut before: Option<(char, bool)> = None;
    for c in line.byte_slice(from.byte..).chars() {
        if matches!(c, '\n' | '\r') {
            break;
        }
        if c.is_whitespace() {
            before = before.map(|(c, _)| (c, true));
        } else {
            if before.is_some_and(|(before, spaces)| may_break(before, spaces, c)) {
                last = Some((byte, ch, x));
            }
            before = Some((c, false));
            while x + width(c, x) > cols && ch > out.last().map_or(0, |r| r.ch) {
                let start = out.last().map_or(0, |r| r.ch);
                // Enough rows in all, and enough of them after the wanted character.
                if out.len() >= count && start > ch_wanted && out.len() - row_of(&out, ch_wanted) > margin {
                    return (out, false);
                }
                let (b, at, used) = last.take().filter(|l| l.1 > start).unwrap_or((byte, ch, x));
                out.push(Row { byte: b, ch: at, indent });
                x = indent + (x - used);
            }
        }
        x += width(c, x);
        byte += c.len_utf8();
        ch += 1;
    }
    (out, true)
}

/// The row holding character `col`.
pub fn row_of(rows: &[Row], col: usize) -> usize {
    rows.partition_point(|r| r.ch <= col).saturating_sub(1)
}

/// Cells from the left edge of the text to character `col` of the row's text.
pub fn cells(text: &str, row_indent: usize, col: usize) -> usize {
    text.chars().take(col).fold(row_indent, |x, c| x + width(c, x))
}

/// The character of the row's text that covers cell `x`, or its length.
pub fn col_at(text: &str, row_indent: usize, x: usize) -> usize {
    let mut used = row_indent;
    let mut col = 0;
    for c in text.chars() {
        used += width(c, used);
        if used > x {
            break;
        }
        col += 1;
    }
    col
}

/// The cells at which the tabs in a row start.
pub fn tabs(text: &str, row_indent: usize) -> Vec<usize> {
    if !text.contains('\t') {
        return Vec::new();
    }
    let mut used = row_indent;
    let mut tabs = Vec::new();
    for c in text.chars() {
        if c == '\t' {
            tabs.push(used);
        }
        used += width(c, used);
    }
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate_core::buffer::Rope;

    #[test]
    fn wrapping_on_from_an_edit_matches_wrapping_the_whole_line() {
        let text = "    alpha beta \u{6f22}\u{5b57} gamma_delta_epsilon_zeta a bb ccc ".repeat(40);
        let old = rows(Rope::from(text.as_str()).byte_slice(..), 24);
        let mut resumed = 0;
        for at in (0..text.len()).step_by(7).filter(|&at| text.is_char_boundary(at)) {
            for edit in ["x", " ", "a long inserted stretch of words ", "-"] {
                let mut changed = text.clone();
                if edit == "-" {
                    changed.remove(at);
                } else {
                    changed.insert_str(at, edit);
                }
                let rope = Rope::from(changed.as_str());
                let line = rope.byte_slice(..);
                let Some(kept) = unchanged(line, &old, at) else { continue };
                resumed += 1;
                let got = rows_after(line, 24, kept, usize::MAX, 0, 0).0;
                assert_eq!(got, rows(line, 24), "{edit:?} at byte {at}");
            }
        }
        assert!(resumed > 100);
    }

    fn texts(line: &str, cols: usize) -> Vec<String> {
        let rope = Rope::from(line);
        let rows = rows(rope.byte_slice(..), cols);
        let ends = rows.iter().skip(1).map(|r| r.byte).chain([line.trim_end_matches('\n').len()]);
        rows.iter().zip(ends).map(|(r, end)| format!("{}{}", " ".repeat(r.indent), &line[r.byte..end])).collect()
    }

    #[test]
    fn lines_break_at_spaces_and_keep_their_indentation() {
        assert_eq!(texts("short\n", 10), ["short"]);
        assert_eq!(texts("alpha beta gamma delta", 12), ["alpha beta ", "gamma delta"]);
        // The space after a full row does not count.
        assert_eq!(texts("alpha be   gamma", 8), ["alpha be   ", "gamma"]);
        assert_eq!(texts("one two-three", 8), ["one two-", "three"]);
        assert_eq!(texts("aaa/bbb.ccc (d) e", 9), ["aaa/", "bbb.ccc ", "(d) e"]);
        assert_eq!(texts("    one two three", 12), ["    one two ", "    three"]);
        // No space to break at: the row is simply full.
        assert_eq!(texts("abcdefghijklmnopqrst", 8), ["abcdefgh", "ijklmnop", "qrst"]);
        // Wide characters take two cells.
        assert_eq!(texts("漢字漢字漢字", 8), ["漢字漢字", "漢字"]);
    }

    #[test]
    fn no_row_is_wider_than_the_view_and_nothing_is_lost() {
        let lines = ["  a bb ccc dddd eeeee ffffff ggggggg hhhhhhhh", "\t\tx = \"a\tb\"", "                    deep indentation here", "a 漢字 b 漢字漢字漢字 c"];
        for line in lines {
            for cols in 8..40 {
                let rope = Rope::from(line);
                let found = rows(rope.byte_slice(..), cols);
                let chars: Vec<char> = line.chars().collect();
                for (i, row) in found.iter().enumerate() {
                    let end = found.get(i + 1).map_or(chars.len(), |r| r.ch);
                    assert!(end > row.ch, "{line:?} at {cols}: empty row");
                    let text: String = chars[row.ch..end].iter().collect();
                    let text = if end < chars.len() { text.trim_end().to_owned() } else { text };
                    assert!(cells(&text, row.indent, text.chars().count()) <= cols + 7 * usize::from(text.contains('\t')), "{line:?} at {cols}: {text:?}");
                }
            }
        }
    }

    #[test]
    fn splitting_part_of_a_line_agrees_with_splitting_all_of_it() {
        let rope = Rope::from("word and another one ".repeat(500));
        let all = rows(rope.byte_slice(..), 12);
        let (some, complete) = rows_past(rope.byte_slice(..), 12, 2_000, 10, 50);
        assert!(!complete && some.len() < all.len());
        assert_eq!(some[..], all[..some.len()]);
        assert!(some.len() > row_of(&all, 2_000) + 40, "{}", some.len());
    }

    #[test]
    fn columns_and_cells_convert_both_ways() {
        assert_eq!(cells("ab漢c", 2, 3), 6);
        assert_eq!(col_at("ab漢c", 2, 6), 3);
        assert_eq!(col_at("ab漢c", 2, 5), 2);
        assert_eq!(col_at("abc", 0, 99), 3);
        let rows = [Row { byte: 0, ch: 0, indent: 0 }, Row { byte: 5, ch: 5, indent: 2 }];
        assert_eq!((row_of(&rows, 0), row_of(&rows, 4), row_of(&rows, 5), row_of(&rows, 90)), (0, 0, 1, 1));
    }
}
