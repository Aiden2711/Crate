//! Kate's word completion: a list of the document's words under the cursor, and Reuse Word.

use crate::App;
use crate_core::buffer::Cursor;
use crate_core::workspace::DocId;
use iced::keyboard::{key::Named, Key, Modifiers};

/// Letters typed before the list appears by itself, as in Kate.
const AFTER: usize = 3;
const MOST: usize = 200;

pub struct Completion {
    pub words: Vec<String>,
    pub selected: usize,
    /// Where the word being finished starts.
    pub from: Cursor,
    /// The list holds only while the text and cursor are as they were.
    pub doc: DocId,
    pub serial: u64,
    pub cursor: Cursor,
}

/// The last Reuse Word, so that the next one goes further.
pub struct Reuse {
    words: Vec<String>,
    next: usize,
    doc: DocId,
    serial: u64,
    cursor: Cursor,
}

impl App {
    /// The word the cursor ends, and where it starts.
    fn word_before(&self) -> Option<(DocId, Cursor, String)> {
        let doc = self.docs.get(self.active_doc_id()?)?;
        let cur = self.active_cursor();
        let before: Vec<char> = doc.buffer.line(cur.line).chars().take(cur.col).collect();
        let typed = before.iter().rev().take_while(|c| c.is_alphanumeric() || **c == '_').count();
        let word = before[before.len() - typed..].iter().collect();
        Some((doc.id, Cursor::new(cur.line, cur.col - typed), word))
    }

    /// The list, if it still belongs to what is on screen.
    pub fn completing(&self) -> Option<&Completion> {
        self.completion.as_ref().filter(|c| {
            self.active_doc_id() == Some(c.doc) && self.active_cursor() == c.cursor && self.docs.get(c.doc).is_some_and(|d| d.buffer.serial() == c.serial)
        })
    }

    /// Fills the list for the word at the cursor. `asked` for it, any length will do.
    fn complete(&mut self, asked: bool) {
        self.completion = None;
        let Some((id, from, prefix)) = self.word_before() else { return };
        if (!asked && prefix.chars().count() < AFTER) || self.carets(id).len() > 1 {
            return;
        }
        let Some(doc) = self.docs.get(id).filter(|d| !d.buffer.read_only) else { return };
        let cur = self.active_cursor();
        let mut words = doc.buffer.words_like(&prefix, cur, false);
        words.extend(doc.buffer.words_like(&prefix, cur, true));
        // Unasked, two letter words are not worth a list.
        words.retain(|w| asked || w.chars().count() > AFTER);
        words.sort_by_cached_key(|w| (w.to_lowercase(), w.clone()));
        words.dedup();
        words.truncate(MOST);
        if !words.is_empty() {
            self.completion = Some(Completion { words, selected: 0, from, doc: id, serial: doc.buffer.serial(), cursor: cur });
        }
    }

    /// Puts `word` where the part of it from `from` to the cursor is.
    fn finish_word(&mut self, doc_id: DocId, from: Cursor, word: &str) {
        let cur = self.active_cursor();
        let Some(doc) = self.docs.get_mut(doc_id) else { return };
        let (start, end) = (doc.buffer.cursor_to_byte(from), doc.buffer.cursor_to_byte(cur));
        let ends = doc.buffer.edit_many(&[(start, end, word.to_owned())], cur);
        let after = doc.buffer.byte_to_cursor(ends[0]);
        self.set_active_cursor(doc_id, after, false, false);
        self.request_highlight(doc_id);
        self.notify_lsp_change(doc_id);
        self.refresh_find_matches();
        self.mark_session_dirty();
    }

    pub fn pick_completion(&mut self, index: usize) {
        let Some(chosen) = self.completing().and_then(|c| Some((c.doc, c.from, c.words.get(index)?.clone()))) else { return };
        self.completion = None;
        self.finish_word(chosen.0, chosen.1, &chosen.2);
    }

    /// Keys the open list takes for itself, and Ctrl+Space which asks for it.
    pub fn completion_key(&mut self, key: &Key, modifiers: Modifiers) -> bool {
        if modifiers.control() && matches!(key, Key::Named(Named::Space)) {
            self.complete(true);
            return true;
        }
        if modifiers.control() || modifiers.alt() || self.completing().is_none() {
            return false;
        }
        let Some(list) = self.completion.as_mut() else { return false };
        let count = list.words.len();
        match key {
            Key::Named(Named::ArrowDown) => list.selected = (list.selected + 1) % count,
            Key::Named(Named::ArrowUp) => list.selected = (list.selected + count - 1) % count,
            Key::Named(Named::Enter | Named::Tab) => {
                let selected = list.selected;
                self.pick_completion(selected);
            }
            Key::Named(Named::Escape) => self.completion = None,
            _ => return false,
        }
        true
    }

    /// After any other key: typing opens or narrows the list, everything else closes it.
    pub fn completion_after(&mut self, key: &Key, modifiers: Modifiers, typed: Option<&str>) {
        let was_open = self.completion.take().is_some();
        if self.find_open || self.quick_open_open || self.vi.enabled {
            return;
        }
        let letter = typed.and_then(|t| t.chars().next()).is_some_and(|c| c.is_alphanumeric() || c == '_');
        // AltGr letters arrive as Ctrl+Alt; other chords are commands.
        let chord = modifiers.control() != modifiers.alt();
        if (letter && !chord) || (was_open && matches!(key, Key::Named(Named::Backspace))) {
            self.complete(false);
        }
    }

    /// Kate's "Reuse Word Above" and "Below": each further one takes the next word out.
    pub fn reuse_word(&mut self, below: bool) {
        let cur = self.active_cursor();
        let going_on = self.reuse.take().filter(|r| {
            self.active_doc_id() == Some(r.doc) && cur == r.cursor && self.docs.get(r.doc).is_some_and(|d| d.buffer.serial() == r.serial)
        });
        let mut reuse = match going_on {
            Some(reuse) => reuse,
            None => {
                let Some((doc, _, prefix)) = self.word_before().filter(|w| !w.2.is_empty()) else { return };
                let Some(words) = self.docs.get(doc).map(|d| d.buffer.words_like(&prefix, cur, below)) else { return };
                Reuse { words, next: 0, doc, serial: 0, cursor: cur }
            }
        };
        if reuse.words.is_empty() {
            return;
        }
        let Some((doc, from, _)) = self.word_before() else { return };
        let word = reuse.words[reuse.next % reuse.words.len()].clone();
        reuse.next += 1;
        self.finish_word(doc, from, &word);
        let Some(serial) = self.docs.get(doc).map(|d| d.buffer.serial()) else { return };
        (reuse.serial, reuse.cursor) = (serial, self.active_cursor());
        self.reuse = Some(reuse);
    }
}

#[cfg(test)]
mod tests {
    use crate::{commands::Cmd, App, Message};
    use crate_core::buffer::Cursor;
    use iced::keyboard::{key::Named, Key, Modifiers};

    fn app_with(text: &str) -> App {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let _ = app.update(Message::PasteText(Some(text.into())));
        app
    }

    fn typed(app: &mut App, s: &str) {
        for c in s.chars() {
            let c = c.to_string();
            let _ = app.handle_key(Key::Character(c.as_str().into()), Modifiers::empty(), Some(c.clone()));
        }
    }

    fn named(app: &mut App, key: Named) {
        let _ = app.handle_key(Key::Named(key), Modifiers::empty(), None);
    }

    fn last_line(app: &App) -> String {
        let buffer = &app.docs.get(app.active_doc_id().unwrap()).unwrap().buffer;
        buffer.line_text(buffer.len_lines() - 1)
    }

    fn offered(app: &App) -> Vec<String> {
        app.completion.as_ref().map_or_else(Vec::new, |c| c.words.clone())
    }

    #[test]
    fn three_letters_offer_words_and_enter_takes_the_chosen_one() {
        let mut app = app_with("banana bandana band\n");
        typed(&mut app, "ba");
        assert!(app.completion.is_none(), "too short to guess");
        typed(&mut app, "n");
        assert_eq!(offered(&app), ["banana", "band", "bandana"]);
        named(&mut app, Named::ArrowDown);
        named(&mut app, Named::Enter);
        assert_eq!(last_line(&app), "band");
        assert!(app.completion.is_none());
    }

    #[test]
    fn escape_other_keys_and_moving_away_close_the_list() {
        let mut app = app_with("banana\n");
        typed(&mut app, "ban");
        named(&mut app, Named::Escape);
        assert!(app.completion.is_none());
        typed(&mut app, "a");
        assert_eq!(offered(&app), ["banana"]);
        typed(&mut app, " ");
        assert!(app.completion.is_none());
        typed(&mut app, "ban");
        named(&mut app, Named::Home);
        assert!(app.completion.is_none());
        let id = app.active_doc_id().unwrap();
        app.set_active_cursor(id, Cursor::new(1, 0), false, false);
        let _ = app.handle_key(Key::Named(Named::Space), Modifiers::CTRL, None);
        assert!(!offered(&app).is_empty(), "Ctrl+Space asks for it anywhere");
    }

    #[test]
    fn reuse_word_above_walks_outwards() {
        let mut app = app_with("alpha\nalmond\nal");
        let _ = app.update(Message::Command(Cmd::ReuseWord(false)));
        assert_eq!(last_line(&app), "almond");
        let _ = app.update(Message::Command(Cmd::ReuseWord(false)));
        assert_eq!(last_line(&app), "alpha");
        let _ = app.update(Message::Command(Cmd::ReuseWord(false)));
        assert_eq!(last_line(&app), "almond", "round again");
        let _ = app.handle_key(Key::Character("8".into()), Modifiers::CTRL, None);
        assert_eq!(last_line(&app), "alpha", "Ctrl+8 is the same command");
    }
}

#[cfg(test)]
mod language_server_tests {
    use crate::{App, Message};

    #[test]
    fn every_change_is_passed_on_to_the_language_server() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        app.lsp_ready = true;
        for text in ["a", "b"] {
            let _ = app.update(Message::PasteText(Some(text.into())));
            assert_eq!(app.lsp_sent.get(&id).copied(), app.docs.get(id).map(|d| d.buffer.serial()));
        }
    }
}
