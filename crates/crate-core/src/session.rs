use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Lossless INI representation preserving exact Kate `.katesession` section names and unknown keys
/// so sessions round-trip seamlessly with upstream Kate (`KConfig::SimpleConfig`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KateSessionIni {
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
    /// Ordered list of sections seen on load to minimize diffs against Kate.
    section_order: Vec<String>,
}

impl KateSessionIni {
    pub fn parse(input: &str) -> Self {
        let mut ini = Self::default();
        let mut current: Option<String> = None;

        for raw_line in input.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix('[') {
                if let Some(end) = rest.rfind(']') {
                    let name = rest[..end].to_owned();
                    ini.ensure_section(&name);
                    current = Some(name);
                    continue;
                }
            }
            if let (Some(sec), Some(eq)) = (&current, line.find('=')) {
                let key = line[..eq].trim_end().to_owned();
                let val = line[eq + 1..].to_owned();
                ini.sections.entry(sec.clone()).or_default().insert(key, val);
            }
        }
        ini
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        let content = fs::read_to_string(path)?;
        Ok(Self::parse(&content))
    }

    pub fn save_atomic(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("katesession.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(self.to_ini_string().as_bytes())?;
            f.sync_all()?;
        }
        if let Err(e) = fs::rename(&tmp, path) {
            if path.exists() {
                fs::remove_file(path)?;
                fs::rename(&tmp, path)?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn to_ini_string(&self) -> String {
        let mut out = String::new();
        let mut emitted = std::collections::HashSet::new();
        for name in &self.section_order {
            if let Some(kv) = self.sections.get(name) {
                emitted.insert(name.as_str());
                write_section(&mut out, name, kv);
            }
        }
        for (name, kv) in &self.sections {
            if !emitted.contains(name.as_str()) {
                write_section(&mut out, name, kv);
            }
        }
        out
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections.get(section)?.get(key).map(String::as_str)
    }

    pub fn set(&mut self, section: &str, key: &str, value: impl Into<String>) {
        self.ensure_section(section);
        self.sections
            .entry(section.to_owned())
            .or_default()
            .insert(key.to_owned(), value.into());
    }

    pub fn remove_section(&mut self, section: &str) {
        self.sections.remove(section);
        self.section_order.retain(|s| s != section);
    }

    fn ensure_section(&mut self, name: &str) {
        if !self.sections.contains_key(name) {
            self.sections.insert(name.to_owned(), BTreeMap::new());
            self.section_order.push(name.to_owned());
        }
    }

    /// High-level helper: list open document URLs in `[Document N]`.
    pub fn open_document_urls(&self) -> Vec<String> {
        let count: usize = self
            .get("Open Documents", "Count")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let mut urls = Vec::with_capacity(count);
        for i in 0..count {
            if let Some(u) = self.get(&format!("Document {i}"), "URL") {
                if !u.is_empty() {
                    urls.push(u.to_owned());
                }
            }
        }
        urls
    }

    /// Update `[Open Documents]` and `[Document N]` URLs while keeping existing unknown keys.
    pub fn set_open_documents(&mut self, docs: &[(String, Option<String>)]) {
        self.set("Open Documents", "Count", docs.len().to_string());
        for (i, (url, encoding)) in docs.iter().enumerate() {
            let sec = format!("Document {i}");
            self.set(&sec, "URL", url.clone());
            if let Some(enc) = encoding {
                self.set(&sec, "Encoding", enc.clone());
            }
        }
    }

    /// Read saved cursor `(line, col)` for a given viewspace document key.
    pub fn view_cursor(&self, viewspace_idx: usize, doc_key: &str) -> Option<(usize, usize)> {
        let sec = format!("MainWindow0-ViewSpace {viewspace_idx} {doc_key}");
        let line = self.get(&sec, "CursorLine")?.parse().ok()?;
        let col = self.get(&sec, "CursorColumn")?.parse().ok()?;
        Some((line, col))
    }

    pub fn set_view_cursor(&mut self, viewspace_idx: usize, doc_key: &str, line: usize, col: usize) {
        let sec = format!("MainWindow0-ViewSpace {viewspace_idx} {doc_key}");
        self.set(&sec, "CursorLine", line.to_string());
        self.set(&sec, "CursorColumn", col.to_string());
    }

    pub fn active_viewspace(&self) -> usize {
        self.get("MainWindow0", "Active ViewSpace")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
    }

    pub fn set_active_viewspace(&mut self, idx: usize) {
        self.set("Open MainWindows", "Count", "1");
        self.set("MainWindow0", "Active ViewSpace", idx.to_string());
    }
}

fn write_section(out: &mut String, name: &str, kv: &BTreeMap<String, String>) {
    out.push('[');
    out.push_str(name);
    out.push_str("]\n");
    for (k, v) in kv {
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    out.push('\n');
}

/// Percent-encode a Kate session name preserving `.` (matching `katesessionmanager.cpp`).
pub fn encode_session_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 12);
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out.push_str(".katesession");
    out
}

/// Decode a `.katesession` filename stem back into a human-readable name.
pub fn decode_session_name(filename: &str) -> String {
    let stem = filename.strip_suffix(".katesession").unwrap_or(filename);
    let bytes = stem.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Standard OS location for Kate's `.katesession` files so we interoperate directly.
pub fn kate_sessions_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("kate").join("sessions"))
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return Some(PathBuf::from(xdg).join("kate").join("sessions"));
        }
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("kate")
                .join("sessions"),
        )
    }
}

/// List named `.katesession` files present in `dir`.
pub fn list_sessions(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let fname = p.file_name()?.to_str()?;
            if fname.ends_with(".katesession") {
                Some((decode_session_name(fname), p))
            } else {
                None
            }
        })
        .collect();
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}
