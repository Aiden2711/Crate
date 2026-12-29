use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct SearchOptions {
    pub query: String,
    pub case_sensitive: bool,
    pub use_regex: bool,
    pub max_results: usize,
    pub max_file_bytes: u64,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            query: String::new(),
            case_sensitive: false,
            use_regex: false,
            max_results: 500,
            max_file_bytes: 8 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    pub path: PathBuf,
    pub line: usize, // 0-based
    pub col: usize,  // 0-based char offset
    pub line_text: String,
}

/// Fast folder search using `memchr` (literal) or `regex`, skipping VCS/build dirs and binaries.
pub fn search_folder(root: &Path, opts: &SearchOptions) -> Result<Vec<SearchMatch>, String> {
    if opts.query.is_empty() {
        return Ok(Vec::new());
    }
    let re = if opts.use_regex {
        let pat = if opts.case_sensitive {
            opts.query.clone()
        } else {
            format!("(?i){}", opts.query)
        };
        Some(Regex::new(&pat).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let needle_lower = (!opts.case_sensitive && !opts.use_regex).then(|| opts.query.to_lowercase());
    let finder = (opts.case_sensitive && !opts.use_regex)
        .then(|| memchr::memmem::Finder::new(opts.query.as_bytes()));

    let mut results = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if results.len() >= opts.max_results {
                return Ok(results);
            }
            let path = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if matches!(name, ".git" | "target" | "node_modules" | ".hg" | ".svn") {
                        continue;
                    }
                }
                stack.push(path);
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                if meta.len() > opts.max_file_bytes {
                    continue;
                }
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            // Skip likely binary files (NUL in first 4 KB)
            if bytes.iter().take(4096).any(|&b| b == 0) {
                continue;
            }
            let Ok(text) = std::str::from_utf8(&bytes) else {
                continue;
            };
            for (line_idx, line) in text.lines().enumerate() {
                let col_byte = if let Some(ref rx) = re {
                    rx.find(line).map(|m| m.start())
                } else if let Some(ref f) = finder {
                    f.find(line.as_bytes())
                } else if let Some(ref nl) = needle_lower {
                    line.to_lowercase().find(nl.as_str())
                } else {
                    None
                };
                if let Some(cb) = col_byte {
                    let preview = if line.len() > 240 {
                        let end = line.floor_char_boundary(240);
                        format!("{}…", &line[..end])
                    } else {
                        line.to_owned()
                    };
                    results.push(SearchMatch {
                        path: path.clone(),
                        line: line_idx,
                        col: line.get(..cb).map(|s| s.chars().count()).unwrap_or(0),
                        line_text: preview,
                    });
                    if results.len() >= opts.max_results {
                        return Ok(results);
                    }
                }
            }
        }
    }
    Ok(results)
}
