//! Breeze icons (see `assets/icons/LICENSE.md`), recolored to the active palette like KDE does.

use iced::widget::svg::{Handle, Svg};
use iced::Color;
use std::cell::RefCell;
use std::collections::HashMap;

macro_rules! icons {
    ($($variant:ident => $file:literal [$($size:tt)*]),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Icon { $($variant),* }

        impl Icon {
            /// The artwork, smallest first, each with the size in pixels it was drawn for.
            fn artwork(self) -> &'static [(&'static str, &'static str)] {
                match self {
                    $(Icon::$variant => &[
                        $((stringify!($size), include_str!(concat!("../assets/icons/", stringify!($size), "/", $file, ".svg")))),*
                    ]),*
                }
            }
        }
    };
}

icons! {
    AppLogo => "crate" [any],
    New => "document-new" [16 22 32],
    Open => "document-open" [16 22 32],
    Save => "document-save" [16 22 32],
    SaveAs => "document-save-as" [16 22 32],
    Undo => "edit-undo" [16 22 32],
    Redo => "edit-redo" [16 22 32],
    Left => "chevron-left" [any],
    Right => "chevron-right" [any],
    Down => "arrow-down" [16],
    Up => "arrow-up" [16 22 32],
    ClearAll => "edit-clear-all" [16 22],
    ClearHistory => "edit-clear-history" [16 22],
    QuickOpen => "quickopen" [16 22],
    Split => "view-split-left-right" [16 22],
    Output => "output_win" [16 22 32],
    Diagnostics => "dialog-warning" [16 22],
    Error => "data-error" [16 22],
    Find => "edit-find" [16 22],
    Project => "project-open" [16 22],
    ProjectInfo => "view-choose" [16],
    Documents => "folder-documents-symbolic" [16 22],
    Git => "git" [any],
    Symbols => "quickopen-class" [16 22],
    Terminal => "dialog-scripts" [16 22],
    TabClose => "tab-x" [any],
    Bookmark => "bookmarks" [16 22 32],
    Folder => "folder" [16 22 32],
    Refresh => "view-refresh" [16 22 32],
    Stop => "process-stop" [16 22],
    Markdown => "text-markdown" [16 22 32],
    Plain => "text-plain" [16 22 32],
    Json => "application-json" [16 22],
    Rust => "text-rust" [16 22 32],
    Python => "text-x-python" [16 22 32],
    C => "text-x-csrc" [16 22 32],
    Cpp => "text-x-cppsrc" [any],
    JavaScript => "application-javascript" [16 22 32],
    Toml => "application-toml" [16 22 32],
    Colors => "preferences-desktop-color" [22],
    ContextHelp => "help-contextual" [16],
    KdeLogo => "kde" [48],
    Tick => "tick" [any],
    WindowNew => "window-new" [16 22],
    OpenRecent => "document-open-recent" [16 22],
    OpenFolder => "document-open-folder" [16 22],
    SaveAll => "document-save-all" [16 22],
    DocClose => "document-close" [16 22],
    Exit => "application-exit" [16 22],
    Cut => "edit-cut" [16 22],
    Copy => "edit-copy" [16 22],
    Paste => "edit-paste" [16 22],
    FindReplace => "edit-find-replace" [16 22],
    SelectAll => "edit-select-all" [16 22],
    SelectNone => "edit-select-none" [16 22],
    Delete => "edit-delete" [16 22],
    Rename => "edit-rename" [16 22],
    CopyPath => "edit-copy-path" [16 22],
    ZoomIn => "zoom-in" [16 22],
    ZoomOut => "zoom-out" [16 22],
    ZoomReset => "zoom-original" [16 22],
    FullScreen => "view-fullscreen" [16 22],
    SplitRows => "view-split-top-bottom" [16 22],
    ViewClose => "view-close" [16 22],
    TabNew => "tab-new" [16 22],
    Context => "code-context" [16 22],
    Style => "preferences-desktop-theme-applications" [22],
    Keyboard => "input-keyboard" [16 22],
    Locale => "preferences-desktop-locale" [22],
    ShowMenu => "show-menu" [16 22],
    Configure => "configure" [16 22],
    Handbook => "help-contents" [16 22],
    ReportBug => "tools-report-bug" [16 22],
    Donate => "help-donate-eur" [16],
    ClearLocation => "edit-clear-locationbar-rtl" [16 22],
    Superscript => "format-text-superscript" [16 22],
    Uppercase => "format-text-uppercase" [16 22],
    Lowercase => "format-text-lowercase" [16 22],
    Capitalize => "format-text-capitalize" [16 22],
    Tree => "view-list-tree" [16 22],
    Filter => "view-filter" [16 22],
    Options => "settings-configure" [16 22],
    Commit => "vcs-commit" [16 22],
    Push => "vcs-push" [16 22],
    Pull => "vcs-pull" [16 22],
    Hamburger => "application-menu" [16 22],
    InsertText => "insert-text" [16 22],
    Swap => "document-swap" [16 22],
    Sessions => "document-multiple" [16 22],
    Print => "document-print" [16 22],
    PrintPreview => "document-print-preview" [16 22],
    Export => "document-export" [16 22],
    BookmarkNew => "bookmark-new" [16 22],
    BookmarkRemove => "bookmark-remove" [16 22],
    Properties => "dialog-object-properties" [16],
    Link => "link" [16 22],
    Todo => "view-pim-tasks" [16 22],
    TextWrap => "text-wrap" [16 22],
    Sync => "folder-sync" [16 22],
}

impl Icon {
    /// File-type icon, falling back to plain text for types Breeze or Crate has no icon for.
    pub fn for_file(name: &str) -> Self {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "md" | "markdown" => Icon::Markdown,
            "json" | "kateproject" => Icon::Json,
            "rs" => Icon::Rust,
            "py" => Icon::Python,
            "c" | "h" => Icon::C,
            "cpp" | "cc" | "cxx" | "hpp" => Icon::Cpp,
            "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" => Icon::JavaScript,
            "toml" => Icon::Toml,
            _ => Icon::Plain,
        }
    }
}

thread_local! {
    static HANDLES: RefCell<HashMap<(Icon, &'static str, [u8; 4]), Handle>> = RefCell::new(HashMap::new());
}

/// Square icon of `size`, with Breeze's text color replaced by `color`.
pub fn icon<'a>(which: Icon, size: f32, color: Color) -> Svg<'a> {
    Svg::new(handle(which, size, color)).width(size).height(size).opacity(color.a)
}

/// The icon's image for `size`, recoloured. Breeze draws small and large icons differently; like KDE,
/// take the artwork made for the number of screen pixels, or else the next larger.
pub fn handle(which: Icon, size: f32, color: Color) -> Handle {
    let pixels = (size * iced_tiny_skia::scroll::scale()).round() as u32;
    let artwork = which.artwork();
    let fits = |(made_for, _): &&(&str, &str)| made_for.parse().map_or(true, |made_for: u32| made_for >= pixels);
    let &(made_for, source) = artwork.iter().find(fits).unwrap_or(&artwork[artwork.len() - 1]);
    let rgba = color.into_rgba8();
    HANDLES.with(|cache| {
        cache
            .borrow_mut()
            .entry((which, made_for, rgba))
            .or_insert_with(|| {
                let hex = format!("#{:02x}{:02x}{:02x}", rgba[0], rgba[1], rgba[2]);
                Handle::from_memory(source.replace("#232629", &hex).into_bytes())
            })
            .clone()
    })
}
