//! What the menus' commands do, apart from those the window has buttons for.

use crate::menu::TOOL_VIEWS;
use crate::{i18n, ui, App, BottomTab, Dialog, LeftTab, Message};
use crate_core::buffer::{Cursor, EncodingInfo, LineEnding};
use crate_core::find::{next_match_index, prev_match_index, FindMode};
use crate_core::workspace::{DocId, SplitNode, SplitOrientation, ViewSpaceId};
use crate_syntax::LangId;
use iced::{clipboard, window, Task};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cmd {
    NewWindow,
    OpenWith,
    SaveCopy,
    Reload,
    ReloadAll,
    ExportHtml,
    Close,
    CloseOthers,
    CloseOrphaned,
    Rename,
    CopyPath,
    CopyName,
    OpenContainingFolder,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteFile,
    SwapClipboard,
    ViMode(bool),
    Overwrite,
    ReadOnly,
    /// Forwards or backwards.
    FindSelected(bool),
    NextHit(bool),
    CopyHits,
    SelectAll,
    ToggleComment,
    JoinLines,
    Uppercase,
    Lowercase,
    Capitalize,
    CleanIndent,
    IndentToSpaces,
    IndentToTabs,
    ToggleSidebars,
    HideToolViews,
    ToggleButton(&'static str),
    ShowLeft(LeftTab),
    ZoomReset,
    FullScreen,
    CycleDoc(isize),
    EditPlace(bool),
    ModifiedLine(bool),
    /// Whether to select up to it.
    MatchingBracket(bool),
    ClearBookmarks,
    CloseProject,
    RestartLsp,
    SaveSession,
    Language(LangId),
    LineEnding(LineEnding),
    ToggleBom,
    SyncTerminal,
    Problem(bool),
    Dark(bool),
    ToggleMenubar,
    ToggleToolbar,
    ToggleTabs,
    ToggleTitlePath,
    ToggleNavigation,
    Dialog(Dialog),
    Search(FindMode),
    Place(crate::panels::SearchPlace),
    CycleSplit(isize),
    /// To the view on the left or right, above or below.
    SplitBeside(i8, i8),
    /// Vertically or not.
    MoveToSplit(bool),
    ToggleOrientation,
    CloseInactive,
    SyncScroll,
    MoveSplitter(i8, i8),
}

impl From<Cmd> for Message {
    fn from(cmd: Cmd) -> Self {
        Message::Command(cmd)
    }
}

/// Runs a program without waiting for it.
fn start(program: impl AsRef<std::ffi::OsStr>, args: &[&std::ffi::OsStr]) -> std::io::Result<()> {
    crate_core::command(program).args(args).spawn().map(drop)
}

impl App {
    pub fn run(&mut self, cmd: Cmd) -> Task<Message> {
        let active = self.active_doc_id();
        let cur = self.active_cursor();
        match cmd {
            Cmd::NewWindow => {
                let started = std::env::current_exe().and_then(|exe| start(exe, &["--new".as_ref()]));
                self.report_error(started);
            }
            Cmd::OpenWith => {
                if let Some(path) = self.active_path() {
                    let started = if cfg!(windows) {
                        start("rundll32", &["shell32.dll,OpenAs_RunDLL".as_ref(), path.as_os_str()])
                    } else {
                        start("xdg-open", &[path.as_os_str()])
                    };
                    self.report_error(started);
                }
            }
            Cmd::OpenContainingFolder => {
                if let Some(path) = self.active_path() {
                    let folder = path.parent().map(PathBuf::from).unwrap_or_default();
                    self.report_error(start(if cfg!(windows) { "explorer" } else { "xdg-open" }, &[folder.as_os_str()]));
                }
            }
            Cmd::SaveCopy => {
                let Some(text) = active.and_then(|id| self.docs.get(id)).map(|d| (d.buffer.text(), d.buffer.eol, d.buffer.encoding)) else { return Task::none() };
                if let Some(path) = rfd::FileDialog::new().save_file() {
                    let mut copy = crate_core::buffer::TextBuffer::from_str(&text.0);
                    copy.set_format(text.1, text.2);
                    match copy.save_file(&path) {
                        Ok(()) => self.status(i18n::tf("Saved {}", &[&path.display()])),
                        Err(e) => self.status(i18n::tf("Save failed: {}", &[&e])),
                    }
                }
            }
            Cmd::ExportHtml => {
                let Some(id) = active else { return Task::none() };
                if let Some(path) = rfd::FileDialog::new().add_filter("HTML", &["html"]).save_file() {
                    match std::fs::write(&path, self.html(id)) {
                        Ok(()) => self.status(i18n::tf("Saved {}", &[&path.display()])),
                        Err(e) => self.status(i18n::tf("Save failed: {}", &[&e])),
                    }
                }
            }
            Cmd::Reload => {
                if let Some(id) = active {
                    self.reload(id);
                }
            }
            Cmd::ReloadAll => {
                let ids: Vec<DocId> = self.docs.docs().iter().filter(|d| d.path.is_some()).map(|d| d.id).collect();
                ids.into_iter().for_each(|id| self.reload(id));
            }
            Cmd::Close => {
                if let Some(id) = active {
                    return self.update(Message::CloseDoc(id));
                }
            }
            Cmd::CloseOthers => {
                let others = self.docs.docs().iter().map(|d| d.id).filter(|&id| Some(id) != active).collect();
                self.close_docs(others);
            }
            Cmd::CloseOrphaned => {
                let gone = self.docs.docs().iter().filter(|d| d.path.as_ref().is_some_and(|p| !p.exists())).map(|d| d.id).collect();
                self.close_docs(gone);
            }
            Cmd::Rename => {
                let (Some(id), Some(path)) = (active, self.active_path()) else { return Task::none() };
                let mut dialog = rfd::FileDialog::new();
                if let (Some(dir), Some(name)) = (path.parent(), path.file_name()) {
                    dialog = dialog.set_directory(dir).set_file_name(name.to_string_lossy());
                }
                if let Some(new) = dialog.save_file().filter(|new| *new != path) {
                    match std::fs::rename(&path, &new) {
                        Ok(()) => self.set_doc_path(id, new),
                        Err(e) => self.status(e.to_string()),
                    }
                }
            }
            Cmd::CopyPath => {
                if let Some(path) = self.active_path() {
                    return clipboard::write(path.display().to_string());
                }
            }
            Cmd::CopyName => {
                if let Some(name) = self.active_path().and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())) {
                    return clipboard::write(name);
                }
            }
            Cmd::Undo | Cmd::Redo => {
                let Some(id) = active else { return Task::none() };
                let step = |b: &mut crate_core::buffer::TextBuffer| if cmd == Cmd::Undo { b.undo(cur) } else { b.redo(cur) };
                if let Some(next) = self.docs.get_mut(id).and_then(|d| step(&mut d.buffer)) {
                    self.edited(id, next);
                    self.status(i18n::t(if cmd == Cmd::Undo { "Undo" } else { "Redo" }));
                }
            }
            Cmd::Copy | Cmd::Cut => {
                let Some(id) = active else { return Task::none() };
                let Some(doc) = self.docs.get(id) else { return Task::none() };
                let Some((start, end)) = self.active_selection_range(id) else {
                    // Without a selection, the line.
                    return if cmd == Cmd::Copy { clipboard::write(doc.buffer.line_text(cur.line)) } else { Task::none() };
                };
                let text = doc.buffer.rope().byte_slice(start..end).to_string();
                if cmd == Cmd::Copy {
                    self.status(i18n::tf("Copied {} chars", &[&text.chars().count()]));
                } else {
                    self.replace(id, start, end, "");
                }
                return clipboard::write(text);
            }
            Cmd::Paste => return clipboard::read().map(Message::PasteText),
            Cmd::PasteFile => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match std::fs::read(&path) {
                        Ok(bytes) => return self.update(Message::PasteText(Some(String::from_utf8_lossy(&bytes).into_owned()))),
                        Err(e) => self.status(i18n::tf("Open failed: {}", &[&e])),
                    }
                }
            }
            Cmd::SwapClipboard => {
                let copied = active.and_then(|id| {
                    let (start, end) = self.active_selection_range(id)?;
                    Some(self.docs.get(id)?.buffer.rope().byte_slice(start..end).to_string())
                });
                let paste = clipboard::read().map(Message::PasteText);
                return match copied {
                    Some(text) => paste.chain(clipboard::write(text)),
                    None => paste,
                };
            }
            Cmd::ViMode(on) => {
                if self.vi.enabled != on {
                    return self.update(Message::ToggleViMode);
                }
            }
            Cmd::Overwrite => self.overwrite = !self.overwrite,
            Cmd::ReadOnly => {
                if let Some(doc) = active.and_then(|id| self.docs.get_mut(id)) {
                    doc.buffer.read_only = !doc.buffer.read_only;
                }
            }
            Cmd::FindSelected(forwards) => {
                let Some(id) = active else { return Task::none() };
                let Some((start, end)) = self.active_selection_range(id).or_else(|| self.word_at(id, cur)) else { return Task::none() };
                let Some(doc) = self.docs.get(id) else { return Task::none() };
                self.find_query = doc.buffer.rope().byte_slice(start..end).to_string();
                self.find_mode = FindMode::Plain;
                self.find_again(forwards);
            }
            Cmd::NextHit(forwards) => {
                let count = self.search_results.len() as isize;
                if count > 0 {
                    let step = if forwards { 1 } else { -1 };
                    let next = self.search_at.map_or(if forwards { 0 } else { count - 1 }, |at| (at as isize + step).rem_euclid(count)) as usize;
                    self.search_at = Some(next);
                    let hit = &self.search_results[next];
                    return self.update(Message::OpenSearchHit(hit.path.clone(), hit.line, hit.col));
                }
            }
            Cmd::CopyHits => {
                let lines: Vec<&str> = self.search_results.iter().map(|h| h.line_text.as_str()).collect();
                return clipboard::write(lines.join("\n"));
            }
            Cmd::SelectAll => {
                let Some(id) = active else { return Task::none() };
                let end = self.docs.get(id).map(|d| d.buffer.byte_to_cursor(d.buffer.len_bytes())).unwrap_or_default();
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    let state = vs.view_states.entry(id).or_default();
                    (state.anchor, state.cursor) = (Some(Cursor::new(0, 0)), end);
                }
            }
            Cmd::ToggleComment => {
                if let Some(mark) = self.comment_mark() {
                    self.edit_lines(|lines| toggle_comment(lines, mark));
                }
            }
            Cmd::JoinLines => self.join_lines(),
            Cmd::Uppercase => self.change_case(|text| text.to_uppercase()),
            Cmd::Lowercase => self.change_case(|text| text.to_lowercase()),
            Cmd::Capitalize => self.change_case(capitalize),
            Cmd::CleanIndent => {
                let (tab, spaces) = active.and_then(|id| self.doc_configs.get(&id)).map_or((4, true), |c| (c.tab_width, c.replace_tabs));
                self.edit_lines(|lines| lines.iter().map(|l| reindent(l, tab, spaces)).collect());
            }
            Cmd::IndentToSpaces | Cmd::IndentToTabs => {
                let Some(id) = active else { return Task::none() };
                let tab = self.doc_configs.get(&id).map_or(4, |c| c.tab_width);
                if let Some(doc) = self.docs.get_mut(id) {
                    let old = doc.buffer.text();
                    let new: Vec<String> = old.split('\n').map(|l| reindent(l, tab, cmd == Cmd::IndentToSpaces)).collect();
                    let new = new.join("\n");
                    if new != old {
                        doc.buffer.replace_all_text(&new, old.len(), cur);
                        self.edited(id, cur);
                    }
                }
            }
            Cmd::ToggleSidebars => self.toggle_pref(|p| &mut p.show_sidebars),
            Cmd::HideToolViews => (self.left, self.bottom) = (None, None),
            Cmd::ToggleButton(name) => {
                let hidden = &mut self.prefs.hidden_buttons;
                match hidden.iter().position(|h| h == name) {
                    Some(i) => drop(hidden.remove(i)),
                    None => hidden.push(name.to_owned()),
                }
                self.save_prefs();
            }
            Cmd::ShowLeft(tab) => {
                self.left = None;
                return self.update(Message::ToggleLeft(tab));
            }
            Cmd::ZoomReset => self.font_size = crate::DEFAULT_FONT_SIZE,
            Cmd::FullScreen => {
                self.fullscreen = !self.fullscreen;
                let mode = if self.fullscreen { window::Mode::Fullscreen } else { window::Mode::Windowed };
                return window::get_latest().and_then(move |id| window::change_mode(id, mode));
            }
            Cmd::CycleDoc(step) => {
                let docs = self.docs.docs();
                if let Some(at) = docs.iter().position(|d| Some(d.id) == active) {
                    let next = (at as isize + step).rem_euclid(docs.len() as isize) as usize;
                    return self.update(Message::SelectDoc(docs[next].id));
                }
            }
            Cmd::EditPlace(forwards) => {
                let last = self.edit_places.len().saturating_sub(1);
                let at = self.edit_at.min(last);
                self.edit_at = if forwards { (at + 1).min(last) } else if self.edit_at > last { last } else { at.saturating_sub(1) };
                if let Some(&(id, place)) = self.edit_places.get(self.edit_at).filter(|p| self.docs.get(p.0).is_some()) {
                    let _ = self.update(Message::SelectDoc(id));
                    self.set_active_cursor(id, place, false, false);
                }
            }
            Cmd::ModifiedLine(forwards) => {
                let line = active.and_then(|id| Some((id, self.docs.get(id)?.buffer.marks().next(cur.line, forwards)?)));
                if let Some((id, line)) = line {
                    self.set_active_cursor(id, Cursor::new(line, 0), true, false);
                }
            }
            Cmd::MatchingBracket(select) => {
                let Some(id) = active else { return Task::none() };
                let Some(doc) = self.docs.get(id) else { return Task::none() };
                if let Some(at) = matching_bracket(&doc.buffer.text(), doc.buffer.cursor_to_byte(cur)) {
                    let to = doc.buffer.byte_to_cursor(at);
                    self.set_active_cursor(id, to, true, select);
                }
            }
            Cmd::ClearBookmarks => {
                if let Some(doc) = active.and_then(|id| self.docs.get_mut(id)) {
                    doc.bookmarks.clear();
                }
            }
            Cmd::CloseProject => self.project = None,
            Cmd::RestartLsp => {
                if self.lsp.is_some() {
                    let _ = self.update(Message::ToggleLsp);
                }
                return self.update(Message::ToggleLsp);
            }
            Cmd::SaveSession => {
                self.session_dirty_at = Some(std::time::Instant::now());
                self.flush_session_if_needed(true);
                if let Some(path) = self.autosave_session_path.clone().filter(|_| self.session_dirty_at.is_none()) {
                    self.status(i18n::tf("Saved session {}", &[&path.display()]));
                }
            }
            Cmd::Language(lang) => {
                if let Some(id) = active {
                    self.doc_langs.insert(id, lang);
                    self.hl_done.remove(&id);
                    self.maps.retain(|_, map| !map.shows(id));
                    self.request_highlight(id);
                }
            }
            Cmd::LineEnding(eol) => {
                if let Some(doc) = active.and_then(|id| self.docs.get_mut(id)) {
                    doc.buffer.set_format(eol, doc.buffer.encoding);
                }
            }
            Cmd::ToggleBom => {
                if let Some(doc) = active.and_then(|id| self.docs.get_mut(id)) {
                    let bom = doc.buffer.encoding == EncodingInfo::Utf8 { bom: true };
                    doc.buffer.set_format(doc.buffer.eol, EncodingInfo::Utf8 { bom: !bom });
                }
            }
            Cmd::SyncTerminal => {
                if let Some(dir) = self.active_path().and_then(|p| p.parent().map(PathBuf::from)) {
                    self.terminal.cwd = dir;
                    return self.update(Message::ShowBottom(BottomTab::Terminal));
                }
            }
            Cmd::Problem(forwards) => {
                let Some((id, url)) = active.and_then(|id| Some((id, self.docs.get(id)?.url.clone()?))) else { return Task::none() };
                let mut lines: Vec<usize> = self.lsp_diagnostics.get(&url).into_iter().flatten().map(|d| d.line).collect();
                lines.sort_unstable();
                let next = if forwards {
                    lines.iter().find(|&&l| l > cur.line).or(lines.first())
                } else {
                    lines.iter().rev().find(|&&l| l < cur.line).or(lines.last())
                };
                if let Some(&line) = next {
                    self.set_active_cursor(id, Cursor::new(line, 0), true, false);
                }
            }
            Cmd::Dark(dark) => {
                if self.palette.is_dark != dark {
                    return self.update(Message::ToggleTheme);
                }
            }
            Cmd::ToggleMenubar => self.toggle_pref(|p| &mut p.show_menubar),
            Cmd::ToggleToolbar => self.toggle_pref(|p| &mut p.show_toolbar),
            Cmd::ToggleTabs => self.toggle_pref(|p| &mut p.show_tabs),
            Cmd::ToggleTitlePath => self.toggle_pref(|p| &mut p.title_path),
            Cmd::ToggleNavigation => self.toggle_pref(|p| &mut p.show_path),
            Cmd::Dialog(dialog) => self.dialog = Some(dialog),
            Cmd::Place(place) => self.search_place = place,
            Cmd::Search(mode) => {
                self.find_mode = mode;
                self.refresh_find_matches();
            }
            Cmd::CycleSplit(step) => {
                let mut views = Vec::new();
                self.split_root.leaves(&mut views);
                if let Some(at) = views.iter().position(|&v| v == self.active_vs) {
                    self.active_vs = views[(at as isize + step).rem_euclid(views.len() as isize) as usize];
                }
            }
            Cmd::SplitBeside(x, y) => {
                if let Some(next) = self.view_beside(x, y) {
                    self.active_vs = next;
                }
            }
            Cmd::MoveToSplit(vertical) => {
                let from = self.active_vs;
                let _ = self.update(if vertical { Message::SplitVertical } else { Message::SplitHorizontal });
                if let (Some(id), Some(vs)) = (active, self.viewspaces.get_mut(&from)) {
                    vs.close_doc(id);
                }
            }
            Cmd::ToggleOrientation => {
                if let Some((orientation, ..)) = self.split_root.parent_of(self.active_vs) {
                    *orientation = match orientation {
                        SplitOrientation::Vertical => SplitOrientation::Horizontal,
                        SplitOrientation::Horizontal => SplitOrientation::Vertical,
                    };
                }
            }
            Cmd::CloseInactive => {
                let keep = self.active_vs;
                self.split_root = SplitNode::Leaf(keep);
                self.viewspaces.retain(|&id, _| id == keep);
            }
            Cmd::SyncScroll => self.sync_scroll = !self.sync_scroll,
            Cmd::MoveSplitter(x, y) => {
                if let Some((orientation, ratio, _)) = self.split_root.parent_of(self.active_vs) {
                    let step = if *orientation == SplitOrientation::Vertical { x } else { y };
                    *ratio = (*ratio + 0.05 * f32::from(step)).clamp(0.1, 0.9);
                }
            }
        }
        Task::none()
    }

    fn report_error(&mut self, result: std::io::Result<()>) {
        if let Err(e) = result {
            self.status(e.to_string());
        }
    }

    fn active_path(&self) -> Option<PathBuf> {
        self.docs.get(self.active_doc_id()?)?.path.clone()
    }

    fn toggle_pref(&mut self, which: fn(&mut crate::prefs::Prefs) -> &mut bool) {
        let flag = which(&mut self.prefs);
        *flag = !*flag;
        self.save_prefs();
    }

    pub fn shows_button(&self, name: &str) -> bool {
        debug_assert!(TOOL_VIEWS.iter().any(|(n, _)| *n == name), "{name}");
        !self.prefs.hidden_buttons.iter().any(|h| h == name)
    }

    /// After a change to a document's text: moves the cursor and brings everything else up to date.
    fn edited(&mut self, id: DocId, cursor: Cursor) {
        self.set_active_cursor(id, cursor, false, false);
        self.request_highlight(id);
        self.notify_lsp_change(id);
        self.refresh_find_matches();
        self.mark_session_dirty();
    }

    /// Puts text in place of a range and the cursor behind it.
    fn replace(&mut self, id: DocId, start: usize, end: usize, text: &str) {
        let cur = self.active_cursor();
        let Some(doc) = self.docs.get_mut(id).filter(|d| !d.buffer.read_only) else { return };
        let end = doc.buffer.replace_range(start, end, text, cur);
        let next = doc.buffer.byte_to_cursor(end);
        self.edited(id, next);
    }

    fn reload(&mut self, id: DocId) {
        let cur = self.active_cursor();
        let Some(doc) = self.docs.get_mut(id) else { return };
        let Some(path) = doc.path.clone() else { return };
        if let Err(e) = doc.buffer.reload(&path, cur) {
            self.status(i18n::tf("Open failed: {}", &[&e]));
        } else if self.active_doc_id() == Some(id) {
            self.edited(id, cur);
        }
    }

    /// Closes documents, except those with unsaved changes.
    fn close_docs(&mut self, ids: Vec<DocId>) {
        let (keep, close): (Vec<DocId>, Vec<DocId>) = ids.into_iter().partition(|&id| self.docs.get(id).is_some_and(|d| d.buffer.modified));
        for id in close {
            for vs in self.viewspaces.values_mut() {
                vs.close_doc(id);
            }
            let _ = self.update(Message::CloseDoc(id));
        }
        if !keep.is_empty() {
            self.status(i18n::tf("{} document(s) with unsaved changes were kept open", &[&keep.len()]));
        }
    }

    /// Finds the query again, whether or not the Find bar is open.
    pub fn find_again(&mut self, forwards: bool) {
        let Some(id) = self.active_doc_id() else { return };
        self.search_document();
        let Some(doc) = self.docs.get(id) else { return };
        let at = doc.buffer.cursor_to_byte(self.active_cursor());
        let found = if forwards { next_match_index(&self.find_matches, at + 1) } else { prev_match_index(&self.find_matches, at) };
        if let Some(index) = found {
            self.find_active_idx = Some(index);
            let to = doc.buffer.byte_to_cursor(self.find_matches[index].0);
            self.set_active_cursor(id, to, true, false);
        }
    }

    /// The bytes of the word a cursor is in or beside.
    fn word_at(&self, id: DocId, cursor: Cursor) -> Option<(usize, usize)> {
        let doc = self.docs.get(id)?;
        let line: Vec<char> = doc.buffer.line_text(cursor.line).chars().collect();
        let is_word = |i: usize| line.get(i).is_some_and(|c| c.is_alphanumeric() || *c == '_');
        let mut start = cursor.col.min(line.len());
        let mut end = start;
        while start > 0 && is_word(start - 1) {
            start -= 1;
        }
        while is_word(end) {
            end += 1;
        }
        let byte = |col| doc.buffer.cursor_to_byte(Cursor::new(cursor.line, col));
        (start < end).then(|| (byte(start), byte(end)))
    }

    /// Changes the selected text, or without a selection the letter after the cursor (for Capitalize, its word).
    fn change_case(&mut self, change: fn(&str) -> String) {
        let Some(id) = self.active_doc_id() else { return };
        let cur = self.active_cursor();
        let selected = self.active_selection_range(id);
        let Some(doc) = self.docs.get(id) else { return };
        let letter = || {
            let from = doc.buffer.cursor_to_byte(cur);
            let to = doc.buffer.cursor_to_byte(Cursor::new(cur.line, cur.col + 1));
            (from < to).then_some((from, to))
        };
        let word = if change("ab") == "Ab" { self.word_at(id, cur) } else { None };
        let Some((start, end)) = selected.or(word).or_else(letter) else { return };
        let new = change(&doc.buffer.rope().byte_slice(start..end).to_string());
        let anchor = self.viewspaces.get(&self.active_vs).and_then(|v| v.view_states.get(&id)).and_then(|s| s.anchor);
        self.replace(id, start, end, &new);
        if selected.is_some() {
            if let Some(state) = self.viewspaces.get_mut(&self.active_vs).and_then(|v| v.view_states.get_mut(&id)) {
                (state.anchor, state.cursor) = (anchor, cur);
            }
        }
    }

    /// The selected lines, or the one the cursor is in.
    fn chosen_lines(&self, id: DocId) -> std::ops::RangeInclusive<usize> {
        let cur = self.active_cursor();
        let Some((doc, (start, end))) = self.docs.get(id).zip(self.active_selection_range(id)) else { return cur.line..=cur.line };
        let (first, last) = (doc.buffer.byte_to_cursor(start), doc.buffer.byte_to_cursor(end));
        // A selection up to the start of a line does not take that line in.
        first.line..=if last.col == 0 && last.line > first.line { last.line - 1 } else { last.line }
    }

    fn edit_lines(&mut self, change: impl FnOnce(&[String]) -> Vec<String>) {
        let Some(id) = self.active_doc_id() else { return };
        let lines = self.chosen_lines(id);
        let cur = self.active_cursor();
        let selected = self.active_selection_range(id).is_some();
        let Some(doc) = self.docs.get_mut(id).filter(|d| !d.buffer.read_only) else { return };
        let old: Vec<String> = lines.clone().map(|l| doc.buffer.line_text(l)).collect();
        let new = change(&old);
        if new == old {
            return;
        }
        let start = doc.buffer.line_to_byte(*lines.start());
        doc.buffer.replace_range(start, start + old.join("\n").len(), &new.join("\n"), cur);
        // The cursor stays at the same letter of its line.
        let at = cur.line.checked_sub(*lines.start()).filter(|&i| i < old.len());
        let col = at.map_or(cur.col, |i| (cur.col + new[i].chars().count()).saturating_sub(old[i].chars().count()));
        self.edited(id, Cursor::new(cur.line, col));
        // As in Kate, selected lines stay selected, so the change can be repeated or taken back.
        if selected {
            let last = new.last().map_or(0, |l| l.chars().count());
            if let Some(state) = self.viewspaces.get_mut(&self.active_vs).and_then(|v| v.view_states.get_mut(&id)) {
                (state.anchor, state.cursor) = (Some(Cursor::new(*lines.start(), 0)), Cursor::new(*lines.end(), last));
            }
        }
    }

    fn join_lines(&mut self) {
        let Some(id) = self.active_doc_id() else { return };
        let lines = self.chosen_lines(id);
        let Some(doc) = self.docs.get(id) else { return };
        let last = (*lines.end()).max(lines.start() + 1);
        if last >= doc.buffer.len_lines() {
            return;
        }
        let texts: Vec<String> = (*lines.start()..=last).map(|l| doc.buffer.line_text(l)).collect();
        let start = doc.buffer.line_to_byte(*lines.start());
        let mut joined = texts[0].trim_end().to_owned();
        for text in &texts[1..] {
            joined.push(' ');
            joined.push_str(text.trim());
        }
        self.replace(id, start, start + texts.join("\n").len(), &joined);
    }

    /// What starts a comment in the active document's language.
    pub fn comment_mark(&self) -> Option<&'static str> {
        match self.doc_langs.get(&self.active_doc_id()?)? {
            LangId::Python | LangId::Toml => Some("#"),
            LangId::PlainText | LangId::Json | LangId::Markdown => None,
            _ => Some("//"),
        }
    }

    /// The nearest view to one side of the active one.
    fn view_beside(&self, x: i8, y: i8) -> Option<ViewSpaceId> {
        let here = self.view_rect(self.active_vs);
        let distance = |id: ViewSpaceId| {
            let there = self.view_rect(id);
            let (dx, dy) = (there.center_x() - here.center_x(), there.center_y() - here.center_y());
            let (along, aside) = if x != 0 { (dx * f32::from(x), dy) } else { (dy * f32::from(y), dx) };
            (along > 1.0).then_some((along + aside.abs(), id))
        };
        self.viewspaces.keys().filter_map(|&id| distance(id)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, id)| id)
    }

    /// The document as a web page in the colours it has here.
    fn html(&mut self, id: DocId) -> String {
        let Some(doc) = self.docs.get(id) else { return String::new() };
        let lang = self.doc_langs.get(&id).copied().unwrap_or(LangId::PlainText);
        let spans = self.syntax.highlight(id, lang, doc.buffer.rope(), 0..doc.buffer.len_bytes());
        let text = doc.buffer.text();
        let color = |c: iced::Color| {
            let [r, g, b, _] = c.into_rgba8();
            format!("#{r:02x}{g:02x}{b:02x}")
        };
        let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut out = format!(
            "<!DOCTYPE html>\n<html><head><meta charset=\"UTF-8\"><title>{}</title></head>\n<body style=\"background-color:{}\"><pre style=\"color:{}\">",
            escape(&ui::doc_title(doc)),
            color(self.palette.editor_bg),
            color(self.palette.editor_fg)
        );
        let mut at = 0;
        for span in spans.iter().filter(|s| s.end_byte <= text.len()) {
            let start = span.start_byte.max(at);
            if start >= span.end_byte {
                continue;
            }
            out.push_str(&escape(&text[at..start]));
            let (ink, bold, _) = self.palette.code_style(span.kind);
            let weight = if bold { ";font-weight:bold" } else { "" };
            out.push_str(&format!("<span style=\"color:{}{weight}\">{}</span>", color(ink), escape(&text[start..span.end_byte])));
            at = span.end_byte;
        }
        out.push_str(&escape(&text[at..]));
        out.push_str("</pre></body></html>\n");
        out
    }
}

fn capitalize(text: &str) -> String {
    let mut inside = false;
    text.chars()
        .flat_map(|c| {
            let first = c.is_alphanumeric() && !inside;
            inside = c.is_alphanumeric() || (inside && c == '\'');
            if first { c.to_uppercase().collect::<Vec<_>>() } else { c.to_lowercase().collect() }
        })
        .collect()
}

/// Rewrites a line's leading white space.
fn reindent(line: &str, tab: usize, spaces: bool) -> String {
    let text = line.trim_start_matches([' ', '\t']);
    let width = line[..line.len() - text.len()].chars().fold(0, |x, c| if c == '\t' { x + tab - x % tab } else { x + 1 });
    let indent = if spaces { " ".repeat(width) } else { "\t".repeat(width / tab) + &" ".repeat(width % tab) };
    indent + text
}

fn toggle_comment(lines: &[String], mark: &str) -> Vec<String> {
    let is_blank = |l: &str| l.trim().is_empty();
    let commented = |l: &str| l.trim_start().starts_with(mark);
    if lines.iter().any(|l| !is_blank(l)) && lines.iter().all(|l| is_blank(l) || commented(l)) {
        let strip = |l: &String| match l.split_once(mark) {
            Some((indent, rest)) => format!("{indent}{}", rest.strip_prefix(' ').unwrap_or(rest)),
            None => l.clone(),
        };
        return lines.iter().map(strip).collect();
    }
    let indent = lines.iter().filter(|l| !is_blank(l)).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    let add = |l: &String| if is_blank(l) && lines.len() > 1 { l.clone() } else { format!("{}{mark} {}", &l[..indent], &l[indent..]) };
    lines.iter().map(add).collect()
}

/// The bracket that belongs to the one after or before a position.
fn matching_bracket(text: &str, at: usize) -> Option<usize> {
    const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
    let before = text[..at].char_indices().next_back();
    let after = text[at..].chars().next().map(|c| (at, c));
    [after, before].into_iter().flatten().find_map(|(from, bracket)| {
        let mut depth = 0usize;
        let mut count = |c: char, up: char, down: char| {
            if c == up {
                depth += 1;
            } else if c == down {
                depth -= 1;
            }
            depth == 0
        };
        if let Some(&(open, close)) = PAIRS.iter().find(|p| p.0 == bracket) {
            text[from..].char_indices().find(|&(_, c)| count(c, open, close)).map(|(i, _)| from + i)
        } else if let Some(&(open, close)) = PAIRS.iter().find(|p| p.1 == bracket) {
            text[..from + 1].char_indices().rev().find(|&(_, c)| count(c, close, open)).map(|(i, _)| i)
        } else {
            None
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_go_on_and_off() {
        let lines = ["    a", "", "  b"].map(String::from);
        let on = toggle_comment(&lines, "//");
        assert_eq!(on, ["  //   a", "", "  // b"]);
        assert_eq!(toggle_comment(&on, "//"), lines);
    }

    #[test]
    fn indentation_changes_its_characters_not_its_width() {
        assert_eq!(reindent("\t  x\ty", 4, true), "      x\ty");
        assert_eq!(reindent("      x", 4, false), "\t  x");
        assert_eq!(reindent("  \tx", 4, true), "    x");
    }

    #[test]
    fn brackets_find_their_partner() {
        let text = "a(b[c]{(d)})é";
        assert_eq!(matching_bracket(text, 1), Some(11));
        assert_eq!(matching_bracket(text, 12), Some(1));
        assert_eq!(matching_bracket(text, 3), Some(5));
        assert_eq!(matching_bracket(text, 9), Some(7));
        assert_eq!(matching_bracket(text, 0), None);
    }

    #[test]
    fn words_are_capitalized() {
        assert_eq!(capitalize("it's a fINE day"), "It's A Fine Day");
    }
}
