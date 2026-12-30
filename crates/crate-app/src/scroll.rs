//! Where text is on screen: rows (word wrap), vertical scrolling by rows and sideways scrolling.

use crate::wrap::{self, Row};
use crate::{ui, App};
use crate_syntax::LangId;
use crate_core::buffer::{Cursor, RopeSlice};
use crate_core::workspace::{DocId, Document, ViewSpaceId};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Rows of long lines, which are too slow to split again for every frame: by document and line,
/// with the text version and width they were made for.
/// The last bracket count: what it was for (document, line, byte, starting depth), the text's serial, the depth.
pub type DepthCache = std::cell::Cell<Option<((DocId, usize, usize, usize), u64, usize)>>;

pub type RowCache = RefCell<BTreeMap<(DocId, usize), (u64, usize, Rc<Vec<Row>>, bool)>>;
const LONG_LINE: usize = 4096;
/// Rows of a long line kept ready beyond the cursor and the top of the view: more than fit a screen.
const SPARE_ROWS: usize = 400;
/// Cells kept between the cursor and the edge when scrolling sideways.
const MARGIN: usize = 8;

impl App {
    /// Cells of text that fit across a pane. Like Kate, this counts the gap before the text as room.
    pub fn text_cols(&self, vs_id: ViewSpaceId, doc: &Document) -> usize {
        let rect = self.view_rect(vs_id);
        let minimap = if self.shows_minimap(rect.width) { ui::MINIMAP_W } else { 0.0 };
        let room = rect.width - ui::gutter_width(doc.buffer.len_lines(), self.font_size, self.is_code(doc.id)) - minimap;
        ((room / ui::cell_width(self.font_size)) as usize).max(8)
    }

    /// Whether a document is laid out like code: any file, and new documents with a language.
    pub fn is_code(&self, doc_id: DocId) -> bool {
        self.docs.get(doc_id).is_some_and(|d| d.path.is_some())
            || self.doc_langs.get(&doc_id).is_some_and(|lang| *lang != LangId::PlainText)
    }

    pub fn shows_minimap(&self, pane_width: f32) -> bool {
        self.prefs.show_minimap && pane_width > 300.0
    }

    fn scroll_col(&self, vs_id: ViewSpaceId, doc_id: DocId) -> usize {
        self.viewspaces.get(&vs_id).and_then(|v| v.view_states.get(&doc_id)).map_or(0, |s| s.scroll_col)
    }

    /// The screen rows of a line. Without word wrap there is one, starting at the sideways scroll.
    pub fn line_rows(&self, vs_id: ViewSpaceId, doc_id: DocId, doc: &Document, line: usize) -> Rc<Vec<Row>> {
        let slice = doc.buffer.line(line);
        if !self.prefs.wrap {
            let skipped = slice.chars().take_while(|c| !matches!(c, '\n' | '\r')).take(self.scroll_col(vs_id, doc_id));
            let (byte, ch) = skipped.fold((0, 0), |(byte, ch), c| (byte + c.len_utf8(), ch + 1));
            return Rc::new(vec![Row { byte, ch, indent: 0 }]);
        }
        let cols = self.text_cols(vs_id, doc);
        if slice.byte_len() <= LONG_LINE {
            return Rc::new(wrap::rows(slice, cols));
        }
        let state = self.viewspaces.get(&vs_id).and_then(|v| v.view_states.get(&doc_id));
        let col = state.map_or(0, |s| if s.cursor.line == line { s.cursor.col } else { 0 });
        let top = state.map_or(0, |s| if s.scroll_line == line { s.scroll_row } else { 0 });
        self.long_rows(doc_id, doc, line, cols, col, top)
    }

    /// Rows of a long line, far enough past character `col` and row `top`.
    fn long_rows(&self, doc_id: DocId, doc: &Document, line: usize, cols: usize, col: usize, top: usize) -> Rc<Vec<Row>> {
        let serial = doc.buffer.serial();
        let mut cache = self.row_cache.borrow_mut();
        if let Some((of, at, rows, complete)) = cache.get(&(doc_id, line)) {
            let enough = || rows.len() >= top + SPARE_ROWS && rows.len() - wrap::row_of(rows, col) > SPARE_ROWS / 2;
            if *of == serial && *at == cols && (*complete || enough()) {
                return rows.clone();
            }
        }
        let slice = doc.buffer.line(line);
        // After one edit in this line, the rows above it still stand.
        let kept = cache.get(&(doc_id, line)).filter(|(_, at, ..)| *at == cols).and_then(|(of, _, rows, _)| {
            let from = doc.buffer.only_edit_since(*of)?.checked_sub(doc.buffer.line_to_byte(line))?;
            wrap::unchanged(slice, rows, from)
        });
        if cache.len() > 32 {
            cache.clear();
        }
        let kept = kept.unwrap_or_else(|| vec![Default::default()]);
        let (rows, complete) = wrap::rows_after(slice, cols, kept, col, top + SPARE_ROWS, SPARE_ROWS);
        let rows = Rc::new(rows);
        cache.insert((doc_id, line), (serial, cols, rows.clone(), complete));
        rows
    }

    /// Every row of a line: needed to arrive at its last one from below.
    fn all_rows(&self, vs_id: ViewSpaceId, doc_id: DocId, doc: &Document, line: usize) -> Rc<Vec<Row>> {
        if doc.buffer.line(line).byte_len() <= LONG_LINE {
            return self.line_rows(vs_id, doc_id, doc, line);
        }
        let cols = self.text_cols(vs_id, doc);
        self.long_rows(doc_id, doc, line, cols, usize::MAX, 0)
    }

    /// The bracket depth `byte` bytes into a line that starts at depth `base`. Counting a huge line on
    /// every redraw is too slow, and an edit at or after that point cannot change the answer.
    pub fn depth_at(&self, doc_id: DocId, doc: &Document, line: usize, byte: usize, base: usize) -> usize {
        let serial = doc.buffer.serial();
        let at = (doc_id, line, byte, base);
        if let Some((known, of, depth)) = self.depth_cache.get() {
            let untouched = || doc.buffer.only_edit_since(of).is_some_and(|from| from >= doc.buffer.line_to_byte(line) + byte);
            if known == at && (of == serial || untouched()) {
                self.depth_cache.set(Some((at, serial, depth)));
                return depth;
            }
        }
        let depth = crate::ui::depth_after(doc.buffer.line(line).byte_slice(..byte), base);
        self.depth_cache.set(Some((at, serial, depth)));
        depth
    }

    /// The text of one row, at most `max_chars` of it.
    pub fn row_text(line: RopeSlice<'_>, rows: &[Row], row: usize, max_chars: usize) -> String {
        let from = rows[row].byte;
        let to = rows.get(row + 1).map_or(line.byte_len(), |r| r.byte);
        line.byte_slice(from..to).chars().take_while(|c| !matches!(c, '\n' | '\r')).take(max_chars).collect()
    }

    /// The position `by` rows below (or above) a row, stopping at the ends of the document.
    fn step(&self, vs_id: ViewSpaceId, doc_id: DocId, doc: &Document, at: (usize, usize), by: isize) -> (usize, usize) {
        let (mut line, mut row) = at;
        let last = doc.buffer.len_lines().saturating_sub(1);
        if !self.prefs.wrap && doc.buffer.folds().is_empty() {
            return (line.saturating_add_signed(by).min(last), 0);
        }
        let mut rows = self.line_rows(vs_id, doc_id, doc, line).len();
        row = row.min(rows - 1);
        for _ in 0..by.unsigned_abs() {
            if by > 0 && row + 1 < rows {
                row += 1;
            } else if by > 0 && doc.buffer.next_shown(line) <= last {
                line = doc.buffer.next_shown(line);
                row = 0;
                rows = self.line_rows(vs_id, doc_id, doc, line).len();
            } else if by < 0 && row > 0 {
                row -= 1;
            } else if by < 0 && line > 0 {
                line = doc.buffer.shown_at_or_before(line - 1);
                rows = self.all_rows(vs_id, doc_id, doc, line).len();
                row = rows - 1;
            } else {
                break;
            }
        }
        (line, row)
    }

    /// Scroll a view as little as possible so that its cursor is on screen.
    pub fn reveal_cursor(&mut self, vs_id: ViewSpaceId, doc_id: DocId) {
        let visible = self.visible_lines(vs_id);
        let Some(doc) = self.docs.get(doc_id) else { return };
        let Some(state) = self.viewspaces.get(&vs_id).and_then(|v| v.view_states.get(&doc_id)) else { return };
        let (cursor, mut top, mut col) = (state.cursor, (state.scroll_line, state.scroll_row), state.scroll_col);
        if self.prefs.wrap {
            col = 0;
            let row = wrap::row_of(&self.line_rows(vs_id, doc_id, doc, cursor.line), cursor.col);
            let at = (cursor.line, row);
            let highest = self.step(vs_id, doc_id, doc, at, -(visible as isize - 1));
            top = top.max(highest).min(at);
        } else {
            let line = doc.buffer.line(cursor.line);
            let cols = self.text_cols(vs_id, doc) - 1;
            let before: Vec<char> = line.chars().take(cursor.col).collect();
            if cursor.col < col {
                col = cursor.col.saturating_sub(MARGIN);
            } else if before[col.min(before.len())..].iter().fold(0, |x, &c| x + wrap::width(c, x)) >= cols {
                let mut room = cols.saturating_sub(MARGIN);
                col = before.len();
                while col > 0 && room >= wrap::width(before[col - 1], 0) {
                    room -= wrap::width(before[col - 1], 0);
                    col -= 1;
                }
            }
            let highest = self.step(vs_id, doc_id, doc, (cursor.line, 0), -(visible as isize - 1)).0;
            top = (doc.buffer.shown_at_or_before(top.0.max(highest).min(cursor.line)), 0);
        }
        if let Some(state) = self.viewspaces.get_mut(&vs_id).and_then(|v| v.view_states.get_mut(&doc_id)) {
            (state.scroll_line, state.scroll_row, state.scroll_col) = (top.0, top.1, col);
        }
    }

    /// Where the cursor lands after moving `by` screen rows.
    pub fn move_by_rows(&self, doc_id: DocId, cursor: Cursor, by: isize) -> Cursor {
        let vs_id = self.active_vs;
        let Some(doc) = self.docs.get(doc_id) else { return cursor };
        if !self.prefs.wrap {
            // Folded lines are not counted.
            let (mut line, last) = (cursor.line, doc.buffer.len_lines() - 1);
            for _ in 0..by.unsigned_abs() {
                line = match by > 0 {
                    true if doc.buffer.next_shown(line) <= last => doc.buffer.next_shown(line),
                    false if line > 0 => doc.buffer.shown_at_or_before(line - 1),
                    _ => break,
                };
            }
            return Cursor::new(line, cursor.col);
        }
        let rows = self.line_rows(vs_id, doc_id, doc, cursor.line);
        let row = wrap::row_of(&rows, cursor.col);
        let text = Self::row_text(doc.buffer.line(cursor.line), &rows, row, usize::MAX);
        let x = wrap::cells(&text, rows[row].indent, cursor.col - rows[row].ch);
        let to = self.step(vs_id, doc_id, doc, (cursor.line, row), by);
        if to == (cursor.line, row) {
            return cursor;
        }
        Cursor::new(to.0, self.column_in_row(vs_id, doc_id, doc, to, x))
    }

    /// The column of a row that is `x` cells from the left.
    fn column_in_row(&self, vs_id: ViewSpaceId, doc_id: DocId, doc: &Document, at: (usize, usize), x: usize) -> usize {
        let rows = self.line_rows(vs_id, doc_id, doc, at.0);
        let text = Self::row_text(doc.buffer.line(at.0), &rows, at.1, usize::MAX);
        let col = rows[at.1].ch + wrap::col_at(&text, rows[at.1].indent, x);
        // The end of a wrapped row is the start of the next one.
        rows.get(at.1 + 1).map_or(col, |next| col.min(next.ch - 1))
    }

    /// Home and End go to the edge of the screen row first, then to the edge of the line.
    pub fn row_edge(&self, doc_id: DocId, cursor: Cursor, end: bool) -> Cursor {
        let Some(doc) = self.docs.get(doc_id) else { return cursor };
        let line_len = || doc.buffer.line_len(cursor.line);
        if self.prefs.wrap {
            let rows = self.line_rows(self.active_vs, doc_id, doc, cursor.line);
            let row = wrap::row_of(&rows, cursor.col);
            let edge = if end { rows.get(row + 1).map(|next| next.ch - 1) } else { Some(rows[row].ch) };
            if let Some(edge) = edge.filter(|&e| e != cursor.col) {
                return Cursor::new(cursor.line, edge);
            }
        }
        Cursor::new(cursor.line, if end { line_len() } else { 0 })
    }

    /// Mouse wheel and touchpad: rows up and down, and cells sideways when lines do not wrap.
    pub fn scroll_view(&mut self, vs_id: ViewSpaceId, down: isize, right: isize) {
        let Some(vs) = self.viewspaces.get(&vs_id) else { return };
        let Some(doc_id) = vs.active_doc else { return };
        let Some(doc) = self.docs.get(doc_id) else { return };
        let state = vs.view_states.get(&doc_id).cloned().unwrap_or_default();
        let top = self.step(vs_id, doc_id, doc, (state.scroll_line, state.scroll_row), down);
        let mut col = if self.prefs.wrap { 0 } else { state.scroll_col.saturating_add_signed(right) };
        if right > 0 && !self.prefs.wrap {
            // Not past the longest line on screen.
            let end = (top.0 + self.visible_lines(vs_id)).min(doc.buffer.len_lines());
            let longest = (top.0..end).map(|l| doc.buffer.line(l).byte_len()).max().unwrap_or(0);
            let limit = longest.saturating_sub(self.text_cols(vs_id, doc) / 2);
            col = col.min(limit.max(state.scroll_col));
        }
        if let Some(state) = self.viewspaces.get_mut(&vs_id).map(|v| v.view_states.entry(doc_id).or_default()) {
            (state.scroll_line, state.scroll_row, state.scroll_col) = (top.0, top.1, col);
        }
        self.request_highlight(doc_id);
    }

    /// The line at the top of the view when it is scrolled to the end.
    pub fn last_top(&self, vs_id: ViewSpaceId, doc: &Document) -> usize {
        let (last, page) = (doc.buffer.len_lines() - 1, self.visible_lines(vs_id));
        let row = if self.prefs.wrap { self.all_rows(vs_id, doc.id, doc, last).len() - 1 } else { 0 };
        let (line, row) = self.step(vs_id, doc.id, doc, (last, row), -(page as isize - 1));
        // A line that is cut off at the top does not count.
        line + usize::from(row > 0)
    }

    pub fn toggle_word_wrap(&mut self) {
        self.prefs.wrap = !self.prefs.wrap;
        for vs in self.viewspaces.values_mut() {
            for state in vs.view_states.values_mut() {
                (state.scroll_row, state.scroll_col) = (0, 0);
            }
        }
        if let Some(doc_id) = self.active_doc_id() {
            self.reveal_cursor(self.active_vs, doc_id);
            self.request_highlight(doc_id);
        }
        self.save_prefs();
    }
}
