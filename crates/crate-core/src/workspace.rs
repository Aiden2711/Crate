use crate::buffer::{Cursor, TextBuffer};
use crate::urlinfo::normalize_url;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

pub type DocId = u64;
pub type ViewSpaceId = u64;

/// A single open document owned by `DocManager` (shared across 1..N views).
pub struct Document {
    pub id: DocId,
    pub url: Option<String>,
    pub path: Option<PathBuf>,
    pub title: String,
    pub buffer: TextBuffer,
    pub bookmarks: BTreeSet<usize>,
    pub pinned: bool,
    pub session_config_id: usize,
}

impl Document {
    pub fn untitled(id: DocId, number: usize) -> Self {
        Self {
            id,
            url: None,
            path: None,
            title: format!("Untitled ({number})"),
            buffer: TextBuffer::new(),
            bookmarks: BTreeSet::new(),
            pinned: false,
            session_config_id: id as usize,
        }
    }

    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if !self.bookmarks.remove(&line) {
            self.bookmarks.insert(line);
            true
        } else {
            false
        }
    }
}

/// Manages open documents, normalized-URL dedup, and recently-closed stack
/// (modeled directly on `kate_doc_manager_tests.cpp`).
pub struct DocManager {
    next_id: DocId,
    untitled_seq: usize,
    docs: Vec<Document>,
    recently_closed: Vec<String>,
    max_recent_closed: usize,
}

impl Default for DocManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DocManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            untitled_seq: 1,
            docs: Vec::new(),
            recently_closed: Vec::new(),
            max_recent_closed: 32,
        }
    }

    pub fn create_untitled(&mut self) -> DocId {
        let id = self.next_id;
        self.next_id += 1;
        let num = self.untitled_seq;
        self.untitled_seq += 1;
        self.docs.push(Document::untitled(id, num));
        id
    }

    pub fn open_path(&mut self, path: PathBuf) -> std::io::Result<DocId> {
        let url_str = crate::urlinfo::UrlInfo::parse(&path.to_string_lossy()).url;
        let norm = normalize_url(&url_str);
        if let Some(existing) = self.find_by_normalized_url(&norm) {
            return Ok(existing);
        }
        let buffer = TextBuffer::load_file(&path)?;
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let id = self.next_id;
        self.next_id += 1;
        self.docs.push(Document {
            id,
            url: Some(norm),
            path: Some(path),
            title,
            buffer,
            bookmarks: BTreeSet::new(),
            pinned: false,
            session_config_id: id as usize,
        });
        Ok(id)
    }

    /// Open a new empty buffer backed by a not-yet-existing path (e.g. `crate new.rs:10`).
    pub fn open_new_at_path(&mut self, path: PathBuf) -> DocId {
        let url_str = crate::urlinfo::UrlInfo::parse(&path.to_string_lossy()).url;
        let norm = normalize_url(&url_str);
        if let Some(existing) = self.find_by_normalized_url(&norm) {
            return existing;
        }
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_owned();
        let id = self.next_id;
        self.next_id += 1;
        self.docs.push(Document {
            id,
            url: Some(norm),
            path: Some(path),
            title,
            buffer: TextBuffer::new(),
            bookmarks: BTreeSet::new(),
            pinned: false,
            session_config_id: id as usize,
        });
        id
    }

    pub fn open_text(&mut self, title: String, text: &str) -> DocId {
        let id = self.next_id;
        self.next_id += 1;
        self.docs.push(Document {
            id,
            url: None,
            path: None,
            title,
            buffer: TextBuffer::from_str(text),
            bookmarks: BTreeSet::new(),
            pinned: false,
            session_config_id: id as usize,
        });
        id
    }

    pub fn find_by_normalized_url(&self, norm_url: &str) -> Option<DocId> {
        self.docs
            .iter()
            .find(|d| d.url.as_deref() == Some(norm_url))
            .map(|d| d.id)
    }

    pub fn get(&self, id: DocId) -> Option<&Document> {
        self.docs.iter().find(|d| d.id == id)
    }

    pub fn get_mut(&mut self, id: DocId) -> Option<&mut Document> {
        self.docs.iter_mut().find(|d| d.id == id)
    }

    pub fn docs(&self) -> &[Document] {
        &self.docs
    }

    pub fn close(&mut self, id: DocId) -> Option<Document> {
        let idx = self.docs.iter().position(|d| d.id == id)?;
        let doc = self.docs.remove(idx);
        // Match kate_doc_manager_tests: untitled docs are excluded from recently closed stack.
        if let Some(url) = &doc.url {
            self.recently_closed.retain(|u| u != url);
            self.recently_closed.push(url.clone());
            if self.recently_closed.len() > self.max_recent_closed {
                self.recently_closed.remove(0);
            }
        }
        Some(doc)
    }

    pub fn pop_recently_closed(&mut self) -> Option<String> {
        self.recently_closed.pop()
    }

    pub fn recently_closed(&self) -> &[String] {
        &self.recently_closed
    }
}

/// Per-view state for a document inside a `ViewSpace`.
#[derive(Debug, Clone, Default)]
pub struct DocViewState {
    pub cursor: Cursor,
    pub anchor: Option<Cursor>,
    pub scroll_line: usize,
    /// Screen row of `scroll_line` at the top, when lines wrap.
    pub scroll_row: usize,
    /// Characters scrolled off to the left, when lines do not wrap.
    pub scroll_col: usize,
    /// Further cursors, each with where its selection started. They hold only for the text they
    /// were placed in, the one `carets_serial` counts.
    pub carets: Vec<(Option<Cursor>, Cursor)>,
    pub carets_serial: u64,
}

/// Location history entry (matching Kate's `location_history_test.cpp`: max 50 entries).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationEntry {
    pub doc_id: DocId,
    pub cursor: Cursor,
    pub has_url: bool,
}

#[derive(Debug, Clone, Default)]
pub struct LocationHistory {
    entries: Vec<LocationEntry>,
    current: usize, // index of active entry when non-empty
}

impl LocationHistory {
    pub const MAX_ENTRIES: usize = 50;

    /// Record a cursor jump; ignores tiny vertical moves within `viewport_lines`.
    pub fn record(
        &mut self,
        doc_id: DocId,
        cursor: Cursor,
        has_url: bool,
        viewport_lines: usize,
        external: bool,
    ) {
        if external {
            return;
        }
        if let Some(last) = self.entries.get(self.current) {
            if last.doc_id == doc_id {
                if last.cursor.line == cursor.line {
                    // Same line: update column in place (matches Kate contract)
                    if let Some(cur) = self.entries.get_mut(self.current) {
                        cur.cursor.col = cursor.col;
                    }
                    return;
                }
                let dist = last.cursor.line.abs_diff(cursor.line);
                if dist <= viewport_lines {
                    return;
                }
            }
        }
        // Truncate forward branch when jumping from mid-history
        if !self.entries.is_empty() && self.current + 1 < self.entries.len() {
            self.entries.truncate(self.current + 1);
        }
        self.entries.push(LocationEntry {
            doc_id,
            cursor,
            has_url,
        });
        if self.entries.len() > Self::MAX_ENTRIES {
            let overflow = self.entries.len() - Self::MAX_ENTRIES;
            self.entries.drain(0..overflow);
        }
        self.current = self.entries.len() - 1;
    }

    pub fn can_go_back(&self) -> bool {
        self.current > 0 && !self.entries.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.entries.len()
    }

    pub fn back(&mut self) -> Option<&LocationEntry> {
        if self.entries.is_empty() || self.current == 0 {
            return None;
        }
        self.current -= 1;
        self.entries.get(self.current)
    }

    pub fn forward(&mut self) -> Option<&LocationEntry> {
        if self.current + 1 >= self.entries.len() {
            return None;
        }
        self.current += 1;
        self.entries.get(self.current)
    }

    pub fn prune_doc(&mut self, doc_id: DocId) {
        let mut new_cur = self.current;
        let mut i = 0;
        self.entries.retain(|e| {
            let keep = e.doc_id != doc_id;
            if !keep && i < new_cur {
                new_cur = new_cur.saturating_sub(1);
            }
            i += 1;
            keep
        });
        if self.entries.is_empty() {
            self.current = 0;
        } else {
            self.current = new_cur.min(self.entries.len() - 1);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A leaf pane holding tabs and per-doc view states (`KateViewSpace`).
#[derive(Debug, Clone)]
pub struct ViewSpace {
    pub id: ViewSpaceId,
    /// Tab bar order.
    pub tabs: Vec<DocId>,
    /// Most-recently-used document order (MRU at end).
    mru: Vec<DocId>,
    pub active_doc: Option<DocId>,
    pub view_states: HashMap<DocId, DocViewState>,
    pub history: LocationHistory,
}

impl ViewSpace {
    pub fn new(id: ViewSpaceId) -> Self {
        Self {
            id,
            tabs: Vec::new(),
            mru: Vec::new(),
            active_doc: None,
            view_states: HashMap::new(),
            history: LocationHistory::default(),
        }
    }

    pub fn open_doc(&mut self, doc_id: DocId) {
        if !self.tabs.contains(&doc_id) {
            self.tabs.push(doc_id);
        }
        self.view_states.entry(doc_id).or_default();
        self.set_active(doc_id);
    }

    pub fn set_active(&mut self, doc_id: DocId) {
        self.active_doc = Some(doc_id);
        self.mru.retain(|&d| d != doc_id);
        self.mru.push(doc_id);
    }

    pub fn close_doc(&mut self, doc_id: DocId) -> bool {
        let was_present = self.tabs.iter().any(|&d| d == doc_id);
        self.tabs.retain(|&d| d != doc_id);
        self.mru.retain(|&d| d != doc_id);
        self.view_states.remove(&doc_id);
        self.history.prune_doc(doc_id);
        if self.active_doc == Some(doc_id) {
            self.active_doc = self.mru.last().copied().or_else(|| self.tabs.last().copied());
        }
        was_present
    }

    /// Tabs visible under an optional `Tabbar Tab Limit` (LRU tabs hidden first).
    pub fn visible_tabs(&self, limit: usize) -> Vec<DocId> {
        if limit == 0 || self.tabs.len() <= limit {
            return self.tabs.clone();
        }
        let keep: BTreeSet<DocId> = self.mru.iter().rev().take(limit).copied().collect();
        self.tabs.iter().copied().filter(|d| keep.contains(d)).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitOrientation {
    Horizontal,
    Vertical,
}

/// Recursive split tree (`KateSplitter` + `KateViewSpace` leaves).
#[derive(Debug, Clone)]
pub enum SplitNode {
    Leaf(ViewSpaceId),
    Split {
        orientation: SplitOrientation,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    pub fn split_leaf(
        &mut self,
        target: ViewSpaceId,
        new_id: ViewSpaceId,
        orientation: SplitOrientation,
    ) -> bool {
        match self {
            SplitNode::Leaf(id) if *id == target => {
                *self = SplitNode::Split {
                    orientation,
                    ratio: 0.5,
                    first: Box::new(SplitNode::Leaf(target)),
                    second: Box::new(SplitNode::Leaf(new_id)),
                };
                true
            }
            SplitNode::Leaf(_) => false,
            SplitNode::Split { first, second, .. } => {
                first.split_leaf(target, new_id, orientation)
                    || second.split_leaf(target, new_id, orientation)
            }
        }
    }

    /// Remove a leaf and collapse its parent splitter (`kate_view_mgmt_tests`).
    /// Returns `None` if removing the root leaf.
    pub fn remove_leaf(self, target: ViewSpaceId) -> Option<Self> {
        match self {
            SplitNode::Leaf(id) if id == target => None,
            SplitNode::Leaf(id) => Some(SplitNode::Leaf(id)),
            SplitNode::Split {
                orientation,
                ratio,
                first,
                second,
            } => match (first.remove_leaf(target), second.remove_leaf(target)) {
                (Some(f), Some(s)) => Some(SplitNode::Split {
                    orientation,
                    ratio,
                    first: Box::new(f),
                    second: Box::new(s),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
    }

    /// The split a view is directly in.
    pub fn parent_of(&mut self, target: ViewSpaceId) -> Option<(&mut SplitOrientation, &mut f32, bool)> {
        let SplitNode::Split { orientation, ratio, first, second } = self else { return None };
        let is = |node: &SplitNode| matches!(node, SplitNode::Leaf(id) if *id == target);
        match (is(first), is(second)) {
            (true, _) => Some((orientation, ratio, true)),
            (_, true) => Some((orientation, ratio, false)),
            _ => first.parent_of(target).or_else(|| second.parent_of(target)),
        }
    }

    pub fn leaves(&self, out: &mut Vec<ViewSpaceId>) {
        match self {
            SplitNode::Leaf(id) => out.push(*id),
            SplitNode::Split { first, second, .. } => {
                first.leaves(out);
                second.leaves(out);
            }
        }
    }
}
