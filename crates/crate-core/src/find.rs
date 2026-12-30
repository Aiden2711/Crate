use crate::buffer::{Cursor, TextBuffer};
use regex::{Captures, Regex};

/// How the text of a search is read, as in Kate's Mode list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FindMode {
    #[default]
    Plain,
    WholeWords,
    /// `\n`, `\t` and `\\` stand for a line break, a tab and a backslash.
    Escapes,
    Regex,
}

impl FindMode {
    /// What to search for, and whether it is a regular expression.
    pub fn pattern(self, query: &str) -> (String, bool) {
        match self {
            FindMode::Plain => (query.to_owned(), false),
            FindMode::WholeWords => {
                // A word boundary only where the query itself starts or ends in a word.
                let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
                let edge = |is: bool| if is { "\\b" } else { "" };
                let (start, end) = (edge(word(query.chars().next())), edge(word(query.chars().last())));
                (format!("{start}{}{end}", regex::escape(query)), true)
            }
            FindMode::Escapes => (unescape(query), false),
            FindMode::Regex => (query.to_owned(), true),
        }
    }

    /// The text put in place of a match.
    pub fn replacement(self, text: &str) -> String {
        match self {
            FindMode::Escapes => unescape(text),
            // Searched for with a regular expression, but the replacement is meant as typed.
            FindMode::WholeWords => text.replace('\\', "\\\\"),
            FindMode::Plain | FindMode::Regex => text.to_owned(),
        }
    }
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod mode_tests {
    use super::*;

    #[test]
    fn modes_read_the_query_their_way() {
        let found = |mode: FindMode, text: &str, query: &str| {
            let (pattern, regex) = mode.pattern(query);
            find_in_str(text, &pattern, true, regex).unwrap()
        };
        assert_eq!(found(FindMode::Plain, "a.b axb", "a.b"), [(0, 3)]);
        assert_eq!(found(FindMode::Regex, "a.b axb", "a.b"), [(0, 3), (4, 7)]);
        assert_eq!(found(FindMode::WholeWords, "cat concat (x)", "cat"), [(0, 3)]);
        assert_eq!(found(FindMode::WholeWords, "f(x) g", "(x)"), [(1, 4)]);
        assert_eq!(found(FindMode::Escapes, "a\tb", "\\t"), [(1, 2)]);
        assert_eq!(FindMode::Escapes.replacement("x\\ny\\\\n"), "x\ny\\n");
        assert_eq!(FindMode::Regex.replacement("\\n"), "\\n");
    }
}

fn compile(query: &str, case_sensitive: bool) -> Result<Regex, String> {
    let pat = if case_sensitive { query.to_owned() } else { format!("(?i){query}") };
    Regex::new(&pat).map_err(|e| e.to_string())
}

/// As Kate reads a replacement in Regex mode: `\0` to `\9` are what was captured, and `\n`, `\t`
/// and `\\` stand for a line break, a tab and a backslash.
fn expand(template: &str, found: &Captures<'_>) -> String {
    let mut out = String::new();
    let mut chars = template.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some(n @ '0'..='9') => out.push_str(found.get(n as usize - '0' as usize).map_or("", |m| m.as_str())),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

/// What goes in place of the match that starts at byte `start`.
pub fn replacement_at(buf: &TextBuffer, query: &str, template: &str, case_sensitive: bool, use_regex: bool, start: usize) -> String {
    let text = buf.text();
    let found = use_regex.then(|| compile(query, case_sensitive).ok()).flatten();
    found.as_ref().and_then(|re| re.captures_at(&text, start)).map_or_else(|| template.to_owned(), |c| expand(template, &c))
}

/// Find all `(start_byte, end_byte)` matches in a single buffer.
pub fn find_in_buffer(
    buf: &TextBuffer,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<Vec<(usize, usize)>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let text = buf.text();
    find_in_str(&text, query, case_sensitive, use_regex)
}

pub fn find_in_str(
    text: &str,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Result<Vec<(usize, usize)>, String> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    if use_regex {
        let re = compile(query, case_sensitive)?;
        return Ok(re.find_iter(text).map(|m| (m.start(), m.end())).collect());
    }
    if case_sensitive {
        let finder = memchr::memmem::Finder::new(query.as_bytes());
        return Ok(finder
            .find_iter(text.as_bytes())
            .map(|s| (s, s + query.len()))
            .collect());
    }
    // Case-insensitive literal search via regex::escape so UTF-8 byte offsets stay exact.
    let pat = format!("(?i){}", regex::escape(query));
    let re = Regex::new(&pat).map_err(|e| e.to_string())?;
    Ok(re.find_iter(text).map(|m| (m.start(), m.end())).collect())
}

/// Index of the next match starting at or after `from_byte` (wraps around to 0).
pub fn next_match_index(matches: &[(usize, usize)], from_byte: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    matches
        .iter()
        .position(|&(s, _)| s >= from_byte)
        .or(Some(0))
}

/// Index of the previous match starting strictly before `from_byte` (wraps to last).
pub fn prev_match_index(matches: &[(usize, usize)], from_byte: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    matches
        .iter()
        .rposition(|&(s, _)| s < from_byte)
        .or(Some(matches.len() - 1))
}

/// Replace all occurrences in `buf` as a **single undoable step**.
pub fn replace_all_in_buffer(
    buf: &mut TextBuffer,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    use_regex: bool,
    cursor_before: Cursor,
) -> Result<usize, String> {
    let matches = find_in_buffer(buf, query, case_sensitive, use_regex)?;
    if matches.is_empty() {
        return Ok(0);
    }
    let regex = if use_regex { Some(compile(query, case_sensitive)?) } else { None };
    let count = matches.len();
    let old = buf.text();
    let mut out = String::with_capacity(old.len());
    let mut last = 0usize;
    for (s, e) in matches {
        out.push_str(&old[last..s]);
        match regex.as_ref().and_then(|re| re.captures_at(&old, s)) {
            Some(found) => out.push_str(&expand(replacement, &found)),
            None => out.push_str(replacement),
        }
        last = e;
    }
    out.push_str(&old[last..]);
    let old_len = buf.len_bytes();
    buf.replace_all_text(&out, old_len, cursor_before);
    Ok(count)
}
