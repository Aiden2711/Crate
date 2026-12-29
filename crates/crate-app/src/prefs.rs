//! Crate's own small settings file: recent files and interface toggles, one `key=value` per line.

use std::fs;
use std::path::{Path, PathBuf};

const MAX_RECENT: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    file: Option<PathBuf>,
    pub recent: Vec<PathBuf>,
    pub show_welcome: bool,
    pub show_status: bool,
    pub show_minimap: bool,
    /// Kate's Dynamic Word Wrap.
    pub wrap: bool,
    pub dark: bool,
    pub show_menubar: bool,
    pub show_toolbar: bool,
    pub show_tabs: bool,
    /// Kate's Navigation Bar, above the text.
    pub show_path: bool,
    pub show_sidebars: bool,
    /// The whole path of the file in the window's title.
    pub title_path: bool,
    /// Tool views whose button is not shown.
    pub hidden_buttons: Vec<String>,
}

impl Prefs {
    /// `persist: false` never touches the disk (self-test runs).
    pub fn load(persist: bool) -> Self {
        let file = if persist { config_dir().map(|d| d.join("crate").join("crate.conf")) } else { None };
        let text = file.as_deref().and_then(|f| fs::read_to_string(f).ok()).unwrap_or_default();
        let mut prefs = Self::parse(&text);
        prefs.file = file;
        prefs
    }

    fn parse(text: &str) -> Self {
        let mut p = Self {
            file: None,
            recent: Vec::new(),
            show_welcome: true,
            show_status: false,
            show_minimap: true,
            wrap: true,
            dark: true,
            show_menubar: true,
            show_toolbar: true,
            show_tabs: true,
            show_path: true,
            show_sidebars: true,
            title_path: false,
            hidden_buttons: Vec::new(),
        };
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match key {
                "recent" => p.recent.push(PathBuf::from(value)),
                "hidden_button" => p.hidden_buttons.push(value.to_owned()),
                _ => {
                    if let Some((_, flag)) = p.flags().into_iter().find(|(name, _)| *name == key) {
                        *flag = value == "1";
                    }
                }
            }
        }
        p
    }

    /// The settings that are either on or off.
    fn flags(&mut self) -> [(&'static str, &mut bool); 11] {
        [
            ("show_welcome", &mut self.show_welcome),
            ("show_status", &mut self.show_status),
            ("show_minimap", &mut self.show_minimap),
            ("wrap", &mut self.wrap),
            ("dark", &mut self.dark),
            ("show_menubar", &mut self.show_menubar),
            ("show_toolbar", &mut self.show_toolbar),
            ("show_tabs", &mut self.show_tabs),
            ("show_path", &mut self.show_path),
            ("show_sidebars", &mut self.show_sidebars),
            ("title_path", &mut self.title_path),
        ]
    }

    fn serialize(&self) -> String {
        let mut out: String = self.clone().flags().iter().map(|(name, on)| format!("{name}={}\n", u8::from(**on))).collect();
        for button in &self.hidden_buttons {
            out.push_str(&format!("hidden_button={button}\n"));
        }
        for r in &self.recent {
            out.push_str(&format!("recent={}\n", r.display()));
        }
        out
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(file, self.serialize())
    }

    pub fn add_recent(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|r| r != &path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }
}

fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    }
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| home_dir().map(|h| h.join(".config")))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// `name [path]`, the way Kate lists recent documents.
pub fn recent_label(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("{name} [{}]", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_and_recent_order() {
        let mut p = Prefs::parse("");
        assert!(p.show_welcome && !p.show_status);
        let dir = std::env::temp_dir();
        for i in 0..12 {
            p.add_recent(&dir.join(format!("f{i}=x.md")));
        }
        p.add_recent(&dir.join("f5=x.md"));
        p.show_welcome = false;
        p.title_path = true;
        p.hidden_buttons = vec!["Git".into()];
        assert_eq!(p.recent.len(), MAX_RECENT);
        assert_eq!(p.recent[0], dir.join("f5=x.md"));
        assert_eq!(p.recent.iter().filter(|r| r.ends_with("f5=x.md")).count(), 1);
        assert_eq!(Prefs::parse(&p.serialize()), p);
    }
}
