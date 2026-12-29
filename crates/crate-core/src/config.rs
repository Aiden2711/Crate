use crate::buffer::{LineEnding, TextBuffer};
use std::fs;
use std::path::Path;

/// Editor configuration resolved from hierarchical `.kateconfig` files
/// and per-file `kate:` modelines (matching KatePart / KTextEditor conventions).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorConfig {
    pub indent_width: usize,
    pub tab_width: usize,
    pub replace_tabs: bool,
    pub bom: Option<bool>,
    pub eol: Option<LineEnding>,
    pub word_wrap: bool,
    pub word_wrap_column: usize,
    pub remove_trailing_spaces: Option<String>,
    pub indent_mode: Option<String>,
    pub syntax: Option<String>,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            indent_width: 4,
            tab_width: 4,
            replace_tabs: true,
            bom: None,
            eol: None,
            word_wrap: false,
            word_wrap_column: 80,
            remove_trailing_spaces: None,
            indent_mode: None,
            syntax: None,
        }
    }
}

impl EditorConfig {
    /// Resolve config for a file: defaults → parent `.kateconfig`s (root-to-leaf)
    /// → file's own first/last 10-line `kate:` modelines.
    pub fn resolve(file_path: Option<&Path>, buf: &TextBuffer) -> Self {
        let mut cfg = Self::default();
        if let Some(p) = file_path {
            let mut chain = Vec::new();
            let mut dir = p.parent();
            while let Some(d) = dir {
                let candidate = d.join(".kateconfig");
                if candidate.is_file() {
                    chain.push(candidate);
                }
                dir = d.parent();
            }
            // Apply outermost first so closer `.kateconfig` files override parent ones.
            for cf in chain.into_iter().rev() {
                if let Ok(text) = fs::read_to_string(&cf) {
                    for line in text.lines() {
                        cfg.apply_kate_line(line);
                    }
                }
            }
        }
        cfg.apply_modelines(buf);
        cfg
    }

    /// Scan the first 10 and last 10 lines of `buf` for `kate: ...` modelines.
    pub fn apply_modelines(&mut self, buf: &TextBuffer) {
        let total = buf.len_lines();
        let head_end = total.min(10);
        for i in 0..head_end {
            self.apply_kate_line(&buf.line_text(i));
        }
        if total > 10 {
            let tail_start = total.saturating_sub(10).max(head_end);
            for i in tail_start..total {
                self.apply_kate_line(&buf.line_text(i));
            }
        }
    }

    /// Parse a single line containing `kate: key value; key2 value2;` (anywhere on the line,
    /// e.g. inside `// kate: ...` or `# kate: ...` or raw `.kateconfig`).
    pub fn apply_kate_line(&mut self, line: &str) {
        let Some(pos) = find_kate_marker(line) else {
            return;
        };
        let rest = &line[pos..];
        for pair in rest.split(';') {
            let trimmed = pair.trim();
            if trimmed.is_empty() {
                continue;
            }
            // Stop at common closing comment delimiters
            let cleaned = trimmed
                .trim_end_matches("*/")
                .trim_end_matches("-->")
                .trim();
            let mut parts = cleaned.splitn(2, char::is_whitespace);
            let Some(key) = parts.next() else {
                continue;
            };
            let val = parts.next().unwrap_or("").trim();
            self.apply_kv(key, val);
        }
    }

    fn apply_kv(&mut self, key: &str, val: &str) {
        match key {
            "indent-width" => {
                if let Ok(n) = val.parse::<usize>() {
                    if (1..=64).contains(&n) {
                        self.indent_width = n;
                    }
                }
            }
            "tab-width" => {
                if let Ok(n) = val.parse::<usize>() {
                    if (1..=64).contains(&n) {
                        self.tab_width = n;
                    }
                }
            }
            "replace-tabs" => {
                if let Some(b) = parse_kate_bool(val) {
                    self.replace_tabs = b;
                }
            }
            "bom" => {
                if let Some(b) = parse_kate_bool(val) {
                    self.bom = Some(b);
                }
            }
            "eol" => {
                self.eol = match val.to_ascii_lowercase().as_str() {
                    "unix" | "lf" => Some(LineEnding::Lf),
                    "dos" | "crlf" | "windows" => Some(LineEnding::CrLf),
                    "mac" | "cr" => Some(LineEnding::Cr),
                    _ => self.eol,
                };
            }
            "word-wrap" => {
                if let Some(b) = parse_kate_bool(val) {
                    self.word_wrap = b;
                }
            }
            "word-wrap-column" => {
                if let Ok(n) = val.parse::<usize>() {
                    if (10..=1000).contains(&n) {
                        self.word_wrap_column = n;
                    }
                }
            }
            "remove-trailing-spaces" => {
                if !val.is_empty() {
                    self.remove_trailing_spaces = Some(val.to_ascii_lowercase());
                }
            }
            "indent-mode" => {
                if !val.is_empty() {
                    self.indent_mode = Some(val.to_owned());
                }
            }
            "syntax" => {
                if !val.is_empty() {
                    self.syntax = Some(val.to_owned());
                }
            }
            _ => {}
        }
    }
}

fn find_kate_marker(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut start = 0;
    while let Some(rel) = line[start..].find("kate:") {
        let idx = start + rel;
        let ok_before = idx == 0 || {
            let prev = bytes[idx - 1];
            prev.is_ascii_whitespace() || prev == b'/' || prev == b'*' || prev == b'#' || prev == b'-'
        };
        if ok_before {
            return Some(idx + 5);
        }
        start = idx + 5;
    }
    None
}

fn parse_kate_bool(val: &str) -> Option<bool> {
    match val.to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "yes" => Some(true),
        "off" | "false" | "0" | "no" => Some(false),
        _ => None,
    }
}
