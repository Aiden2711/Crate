use std::collections::BTreeMap;
use std::path::Path;

/// Gutter marker derived from `git diff -U0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitLineMark {
    Added,
    Modified,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBlameInfo {
    pub hash: String,
    pub author: String,
    pub summary: String,
}

/// Parse unified diff (`git diff -U0`) hunk headers into 0-based line markers.
pub fn parse_diff_hunks(diff_output: &str) -> BTreeMap<usize, GitLineMark> {
    let mut marks = BTreeMap::new();
    for line in diff_output.lines() {
        let Some(rest) = line.strip_prefix("@@ -") else {
            continue;
        };
        let Some(end) = rest.find(" @@") else {
            continue;
        };
        let header = &rest[..end];
        let mut parts = header.split(" +");
        let Some(old_part) = parts.next() else { continue };
        let Some(new_part) = parts.next() else { continue };

        let (_, old_count) = parse_range(old_part);
        let (new_start_1, new_count) = parse_range(new_part);

        if new_count == 0 {
            let line0 = new_start_1.saturating_sub(1);
            marks.insert(line0, GitLineMark::Deleted);
        } else {
            let kind = if old_count == 0 {
                GitLineMark::Added
            } else {
                GitLineMark::Modified
            };
            let start0 = new_start_1.saturating_sub(1);
            for offset in 0..new_count {
                marks.insert(start0 + offset, kind);
            }
        }
    }
    marks
}

fn parse_range(s: &str) -> (usize, usize) {
    match s.split_once(',') {
        Some((a, b)) => (a.parse().unwrap_or(1), b.parse().unwrap_or(1)),
        None => (s.parse().unwrap_or(1), 1),
    }
}

/// Parse `git blame -L <line>,<line> --porcelain` output for a single line.
pub fn parse_blame_porcelain(output: &str) -> Option<GitBlameInfo> {
    let mut lines = output.lines();
    let header = lines.next()?;
    let full_hash = header.split_whitespace().next()?;
    if full_hash.len() < 7 || !full_hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut author = String::new();
    let mut summary = String::new();
    for line in lines {
        if let Some(a) = line.strip_prefix("author ") {
            author = a.trim().to_owned();
        } else if let Some(s) = line.strip_prefix("summary ") {
            summary = s.trim().to_owned();
        }
    }
    Some(GitBlameInfo {
        hash: full_hash[..7].to_owned(),
        author,
        summary,
    })
}

/// Query `git diff -U0` for `file_path`. Returns empty map outside a git repo or if git is missing.
pub fn git_line_markers(file_path: &Path) -> BTreeMap<usize, GitLineMark> {
    let Some(dir) = file_path.parent() else {
        return BTreeMap::new();
    };
    let Ok(out) = crate::command("git")
        .current_dir(dir)
        .args(["diff", "-U0", "--no-color", "HEAD", "--"])
        .arg(file_path)
        .output()
    else {
        return BTreeMap::new();
    };
    if !out.status.success() {
        return BTreeMap::new();
    }
    parse_diff_hunks(&String::from_utf8_lossy(&out.stdout))
}

/// Query `git blame` for a single 0-based line in `file_path`.
pub fn git_blame_line(file_path: &Path, line_0based: usize) -> Option<GitBlameInfo> {
    let dir = file_path.parent()?;
    let l1 = line_0based + 1;
    let out = crate::command("git")
        .current_dir(dir)
        .args(["blame", "-L", &format!("{l1},{l1}"), "--porcelain", "--"])
        .arg(file_path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_blame_porcelain(&String::from_utf8_lossy(&out.stdout))
}
