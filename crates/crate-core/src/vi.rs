use crate::buffer::{Cursor, TextBuffer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViMode {
    Normal,
    Insert,
    Visual,
    Command,
}

impl ViMode {
    pub fn label(self) -> &'static str {
        match self {
            ViMode::Normal => "NORMAL",
            ViMode::Insert => "INSERT",
            ViMode::Visual => "VISUAL",
            ViMode::Command => "COMMAND",
        }
    }
}

/// Result of handling a key in Vi mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViAction {
    None,
    PassThrough, // let Insert mode insert text normally
    CursorMoved(Cursor),
    EnterInsert(Cursor),
    ExitToNormal(Cursor),
    ExecuteCommand(String),
    BufferEdited(Cursor),
    Undo,
    Redo,
    StatusMessage(String),
}

/// Minimal, clean Vi modal state machine (Normal / Insert / Visual / Command).
/// Covers core navigation (`hjkl`, `w`, `b`, `0`, `$`, `gg`, `G`), counts,
/// editing (`i`, `a`, `A`, `I`, `o`, `O`, `x`, `dd`, `yy`, `p`, `u`, `Ctrl-R`),
/// and Ex command line (`:w`, `:q`, `:wq`, `:<line>`).
pub struct ViState {
    pub enabled: bool,
    pub mode: ViMode,
    pub pending_count: Option<usize>,
    pub pending_op: Option<char>,
    pub command_buf: String,
    pub yank_register: String,
    pub yank_linewise: bool,
}

impl Default for ViState {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ViState {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            mode: ViMode::Normal,
            pending_count: None,
            pending_op: None,
            command_buf: String::new(),
            yank_register: String::new(),
            yank_linewise: false,
        }
    }

    pub fn toggle(&mut self) -> bool {
        self.enabled = !self.enabled;
        self.mode = ViMode::Normal;
        self.reset_pending();
        self.enabled
    }

    fn reset_pending(&mut self) {
        self.pending_count = None;
        self.pending_op = None;
    }

    fn take_count(&mut self) -> usize {
        self.pending_count.take().unwrap_or(1).max(1)
    }

    pub fn handle_escape(&mut self, buf: &TextBuffer, cursor: Cursor) -> ViAction {
        self.reset_pending();
        self.command_buf.clear();
        if self.mode == ViMode::Normal {
            return ViAction::None;
        }
        let was_insert = self.mode == ViMode::Insert;
        self.mode = ViMode::Normal;
        let next = if was_insert && cursor.col > 0 {
            Cursor::new(cursor.line, cursor.col - 1)
        } else {
            cursor
        };
        ViAction::ExitToNormal(buf.clamp_cursor(next))
    }

    pub fn handle_char(&mut self, ch: char, ctrl: bool, buf: &mut TextBuffer, cursor: Cursor) -> ViAction {
        if !self.enabled {
            return ViAction::PassThrough;
        }
        if ctrl {
            if ch == 'r' && self.mode == ViMode::Normal {
                return ViAction::Redo;
            }
            return ViAction::PassThrough;
        }
        match self.mode {
            ViMode::Insert => ViAction::PassThrough,
            ViMode::Command => {
                if ch == '\n' || ch == '\r' {
                    let cmd = std::mem::take(&mut self.command_buf);
                    self.mode = ViMode::Normal;
                    ViAction::ExecuteCommand(cmd)
                } else {
                    self.command_buf.push(ch);
                    ViAction::None
                }
            }
            ViMode::Normal | ViMode::Visual => self.handle_normal_char(ch, buf, cursor),
        }
    }

    pub fn command_backspace(&mut self) {
        if self.command_buf.pop().is_none() {
            self.mode = ViMode::Normal;
        }
    }

    fn handle_normal_char(&mut self, ch: char, buf: &mut TextBuffer, cursor: Cursor) -> ViAction {
        // Pending two-char commands: dd, yy, gg
        if let Some(op) = self.pending_op.take() {
            let count = self.take_count();
            return match (op, ch) {
                ('g', 'g') => {
                    let target = buf.clamp_cursor(Cursor::new(count.saturating_sub(1), 0));
                    ViAction::CursorMoved(target)
                }
                ('d', 'd') => {
                    let start_line = cursor.line;
                    let end_line = (start_line + count).min(buf.len_lines());
                    let s_byte = buf.line_to_byte(start_line);
                    let e_byte = if end_line >= buf.len_lines() {
                        buf.len_bytes()
                    } else {
                        buf.line_to_byte(end_line)
                    };
                    let deleted = buf.delete_range(s_byte, e_byte, cursor);
                    self.yank_register = deleted;
                    self.yank_linewise = true;
                    ViAction::BufferEdited(buf.clamp_cursor(Cursor::new(start_line, 0)))
                }
                ('y', 'y') => {
                    let start_line = cursor.line;
                    let end_line = (start_line + count).min(buf.len_lines());
                    let s_byte = buf.line_to_byte(start_line);
                    let e_byte = if end_line >= buf.len_lines() {
                        buf.len_bytes()
                    } else {
                        buf.line_to_byte(end_line)
                    };
                    self.yank_register = buf.rope().byte_slice(s_byte..e_byte).to_string();
                    self.yank_linewise = true;
                    ViAction::StatusMessage(format!("{} line(s) yanked", end_line - start_line))
                }
                _ => ViAction::None,
            };
        }

        // Accumulate numeric counts (0 is start-of-line when no count started yet)
        if ch.is_ascii_digit() && (ch != '0' || self.pending_count.is_some()) {
            let d = ch.to_digit(10).unwrap() as usize;
            let cur = self.pending_count.unwrap_or(0);
            self.pending_count = Some(cur.saturating_mul(10).saturating_add(d).min(100_000));
            return ViAction::None;
        }

        match ch {
            'g' | 'd' | 'y' => {
                self.pending_op = Some(ch);
                ViAction::None
            }
            ':' => {
                self.mode = ViMode::Command;
                self.command_buf.clear();
                ViAction::None
            }
            'v' => {
                self.mode = if self.mode == ViMode::Visual {
                    ViMode::Normal
                } else {
                    ViMode::Visual
                };
                ViAction::None
            }
            'h' => {
                let n = self.take_count();
                ViAction::CursorMoved(Cursor::new(cursor.line, cursor.col.saturating_sub(n)))
            }
            'l' => {
                let n = self.take_count();
                ViAction::CursorMoved(buf.clamp_cursor(Cursor::new(cursor.line, cursor.col + n)))
            }
            'j' => {
                let n = self.take_count();
                ViAction::CursorMoved(buf.clamp_cursor(Cursor::new(cursor.line + n, cursor.col)))
            }
            'k' => {
                let n = self.take_count();
                ViAction::CursorMoved(buf.clamp_cursor(Cursor::new(cursor.line.saturating_sub(n), cursor.col)))
            }
            '0' => ViAction::CursorMoved(Cursor::new(cursor.line, 0)),
            '$' => {
                let len = buf.line_text(cursor.line).chars().count();
                ViAction::CursorMoved(Cursor::new(cursor.line, len.saturating_sub(1)))
            }
            'G' => {
                let target = if let Some(c) = self.pending_count.take() {
                    c.saturating_sub(1)
                } else {
                    buf.len_lines().saturating_sub(1)
                };
                ViAction::CursorMoved(buf.clamp_cursor(Cursor::new(target, 0)))
            }
            'w' => {
                let n = self.take_count();
                let mut cur = cursor;
                for _ in 0..n {
                    cur = next_word(buf, cur);
                }
                ViAction::CursorMoved(cur)
            }
            'b' => {
                let n = self.take_count();
                let mut cur = cursor;
                for _ in 0..n {
                    cur = prev_word(buf, cur);
                }
                ViAction::CursorMoved(cur)
            }
            'i' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                ViAction::EnterInsert(cursor)
            }
            'a' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                ViAction::EnterInsert(buf.clamp_cursor(Cursor::new(cursor.line, cursor.col + 1)))
            }
            'I' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                let line = buf.line_text(cursor.line);
                let col = line.chars().take_while(|c| c.is_whitespace()).count();
                ViAction::EnterInsert(Cursor::new(cursor.line, col))
            }
            'A' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                let col = buf.line_text(cursor.line).chars().count();
                ViAction::EnterInsert(Cursor::new(cursor.line, col))
            }
            'o' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                let eol = buf.cursor_to_byte(Cursor::new(cursor.line, usize::MAX));
                buf.insert_at(eol, "\n", cursor);
                ViAction::EnterInsert(Cursor::new(cursor.line + 1, 0))
            }
            'O' => {
                self.reset_pending();
                self.mode = ViMode::Insert;
                let sol = buf.line_to_byte(cursor.line);
                buf.insert_at(sol, "\n", cursor);
                ViAction::EnterInsert(Cursor::new(cursor.line, 0))
            }
            'x' => {
                let n = self.take_count();
                let s = buf.cursor_to_byte(cursor);
                let e = buf.cursor_to_byte(Cursor::new(cursor.line, cursor.col + n));
                let del = buf.delete_range(s, e, cursor);
                self.yank_register = del;
                self.yank_linewise = false;
                ViAction::BufferEdited(buf.clamp_cursor(cursor))
            }
            'p' => {
                self.reset_pending();
                if self.yank_register.is_empty() {
                    return ViAction::None;
                }
                if self.yank_linewise {
                    let next_line = (cursor.line + 1).min(buf.len_lines());
                    let pos = if next_line >= buf.len_lines() {
                        let end = buf.len_bytes();
                        let text = if end > 0 && buf.line_text(buf.len_lines() - 1).is_empty() {
                            self.yank_register.clone()
                        } else {
                            format!("\n{}", self.yank_register.trim_end_matches('\n'))
                        };
                        buf.insert_at(end, &text, cursor);
                        return ViAction::BufferEdited(buf.clamp_cursor(Cursor::new(next_line, 0)));
                    } else {
                        buf.line_to_byte(next_line)
                    };
                    buf.insert_at(pos, &self.yank_register, cursor);
                    ViAction::BufferEdited(buf.clamp_cursor(Cursor::new(next_line, 0)))
                } else {
                    let pos = buf.cursor_to_byte(Cursor::new(cursor.line, cursor.col + 1));
                    buf.insert_at(pos, &self.yank_register, cursor);
                    ViAction::BufferEdited(buf.clamp_cursor(Cursor::new(cursor.line, cursor.col + 1)))
                }
            }
            'u' => {
                self.reset_pending();
                ViAction::Undo
            }
            _ => {
                self.reset_pending();
                ViAction::None
            }
        }
    }
}

fn next_word(buf: &TextBuffer, cursor: Cursor) -> Cursor {
    let mut byte = buf.cursor_to_byte(cursor);
    let len = buf.len_bytes();
    if byte >= len {
        return cursor;
    }
    let slice = buf.rope().byte_slice(byte..len).to_string();
    let mut chars = slice.chars().peekable();
    // Skip current word or punctuation class
    if let Some(&first) = chars.peek() {
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        if is_word(first) {
            while let Some(&c) = chars.peek() {
                if is_word(c) {
                    byte += c.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
        } else if !first.is_whitespace() {
            while let Some(&c) = chars.peek() {
                if !is_word(c) && !c.is_whitespace() {
                    byte += c.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
        }
        // Skip whitespace
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() {
                byte += c.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
    }
    buf.byte_to_cursor(byte)
}

fn prev_word(buf: &TextBuffer, cursor: Cursor) -> Cursor {
    let end = buf.cursor_to_byte(cursor);
    if end == 0 {
        return Cursor::new(0, 0);
    }
    let slice = buf.rope().byte_slice(0..end).to_string();
    let mut chars: Vec<char> = slice.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    while chars.last().is_some_and(|c| c.is_whitespace()) {
        chars.pop();
    }
    if let Some(&last) = chars.last() {
        if is_word(last) {
            while chars.last().is_some_and(|&c| is_word(c)) {
                chars.pop();
            }
        } else {
            while chars.last().is_some_and(|&c| !is_word(c) && !c.is_whitespace()) {
                chars.pop();
            }
        }
    }
    let byte: usize = chars.iter().map(|c| c.len_utf8()).sum();
    buf.byte_to_cursor(byte)
}
