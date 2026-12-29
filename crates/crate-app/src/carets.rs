//! Multiple cursors, as Kate has them: the first is the view's own cursor, the others ride along.

use crate::App;
use crate_core::buffer::{Cursor, TextBuffer};
use crate_core::find::find_in_buffer;
use crate_core::workspace::DocId;
use iced::keyboard::{key::Named, Key, Modifiers};
use iced::{clipboard, Task};

/// Where a selection started, if there is one, and where the cursor is.
pub type Caret = (Option<Cursor>, Cursor);

/// The bytes a caret has chosen: none of them when it has no selection.
pub fn chosen(buffer: &TextBuffer, (anchor, cursor): Caret) -> (usize, usize) {
    let at = buffer.cursor_to_byte(cursor);
    let from = anchor.map_or(at, |a| buffer.cursor_to_byte(a));
    (from.min(at), from.max(at))
}

impl App {
    /// Every cursor of the active view, its own first.
    pub fn carets(&self, doc_id: DocId) -> Vec<Caret> {
        let state = self.viewspaces.get(&self.active_vs).and_then(|v| v.view_states.get(&doc_id));
        let (Some(state), Some(doc)) = (state, self.docs.get(doc_id)) else { return Vec::new() };
        let mut carets = vec![(state.anchor, state.cursor)];
        if state.carets_serial == doc.buffer.serial() {
            carets.extend_from_slice(&state.carets);
        }
        carets
    }

    /// Replaces all the cursors. The first becomes the view's own; cursors that meet become one.
    pub fn set_carets(&mut self, doc_id: DocId, carets: Vec<Caret>) {
        let mut kept: Vec<Caret> = Vec::with_capacity(carets.len());
        let mut seen = std::collections::HashSet::new();
        for caret in carets {
            if seen.insert((caret.1.line, caret.1.col)) {
                kept.push(caret);
            }
        }
        let Some(&(anchor, cursor)) = kept.first() else { return };
        self.set_active_cursor(doc_id, cursor, false, false);
        let Some(serial) = self.docs.get(doc_id).map(|d| d.buffer.serial()) else { return };
        if let Some(state) = self.viewspaces.get_mut(&self.active_vs).and_then(|v| v.view_states.get_mut(&doc_id)) {
            state.anchor = anchor;
            state.carets = kept.split_off(1);
            state.carets_serial = serial;
        }
    }

    /// Makes one change at every cursor. `change` says which bytes a caret replaces, and with what.
    fn edit_carets(&mut self, doc_id: DocId, change: impl Fn(&TextBuffer, usize, Caret) -> (usize, usize, String)) {
        let carets = self.carets(doc_id);
        let cur = self.active_cursor();
        let Some(doc) = self.docs.get_mut(doc_id).filter(|d| !d.buffer.read_only) else { return };
        let edits: Vec<_> = carets.iter().enumerate().map(|(i, &c)| change(&doc.buffer, i, c)).collect();
        let ends = doc.buffer.edit_many(&edits, cur);
        let after = ends.into_iter().map(|end| (None, doc.buffer.byte_to_cursor(end))).collect();
        self.set_carets(doc_id, after);
        self.request_highlight(doc_id);
        self.notify_lsp_change(doc_id);
        self.refresh_find_matches();
        self.mark_session_dirty();
    }

    /// A key pressed while there are several cursors. False leaves it to the ordinary handling.
    pub fn caret_key(&mut self, doc_id: DocId, key: &Key, modifiers: Modifiers, text: Option<&str>) -> bool {
        let carets = self.carets(doc_id);
        if carets.len() < 2 {
            return false;
        }
        let ctrl = modifiers.control() || modifiers.command();
        let shift = modifiers.shift();
        let read_only = self.docs.get(doc_id).is_some_and(|d| d.buffer.read_only);
        match key {
            Key::Named(Named::Escape) => self.set_carets(doc_id, vec![carets[0]]),
            Key::Named(name @ (Named::ArrowLeft | Named::ArrowRight)) => self.move_carets(doc_id, *name, ctrl, shift),
            Key::Named(name @ (Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End | Named::PageUp | Named::PageDown)) if !ctrl => {
                self.move_carets(doc_id, *name, false, shift);
            }
            Key::Named(side @ (Named::Backspace | Named::Delete)) if !read_only => {
                let back = *side == Named::Backspace;
                self.edit_carets(doc_id, |buffer, _, caret| {
                    let (from, to) = chosen(buffer, caret);
                    if from < to {
                        return (from, to, String::new());
                    }
                    let cur = caret.1;
                    let other = match (back, ctrl) {
                        (true, true) => buffer.cursor_to_byte(buffer.word_left(cur)),
                        (false, true) => buffer.cursor_to_byte(buffer.word_right(cur)),
                        (true, false) => buffer.floor_char_boundary(from.saturating_sub(1)),
                        (false, false) => buffer.rope().byte_slice(from..).chars().next().map_or(from, |c| from + c.len_utf8()),
                    };
                    (from.min(other), from.max(other), String::new())
                });
            }
            Key::Named(Named::Enter) if !ctrl => self.edit_carets(doc_id, |buffer, _, caret| {
                let (from, to) = chosen(buffer, caret);
                let (indent, strip) = buffer.newline_indent(buffer.byte_to_cursor(from));
                (from, to.max(from + strip), format!("\n{indent}"))
            }),
            Key::Named(Named::Tab) if !ctrl && !shift => {
                let config = self.doc_configs.get(&doc_id);
                let indent = config.map_or_else(|| "    ".to_owned(), |c| if c.replace_tabs { " ".repeat(c.indent_width) } else { "\t".to_owned() });
                self.edit_carets(doc_id, |buffer, _, caret| {
                    let (from, to) = chosen(buffer, caret);
                    (from, to, indent.clone())
                });
            }
            _ => {
                // Letters typed, AltGr's included; shortcuts are not text.
                let typed: String = text.unwrap_or_default().chars().filter(|c| !c.is_control()).collect();
                if typed.is_empty() || (ctrl && !modifiers.alt()) {
                    return false;
                }
                let over = if self.overwrite { typed.chars().count() } else { 0 };
                self.edit_carets(doc_id, |buffer, _, caret| {
                    let (from, mut to) = chosen(buffer, caret);
                    if from == to && over > 0 {
                        let cur = caret.1;
                        to = buffer.cursor_to_byte(Cursor::new(cur.line, cur.col + over)).max(from);
                    }
                    (from, to, typed.clone())
                });
            }
        }
        true
    }

    fn move_carets(&mut self, doc_id: DocId, key: Named, ctrl: bool, shift: bool) {
        let moved = self
            .carets(doc_id)
            .into_iter()
            .map(|(anchor, cur)| (shift.then(|| anchor.unwrap_or(cur)), self.moved(doc_id, cur, key, ctrl)))
            .collect();
        self.set_carets(doc_id, moved);
    }

    /// Where one of the moving keys takes a cursor.
    pub fn moved(&self, doc_id: DocId, cur: Cursor, key: Named, ctrl: bool) -> Cursor {
        let Some(doc) = self.docs.get(doc_id) else { return cur };
        let buffer = &doc.buffer;
        let page = self.visible_lines(self.active_vs) as isize;
        let to = match key {
            Named::ArrowLeft if ctrl => buffer.word_left(cur),
            Named::ArrowRight if ctrl => buffer.word_right(cur),
            Named::ArrowLeft if cur.col > 0 => Cursor::new(cur.line, cur.col - 1),
            Named::ArrowLeft if cur.line > 0 => Cursor::new(cur.line - 1, buffer.line_len(cur.line - 1)),
            Named::ArrowRight if cur.col < buffer.line_len(cur.line) => Cursor::new(cur.line, cur.col + 1),
            Named::ArrowRight if cur.line + 1 < buffer.len_lines() => Cursor::new(cur.line + 1, 0),
            Named::ArrowUp => self.move_by_rows(doc_id, cur, -1),
            Named::ArrowDown => self.move_by_rows(doc_id, cur, 1),
            Named::PageUp => self.move_by_rows(doc_id, cur, -page),
            Named::PageDown => self.move_by_rows(doc_id, cur, page),
            Named::End => self.row_edge(doc_id, cur, true),
            Named::Home => {
                let mut to = self.row_edge(doc_id, cur, false);
                // At the margin, Home goes to the first letter and back.
                if to.col == 0 {
                    let line = buffer.line_text(to.line);
                    let first = line.chars().take_while(|c| c.is_whitespace()).count();
                    if cur.col != first && first < line.chars().count() {
                        to.col = first;
                    }
                }
                to
            }
            _ => cur,
        };
        let mut to = buffer.clamp_cursor(to);
        // Folded lines are stepped over.
        if buffer.is_hidden(to.line) {
            let next = buffer.next_shown(to.line);
            to = if to > cur && next < buffer.len_lines() {
                Cursor::new(next, 0)
            } else {
                let line = buffer.shown_at_or_before(to.line);
                Cursor::new(line, buffer.line_len(line))
            };
        }
        to
    }

    /// Kate's "Add Caret above/below Cursor".
    pub fn add_caret(&mut self, doc_id: DocId, down: bool) {
        let mut carets = self.carets(doc_id);
        let lines = carets.iter().map(|c| c.1);
        let Some(edge) = (if down { lines.max() } else { lines.min() }) else { return };
        let Some(doc) = self.docs.get(doc_id) else { return };
        let line = if down { edge.line + 1 } else { edge.line.wrapping_sub(1) };
        if line < doc.buffer.len_lines() {
            carets.push((None, doc.buffer.clamp_cursor(Cursor::new(line, carets[0].1.col))));
            self.set_carets(doc_id, carets);
        }
    }

    /// Kate's "Add Cursors to Line Ends".
    pub fn carets_at_line_ends(&mut self, doc_id: DocId) {
        let lines = self.chosen_lines(doc_id);
        let Some(doc) = self.docs.get(doc_id) else { return };
        let ends = lines.map(|l| (None, Cursor::new(l, doc.buffer.line_len(l)))).collect();
        self.set_carets(doc_id, ends);
    }

    /// Kate's "Find and Select Next Occurrence", and "All Occurrences" with `all`.
    pub fn select_occurrences(&mut self, doc_id: DocId, all: bool) {
        let carets = self.carets(doc_id);
        let cur = self.active_cursor();
        let Some(doc) = self.docs.get(doc_id) else { return };
        let mut chosen_now = chosen(&doc.buffer, carets[0]);
        if chosen_now.0 == chosen_now.1 {
            let Some((from, to)) = doc.buffer.word_around(cur) else { return };
            let caret = (Some(Cursor::new(cur.line, from)), Cursor::new(cur.line, to));
            if !all {
                let mut carets = carets;
                carets[0] = caret;
                return self.set_carets(doc_id, carets);
            }
            chosen_now = chosen(&doc.buffer, caret);
        }
        let query = doc.buffer.rope().byte_slice(chosen_now.0..chosen_now.1).to_string();
        let Ok(hits) = find_in_buffer(&doc.buffer, &query, true, false) else { return };
        let taken: std::collections::HashSet<usize> = carets.iter().map(|&c| chosen(&doc.buffer, c).0).collect();
        let caret = |&(from, to): &(usize, usize)| (Some(doc.buffer.byte_to_cursor(from)), doc.buffer.byte_to_cursor(to));
        let all_carets = if all {
            hits.iter().map(caret).collect()
        } else {
            // The next one after the newest cursor, round the end of the document.
            let after = chosen_now.1;
            let next = hits.iter().filter(|h| h.0 >= after).chain(hits.iter()).find(|h| !taken.contains(&h.0));
            let Some(next) = next else { return };
            std::iter::once(caret(next)).chain(carets).collect()
        };
        self.set_carets(doc_id, all_carets);
    }

    /// Copy or Cut with several cursors: the selections, top to bottom, a line each.
    pub fn copy_carets(&mut self, doc_id: DocId, cut: bool) -> Task<crate::Message> {
        let Some(doc) = self.docs.get(doc_id) else { return Task::none() };
        let mut ranges: Vec<_> = self.carets(doc_id).into_iter().map(|c| chosen(&doc.buffer, c)).filter(|r| r.0 < r.1).collect();
        ranges.sort_unstable();
        let text: Vec<String> = ranges.iter().map(|r| doc.buffer.rope().byte_slice(r.0..r.1).to_string()).collect();
        if text.is_empty() {
            return Task::none();
        }
        if cut {
            self.edit_carets(doc_id, |buffer, _, caret| {
                let (from, to) = chosen(buffer, caret);
                (from, to, String::new())
            });
        }
        clipboard::write(text.join("\n"))
    }

    /// Paste with several cursors: a line each when the counts agree, else all of it at each.
    pub fn paste_carets(&mut self, doc_id: DocId, pasted: &str) {
        let carets = self.carets(doc_id);
        let lines: Vec<&str> = pasted.lines().collect();
        let mut order: Vec<usize> = (0..carets.len()).collect();
        order.sort_by_key(|&i| carets[i].1);
        self.edit_carets(doc_id, |buffer, i, caret| {
            let (from, to) = chosen(buffer, caret);
            let nth = order.iter().position(|&o| o == i);
            let text = nth.filter(|_| lines.len() == order.len()).map_or(pasted, |n| lines[n]);
            (from, to, text.to_owned())
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{App, Message};
    use crate_core::buffer::Cursor;
    use iced::keyboard::{key::Named, Key, Modifiers};

    fn app_with(text: &str) -> App {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let _ = app.update(Message::PasteText(Some(text.into())));
        let id = app.active_doc_id().unwrap();
        app.set_active_cursor(id, Cursor::new(0, 0), false, false);
        app
    }

    fn named(app: &mut App, key: Named, m: Modifiers) {
        let _ = app.handle_key(Key::Named(key), m, None);
    }

    fn letter(app: &mut App, c: &str, m: Modifiers) {
        let _ = app.handle_key(Key::Character(c.into()), m, Some(c.into()));
    }

    fn text(app: &App) -> String {
        app.docs.get(app.active_doc_id().unwrap()).unwrap().buffer.text()
    }

    fn at(app: &App) -> Vec<(usize, usize)> {
        app.carets(app.active_doc_id().unwrap()).iter().map(|c| (c.1.line, c.1.col)).collect()
    }

    const NONE: Modifiers = Modifiers::empty();
    const CTRL: Modifiers = Modifiers::CTRL;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;

    #[test]
    fn carets_below_type_move_and_delete_together() {
        let mut app = app_with("ab\ncd\nef");
        named(&mut app, Named::ArrowDown, CTRL | ALT);
        named(&mut app, Named::ArrowDown, CTRL | ALT);
        assert_eq!(at(&app), [(0, 0), (1, 0), (2, 0)]);
        letter(&mut app, "x", NONE);
        assert_eq!(text(&app), "xab\nxcd\nxef");
        named(&mut app, Named::End, NONE);
        letter(&mut app, "!", NONE);
        assert_eq!(text(&app), "xab!\nxcd!\nxef!");
        named(&mut app, Named::Backspace, NONE);
        named(&mut app, Named::ArrowLeft, SHIFT);
        named(&mut app, Named::Delete, NONE);
        assert_eq!(text(&app), "xa\nxc\nxe");
        letter(&mut app, "z", CTRL);
        assert_eq!(text(&app), "xab\nxcd\nxef", "one step per action, not one per cursor");
        assert_eq!(at(&app).len(), 1, "undo leaves one cursor");
    }

    #[test]
    fn escape_and_a_plain_move_leave_one_cursor_and_meeting_cursors_merge() {
        let mut app = app_with("ab\ncd");
        named(&mut app, Named::ArrowDown, CTRL | ALT);
        named(&mut app, Named::Escape, NONE);
        assert_eq!(at(&app), [(0, 0)]);
        named(&mut app, Named::ArrowDown, CTRL | ALT);
        named(&mut app, Named::ArrowUp, NONE);
        assert_eq!(at(&app), [(0, 0)], "both ended up at the start");
    }

    #[test]
    fn enter_at_line_ends_keeps_each_indentation() {
        let mut app = app_with("  a\n    b");
        letter(&mut app, "a", CTRL);
        letter(&mut app, "i", ALT | SHIFT);
        assert_eq!(at(&app), [(0, 3), (1, 5)]);
        named(&mut app, Named::Enter, NONE);
        assert_eq!(text(&app), "  a\n  \n    b\n    ");
        assert_eq!(at(&app), [(1, 2), (3, 4)]);
    }

    #[test]
    fn next_and_all_occurrences_are_selected_and_replaced() {
        let mut app = app_with("foo bar foo foo");
        letter(&mut app, "j", ALT);
        assert_eq!(app.carets(app.active_doc_id().unwrap()), [(Some(Cursor::new(0, 0)), Cursor::new(0, 3))]);
        letter(&mut app, "j", ALT);
        assert_eq!(at(&app), [(0, 11), (0, 3)], "the newest comes first");
        letter(&mut app, "x", NONE);
        assert_eq!(text(&app), "x bar x foo");

        let mut app = app_with("foo bar foo foo");
        let _ = app.handle_key(Key::Character("j".into()), CTRL | ALT | SHIFT, None);
        letter(&mut app, "q", NONE);
        assert_eq!(text(&app), "q bar q q");
    }

    #[test]
    fn alt_click_adds_and_removes_and_paste_shares_out_lines() {
        let mut app = app_with("one\ntwo");
        let (vs, id) = (app.active_vs, app.active_doc_id().unwrap());
        app.current_modifiers = ALT;
        app.press_at(vs, id, Cursor::new(1, 0));
        assert_eq!(at(&app), [(1, 0), (0, 0)]);
        app.press_at(vs, id, Cursor::new(1, 0));
        assert_eq!(at(&app), [(0, 0)], "a second Alt+click takes it away");
        app.press_at(vs, id, Cursor::new(1, 0));
        app.current_modifiers = NONE;
        let _ = app.update(Message::PasteText(Some("1-\n2-".into())));
        assert_eq!(text(&app), "1-one\n2-two");
        app.press_at(vs, id, Cursor::new(0, 0));
        assert_eq!(at(&app), [(0, 0)]);
    }
}
