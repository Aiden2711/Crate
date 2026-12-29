// SPDX-FileCopyrightText: 2015 Milian Wolff <mail@milianw.de>
// SPDX-FileCopyrightText: 2026 Aiden2711
// SPDX-License-Identifier: LGPL-2.0-or-later
//
// A Rust port of Kate's apps/lib/urlinfo.h, under that file's licence.

use crate::buffer::Cursor;
use std::path::{Path, PathBuf};
use url::Url;

/// Direct port of Kate's `apps/lib/urlinfo.h`:
/// resolves local paths, `file://` URLs, remote URLs, `:line[:col]` suffixes,
/// `?line=&column=` query params, and leading `+N` CLI arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlInfo {
    pub url: String,
    pub local_path: Option<PathBuf>,
    pub cursor: Option<Cursor>,
}

impl UrlInfo {
    pub fn parse(raw: &str) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self::parse_with_cwd(raw, &cwd)
    }

    pub fn parse_with_cwd(raw: &str, cwd: &Path) -> Self {
        let p = Path::new(raw);
        let is_colon_prefixed = raw.starts_with(':');

        // 1. Existing path as-is takes absolute priority (no cursor stripped).
        if !is_colon_prefixed && p.is_absolute() && p.exists() {
            return Self {
                url: path_to_file_url(p),
                local_path: Some(p.to_path_buf()),
                cursor: None,
            };
        }
        let abs_candidate = cwd.join(raw);
        if abs_candidate.exists() {
            return Self {
                url: path_to_file_url(&abs_candidate),
                local_path: Some(abs_candidate),
                cursor: None,
            };
        }

        // 2. Check if it already parses as a URL with an explicit `scheme://` (except Windows drive letter).
        let is_windows_drive = raw.len() >= 2
            && raw.as_bytes()[0].is_ascii_alphabetic()
            && raw.as_bytes()[1] == b':';

        if !is_windows_drive && (raw.contains("://") || raw.starts_with("file:")) {
            if let Ok(parsed) = Url::parse(raw) {
                let scheme = parsed.scheme();
                if scheme != "file" {
                    // Remote URL (sftp://, fish://, http://, ...):
                    // Do NOT strip trailing :100:1 (bug 487151 in Kate). Only read ?line=&column=.
                    let cursor = extract_query_cursor(&parsed);
                    return Self {
                        url: parsed.to_string(),
                        local_path: None,
                        cursor,
                    };
                }
                // file:// URL — try stripping :line[:col] from path when file doesn't exist.
                let query_cursor = extract_query_cursor(&parsed);
                if query_cursor.is_some() {
                    return Self {
                        url: parsed.to_string(),
                        local_path: parsed.to_file_path().ok(),
                        cursor: query_cursor,
                    };
                }
                let (base, suffix_cursor) = strip_line_col(raw);
                if suffix_cursor.is_some() {
                    if let Ok(stripped) = Url::parse(base) {
                        return Self {
                            url: stripped.to_string(),
                            local_path: stripped.to_file_path().ok(),
                            cursor: suffix_cursor,
                        };
                    }
                }
                return Self {
                    url: parsed.to_string(),
                    local_path: parsed.to_file_path().ok(),
                    cursor: None,
                };
            }
        }

        // 3. Local relative or absolute (including Windows drive) path, possibly with :line[:col].
        let (base, suffix_cursor) = strip_line_col(raw);
        let base_path = Path::new(base);
        let resolved = if !base.starts_with(':') && base_path.is_absolute() {
            base_path.to_path_buf()
        } else {
            cwd.join(base)
        };
        Self {
            url: path_to_file_url(&resolved),
            local_path: Some(resolved),
            cursor: suffix_cursor,
        }
    }

    /// Port of `UrlInfo::parseLineNumberArgumentAndRemoveIt`:
    /// consumes a leading `+123` arg only when at least one file arg follows.
    pub fn parse_plus_line_arg(args: &mut Vec<String>) -> Option<Cursor> {
        if args.len() < 2 || !args[0].starts_with('+') {
            return None;
        }
        let num = args[0][1..].parse::<usize>().ok()?;
        if num == 0 {
            return None;
        }
        args.remove(0);
        Some(Cursor::new(num - 1, 0))
    }
}

/// Normalize a URL string for deduplication (lowercasing Windows drive letters).
pub fn normalize_url(raw: &str) -> String {
    if let Ok(u) = Url::parse(raw) {
        if u.scheme() == "file" {
            if let Ok(p) = u.to_file_path() {
                let s = path_to_file_url(&p);
                #[cfg(windows)]
                {
                    return normalize_windows_drive_case(&s);
                }
                #[cfg(not(windows))]
                {
                    return s;
                }
            }
        }
        return u.to_string();
    }
    raw.to_owned()
}

#[cfg(windows)]
fn normalize_windows_drive_case(file_url: &str) -> String {
    // Turn `file:///C:/...` or `file:///C%3A/...` into lowercase drive letter `file:///c:/...`
    if let Some(rest) = file_url.strip_prefix("file:///") {
        let mut chars = rest.chars();
        if let Some(d) = chars.next() {
            let after = chars.as_str();
            if d.is_ascii_alphabetic() && (after.starts_with(':') || after.starts_with("%3A") || after.starts_with("%3a")) {
                let tail = after
                    .strip_prefix("%3A")
                    .or_else(|| after.strip_prefix("%3a"))
                    .map(|t| format!(":{t}"))
                    .unwrap_or_else(|| after.to_owned());
                return format!("file:///{}{tail}", d.to_ascii_lowercase());
            }
        }
    }
    file_url.to_owned()
}

fn path_to_file_url(path: &Path) -> String {
    if let Ok(u) = Url::from_file_path(path) {
        u.to_string()
    } else {
        format!("file:///{}", path.to_string_lossy().replace('\\', "/"))
    }
}

/// Strip trailing `:(\d+)(?::(\d+))?:?$` (1-based → 0-based `Cursor`).
fn strip_line_col(s: &str) -> (&str, Option<Cursor>) {
    let trimmed = s.strip_suffix(':').unwrap_or(s);
    // Walk backwards over digits
    let bytes = trimmed.as_bytes();
    let Some(last_colon) = memchr::memrchr(b':', bytes) else {
        return (s, None);
    };
    let tail = &trimmed[last_colon + 1..];
    if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
        return (s, None);
    }
    // Check if there is a second `:digits` immediately before `last_colon`
    let prefix = &trimmed[..last_colon];
    if let Some(prev_colon) = memchr::memrchr(b':', prefix.as_bytes()) {
        let mid = &prefix[prev_colon + 1..];
        if !mid.is_empty() && mid.bytes().all(|b| b.is_ascii_digit()) {
            let line = mid.parse::<usize>().unwrap_or(1).saturating_sub(1);
            let col = tail.parse::<usize>().unwrap_or(1).saturating_sub(1);
            return (&prefix[..prev_colon], Some(Cursor::new(line, col)));
        }
    }
    let line = tail.parse::<usize>().unwrap_or(1).saturating_sub(1);
    (prefix, Some(Cursor::new(line, 0)))
}

fn extract_query_cursor(url: &Url) -> Option<Cursor> {
    let mut line = 0usize;
    let mut col = 0usize;
    let mut found = false;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "line" => {
                if let Ok(n) = v.parse::<usize>() {
                    line = n.saturating_sub(1);
                    found = true;
                }
            }
            "column" => {
                if let Ok(n) = v.parse::<usize>() {
                    col = n.saturating_sub(1);
                    found = true;
                }
            }
            _ => {}
        }
    }
    if found {
        Some(Cursor::new(line, col))
    } else {
        None
    }
}
