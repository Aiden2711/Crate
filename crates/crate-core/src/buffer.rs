pub use crop::{Rope, RopeSlice};
use crate::marks::LineMarks;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// Detected line-ending convention for round-trip safe saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
    Cr,
}

impl LineEnding {
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
        }
    }
}

/// File encoding metadata preserved across open/save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EncodingInfo {
    Utf8 { bom: bool },
    LossyNonUtf8,
}

impl EncodingInfo {
    pub fn label(self) -> &'static str {
        match self {
            EncodingInfo::Utf8 { bom: false } => "UTF-8",
            EncodingInfo::Utf8 { bom: true } => "UTF-8 BOM",
            EncodingInfo::LossyNonUtf8 => "UTF-8 (lossy)",
        }
    }
}

/// A 0-based (line, column) position matching KTextEditor::Cursor conventions.
/// `column` is counted in UTF-8 char (Unicode scalar) offset within the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Cursor {
    pub line: usize,
    pub col: usize,
}

impl Cursor {
    pub const fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

/// Snapshot-backed text buffer built on `crop::Rope` (O(1) snapshot undo clones,
/// sub-100ns line lookups on 50 MB files, native UTF-16 offset helpers for LSP).
pub struct TextBuffer {
    rope: Rope,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    marks: Rc<LineMarks>,
    /// Folded lines and the last line each hides.
    pub(crate) folds: Vec<(usize, usize)>,
    max_undo: usize,
    pub eol: LineEnding,
    pub encoding: EncodingInfo,
    pub modified: bool,
    /// Refuses every change, as Kate's Read Only Mode does.
    pub read_only: bool,
    saved_revision: usize,
    revision: usize,
    /// Counts every change, including undo, which `revision` steps back over.
    serial: u64,
    /// The serial before the last insertion or deletion, and the first byte it changed.
    last_edit: Option<(u64, usize)>,
    /// Several changes are being made into one step of the history.
    group: Group,
    /// The file as it was last read or written: its path, time and size.
    disk: Option<(PathBuf, Stamp)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    No,
    Opening,
    Open,
}

type Stamp = (Option<SystemTime>, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    fs::metadata(path).ok().map(|m| (m.modified().ok(), m.len()))
}

/// The text at one step of the history, where the cursor was, the changed lines and the revision.
type Snapshot = (Rope, Cursor, Rc<LineMarks>, usize);

impl Default for TextBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextBuffer {
    pub fn new() -> Self {
        Self {
            rope: Rope::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            marks: Rc::default(),
            folds: Vec::new(),
            max_undo: 512,
            eol: LineEnding::Lf,
            encoding: EncodingInfo::Utf8 { bom: false },
            modified: false,
            read_only: false,
            saved_revision: 0,
            revision: 0,
            serial: 0,
            last_edit: None,
            group: Group::No,
            disk: None,
        }
    }

    pub fn from_str(text: &str) -> Self {
        let mut buf = Self::new();
        buf.load_bytes(text.as_bytes());
        buf
    }

    pub fn load_file(path: &Path) -> std::io::Result<Self> {
        let bytes = fs::read(path)?;
        let mut buf = Self::new();
        buf.load_bytes(&bytes);
        buf.disk = stamp(path).map(|s| (path.to_owned(), s));
        Ok(buf)
    }

    /// Parse raw bytes, preserving BOM/EOL metadata and normalizing line endings
    /// internally to `\n` (just like KTextEditor does in memory).
    pub fn load_bytes(&mut self, bytes: &[u8]) {
        let (bom, body) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            (true, &bytes[3..])
        } else {
            (false, bytes)
        };

        let (text_cow, encoding) = match std::str::from_utf8(body) {
            Ok(s) => (std::borrow::Cow::Borrowed(s), EncodingInfo::Utf8 { bom }),
            Err(_) => (String::from_utf8_lossy(body), EncodingInfo::LossyNonUtf8),
        };

        // Detect dominant line ending
        let crlf = memchr::memchr_iter(b'\r', body)
            .filter(|&i| body.get(i + 1) == Some(&b'\n'))
            .count();
        let total_cr = memchr::memchr_iter(b'\r', body).count();
        let total_lf = memchr::memchr_iter(b'\n', body).count();
        let pure_lf = total_lf.saturating_sub(crlf);
        let pure_cr = total_cr.saturating_sub(crlf);

        self.eol = if crlf >= pure_lf && crlf >= pure_cr && crlf > 0 {
            LineEnding::CrLf
        } else if pure_cr > pure_lf && pure_cr > 0 {
            LineEnding::Cr
        } else {
            LineEnding::Lf
        };

        let normalized = if total_cr == 0 {
            text_cow
        } else {
            std::borrow::Cow::Owned(normalize_eol(&text_cow))
        };

        self.rope = Rope::from(normalized.as_ref());
        self.encoding = encoding;
        // Writing it back would lose every letter that could not be read.
        self.read_only |= encoding == EncodingInfo::LossyNonUtf8;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.marks = Rc::default();
        self.folds.clear();
        self.revision = 0;
        self.saved_revision = 0;
        self.modified = false;
        self.serial += 1;
    }

    /// Atomic write (write temp sibling file, flush/sync, rename) preserving BOM + EOL.
    pub fn save_file(&mut self, path: &Path) -> std::io::Result<()> {
        if self.encoding == EncodingInfo::LossyNonUtf8 {
            return Err(std::io::Error::other("the file is not UTF-8, and saving it would damage it"));
        }
        if let Some((of, known)) = &mut self.disk {
            if let Some(now) = stamp(path).filter(|now| of == path && now != known) {
                // Said once: saving again overwrites.
                *known = now;
                return Err(std::io::Error::other("another program changed the file. Save again to overwrite it, or use File > Reload"));
            }
        }
        // A link stays a link: the file it names is the one written.
        let target = match fs::read_link(path) {
            Ok(to) => fs::canonicalize(path).unwrap_or_else(|_| path.parent().map_or_else(|| to.clone(), |p| p.join(&to))),
            Err(_) => path.to_owned(),
        };
        let written = path;
        let path = target.as_path();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("buffer");
        let tmp_path = parent.join(format!(".{file_name}.crate.tmp"));
        {
            // Written piece by piece, so saving needs no second copy of the file in memory.
            let mut f = std::io::BufWriter::with_capacity(64 * 1024, fs::File::create(&tmp_path)?);
            if matches!(self.encoding, EncodingInfo::Utf8 { bom: true }) {
                f.write_all(&[0xEF, 0xBB, 0xBF])?;
            }
            for chunk in self.rope.chunks() {
                if self.eol == LineEnding::Lf {
                    f.write_all(chunk.as_bytes())?;
                    continue;
                }
                for (i, part) in chunk.split('\n').enumerate() {
                    if i > 0 {
                        f.write_all(self.eol.as_str().as_bytes())?;
                    }
                    f.write_all(part.as_bytes())?;
                }
            }
            f.into_inner().map_err(std::io::IntoInnerError::into_error)?.sync_all()?;
        }
        #[cfg(unix)]
        if let Ok(old) = fs::metadata(path) {
            fs::set_permissions(&tmp_path, old.permissions())?;
        }
        // The original is never taken away first: if this fails, it is still there.
        if let Err(e) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e);
        }
        self.disk = stamp(written).map(|s| (written.to_owned(), s));
        self.saved_revision = self.revision;
        self.modified = false;
        Rc::make_mut(&mut self.marks).save();
        Ok(())
    }

    /// The file was renamed by us: it is still the one that was read.
    pub fn moved_to(&mut self, path: &Path) {
        if let Some((of, _)) = &mut self.disk {
            *of = path.to_owned();
        }
    }

    /// The lines changed since the document was opened.
    pub fn marks(&self) -> &LineMarks {
        &self.marks
    }

    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    pub fn revision(&self) -> usize {
        self.revision
    }

    pub fn serial(&self) -> u64 {
        self.serial
    }

    /// If one insertion or deletion is all that happened since `serial`, the first byte it changed:
    /// everything before that byte is as it was.
    pub fn only_edit_since(&self, serial: u64) -> Option<usize> {
        self.last_edit.filter(|&(before, _)| before == serial && self.serial == serial + 1).map(|(_, from)| from)
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.byte_len()
    }

    /// Standardized line count matching KTextEditor:
    /// an empty buffer has 1 line; `"a\n"` has 2 lines (final empty line after trailing `\n`).
    /// Characters in a line, without its line break.
    pub fn line_len(&self, line_idx: usize) -> usize {
        if line_idx < self.rope.line_len() {
            char_count(self.rope.line(line_idx))
        } else {
            0
        }
    }

    pub fn len_lines(&self) -> usize {
        if self.rope.is_empty() {
            return 1;
        }
        let base = self.rope.line_len();
        // `bytes().last()` would walk the whole file.
        let ends_nl = self.rope.byte(self.rope.byte_len() - 1) == b'\n';
        if ends_nl {
            base + 1
        } else {
            base
        }
    }

    pub fn line_text(&self, line_idx: usize) -> String {
        let base = self.rope.line_len();
        if line_idx >= base {
            return String::new();
        }
        self.rope.line(line_idx).to_string()
    }

    /// A line without its break. Empty past the last one, including the line shown after a final
    /// line break, which the rope does not count.
    pub fn line(&self, line_idx: usize) -> RopeSlice<'_> {
        if line_idx < self.rope.line_len() {
            self.rope.line(line_idx)
        } else {
            self.rope.byte_slice(self.rope.byte_len()..)
        }
    }

    /// The first `max_chars` characters of a line: all a view can show, however long the line is.
    pub fn line_prefix(&self, line_idx: usize, max_chars: usize) -> String {
        if line_idx >= self.rope.line_len() {
            return String::new();
        }
        self.rope.line(line_idx).chars().take(max_chars).collect()
    }

    pub fn line_to_byte(&self, line_idx: usize) -> usize {
        let base = self.rope.line_len();
        if line_idx == 0 {
            return 0;
        }
        if line_idx >= base {
            return self.rope.byte_len();
        }
        self.rope.byte_of_line(line_idx)
    }

    pub fn byte_to_cursor(&self, byte_pos: usize) -> Cursor {
        let clamped = self.floor_char_boundary(byte_pos);
        if clamped == self.rope.byte_len() && clamped > 0 {
            let last_line = self.len_lines() - 1;
            let start = self.line_to_byte(last_line);
            let col = char_count(self.rope.byte_slice(start..clamped));
            return Cursor::new(last_line, col);
        }
        if self.rope.is_empty() {
            return Cursor::new(0, 0);
        }
        let line = self.rope.line_of_byte(clamped);
        let line_start = self.rope.byte_of_line(line);
        let col = char_count(self.rope.byte_slice(line_start..clamped));
        Cursor::new(line, col)
    }

    pub fn cursor_to_byte(&self, cursor: Cursor) -> usize {
        let clamped_line = cursor.line.min(self.len_lines() - 1);
        let line_start = self.line_to_byte(clamped_line);
        if clamped_line >= self.rope.line_len() {
            return line_start;
        }
        line_start + advance(self.rope.line(clamped_line), cursor.col).1
    }

    pub fn clamp_cursor(&self, cursor: Cursor) -> Cursor {
        let line = cursor.line.min(self.len_lines() - 1);
        let col = if line < self.rope.line_len() { advance(self.rope.line(line), cursor.col).0 } else { 0 };
        Cursor::new(line, col)
    }

    pub fn floor_char_boundary(&self, byte_pos: usize) -> usize {
        let mut p = byte_pos.min(self.rope.byte_len());
        while p > 0 && !self.rope.is_char_boundary(p) {
            p -= 1;
        }
        p
    }

    fn push_undo(&mut self, cursor_before: Cursor) {
        match self.group {
            Group::Open => return,
            Group::Opening => self.group = Group::Open,
            Group::No => {}
        }
        if self.undo_stack.len() >= self.max_undo {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push((self.rope.clone(), cursor_before, self.marks.clone(), self.revision));
        self.redo_stack.clear();
    }

    pub fn insert_at(&mut self, byte_pos: usize, text: &str, cursor_before: Cursor) -> usize {
        if text.is_empty() || self.read_only {
            return byte_pos;
        }
        let pos = self.floor_char_boundary(byte_pos);
        self.push_undo(cursor_before);
        let clean = normalize_eol(text);
        let line = self.rope.line_of_byte(pos);
        let added = memchr::memchr_iter(b'\n', clean.as_bytes()).count();
        // A line only pushed down by a line break at its start is not changed itself, nor is one that
        // gets a line break at its end.
        let at_end = pos == self.rope.byte_len() || self.rope.byte(pos) == b'\n';
        let first = line + usize::from(clean.starts_with('\n') && at_end && pos > self.line_to_byte(line));
        Rc::make_mut(&mut self.marks).replace(first, line + 1, line + 1 + added);
        let at_start = pos == self.line_to_byte(line) && clean.ends_with('\n');
        self.move_folds(line, line, added, at_start);
        self.rope.insert(pos, &clean);
        self.last_edit = Some((self.serial, pos));
        self.bump_rev();
        pos + clean.len()
    }

    pub fn delete_range(
        &mut self,
        start_byte: usize,
        end_byte: usize,
        cursor_before: Cursor,
    ) -> String {
        let s = self.floor_char_boundary(start_byte);
        let e = self.floor_char_boundary(end_byte).max(s);
        if s == e || self.read_only {
            return String::new();
        }
        let removed = self.rope.byte_slice(s..e).to_string();
        self.push_undo(cursor_before);
        let (first, last) = (self.rope.line_of_byte(s), self.rope.line_of_byte(e));
        Rc::make_mut(&mut self.marks).replace(first, last + 1, first + 1);
        self.move_folds(first, last, 0, false);
        self.rope.delete(s..e);
        self.last_edit = Some((self.serial, s));
        self.bump_rev();
        removed
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty() && !self.read_only
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty() && !self.read_only
    }

    /// Snapshot undo (returns restored cursor if an edit was undone).
    pub fn undo(&mut self, cursor_now: Cursor) -> Option<Cursor> {
        if !self.can_undo() {
            return None;
        }
        let (prev_rope, prev_cursor, marks, revision) = self.undo_stack.pop()?;
        // The text of another time has its own lines.
        self.folds.clear();
        let cur = std::mem::replace(&mut self.rope, prev_rope);
        self.redo_stack.push((cur, cursor_now, std::mem::replace(&mut self.marks, marks), self.revision));
        self.revision = revision;
        self.serial += 1;
        self.modified = self.revision != self.saved_revision;
        Some(self.clamp_cursor(prev_cursor))
    }

    pub fn redo(&mut self, cursor_now: Cursor) -> Option<Cursor> {
        if !self.can_redo() {
            return None;
        }
        let (next_rope, next_cursor, marks, revision) = self.redo_stack.pop()?;
        // The text of another time has its own lines.
        self.folds.clear();
        let cur = std::mem::replace(&mut self.rope, next_rope);
        self.undo_stack.push((cur, cursor_now, std::mem::replace(&mut self.marks, marks), self.revision));
        self.revision = revision;
        self.serial += 1;
        self.modified = self.revision != self.saved_revision;
        Some(self.clamp_cursor(next_cursor))
    }

    /// Puts `text` in place of a range as one step of the history. Returns where the text ends.
    pub fn replace_range(&mut self, start: usize, end: usize, text: &str, cursor_before: Cursor) -> usize {
        let start = self.floor_char_boundary(start);
        self.group = Group::Opening;
        self.delete_range(start, end, cursor_before);
        let end = self.insert_at(start, text, cursor_before);
        self.group = Group::No;
        end
    }

    /// Puts each text in place of its bytes, as one step of the history. Returns, in the order
    /// given, where each text ends afterwards. Ranges that overlap are cut back to what is left.
    pub fn edit_many(&mut self, edits: &[(usize, usize, String)], cursor_before: Cursor) -> Vec<usize> {
        if self.read_only {
            return edits.iter().map(|e| e.1).collect();
        }
        let mut order: Vec<usize> = (0..edits.len()).collect();
        order.sort_by_key(|&i| (edits[i].0, edits[i].1));
        let mut cut = vec![(0, 0, String::new()); edits.len()];
        let mut ends = vec![0; edits.len()];
        let (mut taken, mut removed, mut added) = (0, 0, 0);
        for &i in &order {
            let start = self.floor_char_boundary(edits[i].0).max(taken);
            let end = self.floor_char_boundary(edits[i].1).max(start);
            let text = normalize_eol(&edits[i].2);
            ends[i] = start + added - removed + text.len();
            (taken, removed, added) = (end, removed + end - start, added + text.len());
            cut[i] = (start, end, text);
        }
        self.group = Group::Opening;
        // Back to front, so the places still to change stay where they are.
        for &i in order.iter().rev() {
            let (start, end, text) = &cut[i];
            self.delete_range(*start, *end, cursor_before);
            self.insert_at(*start, text, cursor_before);
        }
        self.group = Group::No;
        ends
    }

    /// Takes the text from the file again, as a change that can be undone.
    pub fn reload(&mut self, path: &Path, cursor_before: Cursor) -> std::io::Result<()> {
        let new = Self::load_file(path)?;
        let read_only = std::mem::take(&mut self.read_only);
        self.replace_all_text(&new.text(), 0, cursor_before);
        (self.eol, self.encoding, self.read_only) = (new.eol, new.encoding, read_only || new.read_only);
        self.disk = new.disk;
        self.marks = Rc::default();
        self.saved_revision = self.revision;
        self.modified = false;
        Ok(())
    }

    /// Changes how the text is written to its file.
    pub fn set_format(&mut self, eol: LineEnding, encoding: EncodingInfo) {
        // Text that could not be read cannot be declared readable.
        let lossy = self.encoding == EncodingInfo::LossyNonUtf8;
        if (self.eol, self.encoding) != (eol, encoding) && !self.read_only && !lossy {
            (self.eol, self.encoding) = (eol, encoding);
            self.saved_revision = usize::MAX;
            self.modified = true;
        }
    }

    /// Replace the entire buffer contents as one undoable snapshot (for Replace All).
    pub fn replace_all_text(&mut self, new_text: &str, _old_len: usize, cursor_before: Cursor) {
        if self.read_only {
            return;
        }
        self.push_undo(cursor_before);
        self.folds.clear();
        let old = std::mem::replace(&mut self.rope, Rope::from(normalize_eol(new_text).as_str()));
        let marks = Rc::make_mut(&mut self.marks);
        let (before, after) = (old.line_len(), self.rope.line_len());
        if before == after {
            for (line, (a, b)) in old.lines().zip(self.rope.lines()).enumerate() {
                if a != b {
                    marks.replace(line, line + 1, line + 1);
                }
            }
        } else {
            let same = old.lines().zip(self.rope.lines()).take_while(|(a, b)| a == b).count();
            let most = before.min(after) - same;
            let tail = (1..=most).take_while(|&n| old.line(before - n) == self.rope.line(after - n)).count();
            marks.replace(same, before - tail, after - tail);
        }
        self.bump_rev();
    }

    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Convert byte offset to UTF-16 code unit offset (for LSP compatibility).
    pub fn byte_to_utf16_col(&self, cursor: Cursor) -> usize {
        self.line_text(cursor.line)
            .chars()
            .take(cursor.col)
            .map(char::len_utf16)
            .sum()
    }

    fn bump_rev(&mut self) {
        self.serial += 1;
        // Never reused, so no other text can pass for the saved one.
        self.revision = self.serial as usize;
        self.modified = self.revision != self.saved_revision;
    }
}

fn normalize_eol(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    out
}

/// Remap a byte offset cursor in another view after an edit in this document.
pub fn remap_offset(cursor_byte: usize, edit_start: usize, removed: usize, inserted: usize) -> usize {
    if cursor_byte <= edit_start {
        cursor_byte
    } else if cursor_byte <= edit_start + removed {
        edit_start + inserted
    } else {
        cursor_byte - removed + inserted
    }
}
/// Characters in a slice, counted a block at a time: one by one is too slow on a huge line.
fn char_count(slice: RopeSlice<'_>) -> usize {
    slice.chunks().map(|chunk| chunk.chars().count()).sum()
}

/// Goes `col` characters into a slice, or to its end: the characters and bytes passed.
fn advance(slice: RopeSlice<'_>, col: usize) -> (usize, usize) {
    let (mut chars, mut bytes) = (0, 0);
    for chunk in slice.chunks() {
        let here = chunk.chars().count();
        if chars + here >= col {
            return (col, bytes + chunk.char_indices().nth(col - chars).map_or(chunk.len(), |(at, _)| at));
        }
        chars += here;
        bytes += chunk.len();
    }
    (chars, bytes)
}


#[cfg(test)]
mod block_counting {
    use super::*;

    #[test]
    fn counting_by_blocks_matches_counting_one_by_one() {
        // Long enough to span several blocks, with characters of one to four bytes.
        let line = "a\u{e9}\u{6f22}\u{1f600} ".repeat(3000);
        let rope = Rope::from(line.as_str());
        let slice = rope.byte_slice(..);
        let total = line.chars().count();
        assert_eq!(char_count(slice), total);
        for col in [0, 1, 4, 5, 1023, 1024, 1025, total - 1, total, total + 9] {
            let bytes: usize = line.chars().take(col).map(char::len_utf8).sum();
            assert_eq!(advance(slice, col), (col.min(total), bytes), "column {col}");
        }
    }
}

#[cfg(test)]
mod multiple_edits {
    use super::*;

    #[test]
    fn several_edits_are_one_step() {
        let mut b = TextBuffer::from_str("one two\nthree");
        let edits = [(8, 13, "3".to_owned()), (0, 3, "uno!".to_owned()), (4, 4, "->".to_owned())];
        let ends = b.edit_many(&edits, Cursor::default());
        assert_eq!(b.text(), "uno! ->two\n3");
        assert_eq!(ends, [12, 4, 7]);
        assert!(b.modified);
        b.undo(Cursor::default());
        assert_eq!((b.text().as_str(), b.modified, b.can_undo()), ("one two\nthree", false, false));
        b.redo(Cursor::default());
        assert_eq!(b.text(), "uno! ->two\n3");
    }

    #[test]
    fn overlapping_edits_do_not_eat_each_other() {
        let mut b = TextBuffer::from_str("abcdef");
        let ends = b.edit_many(&[(1, 3, String::new()), (2, 4, String::new())], Cursor::default());
        assert_eq!((b.text().as_str(), ends), ("aef", vec![1, 1]));
    }
}
