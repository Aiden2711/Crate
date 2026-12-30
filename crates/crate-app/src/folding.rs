//! Kate's code folding. A view keeps, for each folded line, the last line it hides.

use crate::App;
use crate_core::workspace::DocId;
use crate_syntax::LangId;

/// What folding commands do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    /// The node around the cursor.
    Node,
    /// The nodes inside that one.
    Contained,
    Toplevel,
    UnfoldToplevel,
}

impl App {
    pub fn fold(&mut self, doc_id: DocId, what: Fold) {
        let cur = self.active_cursor();
        let by_indent = self.doc_langs.get(&doc_id) == Some(&LangId::Python);
        let Some(doc) = self.docs.get_mut(doc_id) else { return };
        let buffer = &mut doc.buffer;
        // The innermost node that is, or starts on or above, the cursor's line.
        let around = |buffer: &crate_core::buffer::TextBuffer| {
            (0..=cur.line).rev().find_map(|l| buffer.fold_end(l, by_indent).filter(|&end| l == cur.line || end >= cur.line).map(|end| (l, end)))
        };
        match what {
            Fold::Node => {
                if let Some((line, end)) = around(buffer) {
                    if !buffer.unfold(line) {
                        buffer.fold(line, end);
                    }
                }
            }
            Fold::Contained => {
                let Some((line, end)) = around(buffer) else { return };
                let mut inside = Vec::new();
                let mut l = line + 1;
                while l <= end {
                    match buffer.fold_end(l, by_indent) {
                        Some(last) => {
                            inside.push((l, last));
                            l = last + 1;
                        }
                        None => l += 1,
                    }
                }
                let folded = inside.iter().any(|&(l, _)| buffer.folds().iter().any(|f| f.0 == l));
                buffer.unfold(line);
                for (l, last) in inside {
                    if folded {
                        buffer.unfold(l);
                    } else {
                        buffer.fold(l, last);
                    }
                }
            }
            Fold::Toplevel => {
                let mut l = 0;
                while l < buffer.len_lines() {
                    match buffer.fold_end(l, by_indent) {
                        Some(end) => {
                            buffer.fold(l, end);
                            l = end + 1;
                        }
                        None => l += 1,
                    }
                }
            }
            Fold::UnfoldToplevel => buffer.unfold_all(),
        }
        let shown = buffer.shown_at_or_before(cur.line);
        if shown != cur.line {
            let col = buffer.line_len(shown);
            self.set_active_cursor(doc_id, crate_core::buffer::Cursor::new(shown, col), false, false);
        } else {
            self.reveal_cursor(self.active_vs, doc_id);
        }
        // More of the text may be in view now than has been coloured.
        self.hl_done.remove(&doc_id);
        self.request_highlight(doc_id);
    }
}

#[cfg(test)]
mod tests {
    use super::Fold;
    use crate::{commands::Cmd, App, Message};
    use crate_core::buffer::Cursor;
    use iced::keyboard::{key::Named, Key, Modifiers};

    const TEXT: &str = "fn a() {\n    one();\n    if x {\n        two();\n    }\n}\nfn b() {\n    three();\n}";

    #[test]
    fn folding_hides_lines_moves_step_over_them_and_edits_keep_folds_in_place() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        app.doc_langs.insert(id, crate_syntax::LangId::Rust);
        let _ = app.update(Message::PasteText(Some(TEXT.into())));
        let shown = |app: &App| {
            let buffer = &app.docs.get(id).unwrap().buffer;
            (0..buffer.len_lines()).filter(|&l| !buffer.is_hidden(l)).collect::<Vec<_>>()
        };
        let at = |app: &App| (app.active_cursor().line, app.active_cursor().col);
        let key = |app: &mut App, k: Named| {
            let _ = app.update(Message::EventOccurred(iced::Event::Window(iced::window::Event::Focused)));
            let _ = app.handle_key(Key::Named(k), Modifiers::empty(), None);
        };

        // The node around the cursor, not only one starting on its line.
        app.set_active_cursor(id, Cursor::new(3, 2), false, false);
        let _ = app.update(Message::Command(Cmd::Fold(Fold::Node)));
        assert_eq!(shown(&app), [0, 1, 2, 4, 5, 6, 7, 8]);
        assert_eq!(at(&app).0, 2, "a hidden cursor goes to the fold");

        key(&mut app, Named::ArrowDown);
        assert_eq!(at(&app).0, 4);
        key(&mut app, Named::ArrowUp);
        assert_eq!(at(&app).0, 2);
        key(&mut app, Named::End);
        key(&mut app, Named::ArrowRight);
        assert_eq!(at(&app), (4, 0));
        key(&mut app, Named::ArrowLeft);
        assert_eq!(at(&app), (2, 10));

        // A line added above moves the fold with its text.
        app.set_active_cursor(id, Cursor::new(0, 8), false, false);
        key(&mut app, Named::Enter);
        assert_eq!(shown(&app), [0, 1, 2, 3, 5, 6, 7, 8, 9]);

        // Going to a hidden line opens its fold.
        app.set_active_cursor(id, Cursor::new(4, 0), true, false);
        assert_eq!(shown(&app).len(), 10);

        let _ = app.update(Message::Command(Cmd::Fold(Fold::Toplevel)));
        assert_eq!(shown(&app), [0, 6, 7, 9]);
        let _ = app.update(Message::Command(Cmd::Fold(Fold::UnfoldToplevel)));
        assert_eq!(shown(&app).len(), 10);

        app.set_active_cursor(id, Cursor::new(0, 0), false, false);
        let _ = app.update(Message::Command(Cmd::Fold(Fold::Contained)));
        assert_eq!(shown(&app), [0, 1, 2, 3, 5, 6, 7, 8, 9], "only what is inside");
    }
}

#[cfg(test)]
mod column_tests {
    use super::Fold;
    use crate::{commands::Cmd, App, Message};
    use crate_core::buffer::Cursor;
    use iced::keyboard::{key::Named, Key, Modifiers};

    #[test]
    fn moving_down_or_up_past_a_fold_keeps_the_column() {
        let (mut app, _) = App::new(true, true, Vec::new());
        app.prefs.wrap = false;
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        app.doc_langs.insert(id, crate_syntax::LangId::Rust);
        let _ = app.update(Message::PasteText(Some("fn alpha() {\n    one();\n    two();\n}\nlast".into())));
        app.set_active_cursor(id, Cursor::new(0, 3), false, false);
        let _ = app.update(Message::Command(Cmd::Fold(Fold::Node)));
        for (key, want) in [(Named::ArrowDown, (3, 1)), (Named::ArrowUp, (0, 1)), (Named::PageDown, (4, 1))] {
            let _ = app.handle_key(Key::Named(key), Modifiers::empty(), None);
            assert_eq!((app.active_cursor().line, app.active_cursor().col), want, "{key:?}");
        }
    }
}
