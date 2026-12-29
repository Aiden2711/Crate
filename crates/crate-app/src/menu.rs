//! Kate's menus (`apps/lib/data/kateui.rc` and KTextEditor's `katepart5ui.rc`), entry by entry. What
//! Crate cannot do is shown greyed out, as Kate shows what does not apply.

use crate::commands::Cmd;
use crate::i18n::{t, tf};
use crate::icons::Icon;
use crate::panels::SEARCH_PLACES;
use crate::{App, BottomTab, LeftTab, Message};
use crate_core::buffer::{EncodingInfo, LineEnding};
use crate_core::find::FindMode;
use crate_syntax::LangId;
use iced::keyboard::key::Named;
use iced::keyboard::{Key, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuId {
    File,
    Edit,
    Selection,
    View,
    Go,
    Projects,
    Lsp,
    Sessions,
    Tools,
    Settings,
    Help,
    /// What a right click on the text opens.
    Context,
    /// Drop-down next to the toolbar's Open button.
    Recent,
    /// The Mode list of the Replace bar.
    SearchMode,
    /// Where Search in Files looks.
    SearchPlace,
}

pub const MENU_BAR: [(MenuId, &str); 11] = [
    (MenuId::File, "File"),
    (MenuId::Edit, "Edit"),
    (MenuId::Selection, "Selection"),
    (MenuId::View, "View"),
    (MenuId::Go, "Go"),
    (MenuId::Projects, "Projects"),
    (MenuId::Lsp, "LSP Client"),
    (MenuId::Sessions, "Sessions"),
    (MenuId::Tools, "Tools"),
    (MenuId::Settings, "Settings"),
    (MenuId::Help, "Help"),
];

/// What stands before an entry that is on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

pub struct Item {
    pub label: String,
    pub icon: Option<Icon>,
    /// In English, such as `Ctrl+Shift+N`.
    pub shortcut: &'static str,
    pub mark: Mark,
    pub action: Option<Message>,
    /// A submenu, empty when Crate has nothing to put in it.
    pub sub: Option<Vec<Entry>>,
}

pub enum Entry {
    Separator,
    Item(Item),
}

use Entry::Separator;

impl From<Item> for Entry {
    fn from(item: Item) -> Self {
        Entry::Item(item)
    }
}

fn named(label: String, action: Option<Message>) -> Item {
    Item { label, icon: None, shortcut: "", mark: Mark::None, action, sub: None }
}

fn item(label: &'static str, shortcut: &'static str, action: impl Into<Message>) -> Item {
    Item { shortcut, ..named(t(label).to_owned(), Some(action.into())) }
}

fn check(label: &'static str, shortcut: &'static str, on: bool, action: impl Into<Message>) -> Item {
    Item { mark: Mark::Check(on), ..item(label, shortcut, action) }
}

/// Something of Kate's that Crate cannot do.
fn grey(label: &'static str, shortcut: &'static str) -> Item {
    Item { shortcut, ..named(t(label).to_owned(), None) }
}

fn sub(label: &'static str, entries: Vec<Entry>) -> Item {
    Item { sub: Some(entries), ..named(t(label).to_owned(), None) }
}

impl Item {
    fn icon(self, icon: Icon) -> Self {
        Self { icon: Some(icon), ..self }
    }

    fn mark(self, mark: Mark) -> Self {
        Self { mark, ..self }
    }

    fn when(self, enabled: bool) -> Self {
        Self { action: self.action.filter(|_| enabled), ..self }
    }

    pub fn enabled(&self) -> bool {
        self.action.is_some() || self.sub.as_ref().is_some_and(|s| !s.is_empty())
    }
}

/// `vec!` of entries, given as items.
macro_rules! menu {
    ($($entry:expr),* $(,)?) => { vec![$(Entry::from($entry)),*] };
}

/// A shortcut as Kate writes it in the interface's language.
pub fn shortcut_text(shortcut: &str) -> String {
    let mut out = String::new();
    let mut rest = shortcut;
    for (name, translated) in [("Ctrl+", t("Ctrl")), ("Alt+", t("Alt")), ("Shift+", t("Shift"))] {
        // Kate's order, whatever order they were written in.
        if let Some(at) = rest.find(name).filter(|_| shortcut.contains(name)) {
            debug_assert_eq!(at, 0, "{shortcut}: write modifiers as Ctrl, Alt, Shift");
            out.push_str(translated);
            out.push('+');
            rest = &rest[name.len()..];
        }
    }
    out.push_str(match rest {
        "Ins" => t("Ins"),
        "Space" => t("Space"),
        "Left" => t("Left"),
        "Right" => t("Right"),
        "Up" => t("Up"),
        "Down" => t("Down"),
        "Tab" => t("Tab"),
        key => key,
    });
    out
}

/// Whether a key press is a shortcut's (last) key with its modifiers.
fn is_pressed(shortcut: &str, key: &Key, modifiers: Modifiers) -> bool {
    let mut rest = shortcut;
    let mut wanted = Modifiers::empty();
    for (name, modifier) in [("Ctrl+", Modifiers::CTRL), ("Alt+", Modifiers::ALT), ("Shift+", Modifiers::SHIFT)] {
        if let Some(r) = rest.strip_prefix(name) {
            (rest, wanted) = (r, wanted | modifier);
        }
    }
    if rest.is_empty() || modifiers & (Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT) != wanted {
        return false;
    }
    match key {
        Key::Character(c) => c.eq_ignore_ascii_case(rest),
        Key::Named(name) => match name {
            Named::ArrowLeft => rest == "Left",
            Named::ArrowRight => rest == "Right",
            Named::ArrowUp => rest == "Up",
            Named::ArrowDown => rest == "Down",
            Named::Tab => rest == "Tab",
            Named::Space => rest == "Space",
            Named::Insert => rest == "Ins",
            function => rest.starts_with('F') && rest.len() > 1 && format!("{function:?}") == rest,
        },
        Key::Unidentified => false,
    }
}

const LANGUAGES: [LangId; 10] = [
    LangId::PlainText,
    LangId::C,
    LangId::Cpp,
    LangId::JavaScript,
    LangId::Json,
    LangId::Markdown,
    LangId::Python,
    LangId::Rust,
    LangId::Toml,
    LangId::TypeScript,
];

/// The ways of reading a search, under Kate's names.
pub const SEARCH_MODES: [(FindMode, &str); 4] = [
    (FindMode::Plain, "Plain text"),
    (FindMode::WholeWords, "Whole words"),
    (FindMode::Escapes, "Escape sequences"),
    (FindMode::Regex, "Regular expression"),
];

/// Every tool view, in Kate's order, with the English name it goes by.
pub enum ToolView {
    Left(LeftTab),
    Bottom(BottomTab),
}

pub const TOOL_VIEWS: [(&str, ToolView); 9] = [
    ("Output", ToolView::Bottom(BottomTab::Output)),
    ("Diagnostics", ToolView::Bottom(BottomTab::Diagnostics)),
    ("Documents", ToolView::Left(LeftTab::Documents)),
    ("Search", ToolView::Bottom(BottomTab::Search)),
    ("Projects", ToolView::Left(LeftTab::Project)),
    ("Git", ToolView::Left(LeftTab::Git)),
    ("Project", ToolView::Bottom(BottomTab::Project)),
    ("Terminal", ToolView::Bottom(BottomTab::Terminal)),
    ("Symbol Outline", ToolView::Left(LeftTab::Symbols)),
];

impl App {
    /// The menu entry a key press belongs to: `Err` when Kate has one that does nothing now.
    pub fn shortcut(&self, key: &Key, modifiers: Modifiers) -> Option<Result<Message, ()>> {
        fn find(entries: Vec<Entry>, key: &Key, modifiers: Modifiers) -> Option<Result<Message, ()>> {
            entries.into_iter().find_map(|entry| match entry {
                Entry::Item(item) if is_pressed(item.shortcut, key, modifiers) => Some(item.action.ok_or(())),
                Entry::Item(Item { sub: Some(entries), .. }) => find(entries, key, modifiers),
                _ => None,
            })
        }
        MENU_BAR.iter().find_map(|&(id, _)| find(self.menu_entries(id), key, modifiers))
    }

    pub fn menu_entries(&self, id: MenuId) -> Vec<Entry> {
        let active = self.active_doc_id();
        let doc = active.and_then(|id| self.docs.get(id));
        let has_doc = doc.is_some();
        let has_file = doc.is_some_and(|d| d.path.is_some());
        let writable = doc.is_some_and(|d| !d.buffer.read_only);
        let has_sel = active.is_some_and(|id| self.active_selection_range(id).is_some());
        match id {
            MenuId::File => menu![
                item("New", "Ctrl+N", Message::NewDoc).icon(Icon::New),
                item("New Window", "Ctrl+Shift+N", Cmd::NewWindow).icon(Icon::WindowNew),
                Separator,
                item("Open...", "Ctrl+O", Message::OpenFileDialog).icon(Icon::Open),
                sub("Open Recent", self.menu_entries(MenuId::Recent)).icon(Icon::OpenRecent),
                sub("Open With", menu![item("Other Application...", "", Cmd::OpenWith).when(has_file).icon(Icon::OpenFolder)]),
                item("Open Folder...", "Ctrl+T, O", Message::OpenFolder).icon(Icon::OpenFolder),
                Separator,
                item("Save", "Ctrl+S", Message::SaveDoc).when(has_doc).icon(Icon::Save),
                item("Save As...", "Ctrl+Shift+S", Message::SaveDocAs).when(has_doc).icon(Icon::SaveAs),
                sub("Save As with Encoding...", vec![]).icon(Icon::SaveAs),
                item("Save Copy As...", "", Cmd::SaveCopy).when(has_doc).icon(Icon::SaveAs),
                item("Save All", "Ctrl+L", Message::SaveAll).when(has_doc).icon(Icon::SaveAll),
                Separator,
                item("Reload", "F5", Cmd::Reload).when(has_file).icon(Icon::Refresh),
                item("Reload All", "", Cmd::ReloadAll).when(has_doc),
                sub("Print/Export", menu![
                    grey("Print...", "Ctrl+P").icon(Icon::Print),
                    grey("Print Preview", "").icon(Icon::PrintPreview),
                    item("Export as HTML...", "", Cmd::ExportHtml).when(has_doc).icon(Icon::Export),
                ]),
                Separator,
                item("Close", "Ctrl+W", Cmd::Close).when(has_doc).icon(Icon::DocClose),
                item("Close Other", "", Cmd::CloseOthers).when(has_doc),
                item("Close All", "", Message::CloseAll).when(!self.docs.docs().is_empty()),
                item("Close Orphaned", "", Cmd::CloseOrphaned).when(has_doc),
                item("Close Window", "Ctrl+Shift+W", Message::Quit),
                Separator,
                sub("File Actions", menu![
                    item("Rename...", "", Cmd::Rename).when(has_file).icon(Icon::Rename),
                    grey("Delete", "").icon(Icon::Delete),
                    grey("Compare", ""),
                    Separator,
                    item("Copy Location", "", Cmd::CopyPath).when(has_file).icon(Icon::CopyPath),
                    item("Copy Filename", "", Cmd::CopyName).when(has_file).icon(Icon::Copy),
                    item("Open Containing Folder", "", Cmd::OpenContainingFolder).when(has_file).icon(Icon::OpenFolder),
                    grey("Properties", "").icon(Icon::Properties),
                ]),
                Separator,
                item("Quit", "Ctrl+Q", Message::Quit).icon(Icon::Exit),
            ],
            MenuId::Context => menu![
                item("Undo", "Ctrl+Z", Cmd::Undo).when(doc.is_some_and(|d| d.buffer.can_undo())).icon(Icon::Undo),
                item("Redo", "Ctrl+Shift+Z", Cmd::Redo).when(doc.is_some_and(|d| d.buffer.can_redo())).icon(Icon::Redo),
                Separator,
                item("Cut", "Ctrl+X", Cmd::Cut).when(writable && has_sel).icon(Icon::Cut),
                item("Copy", "Ctrl+C", Cmd::Copy).when(has_doc).icon(Icon::Copy),
                item("Paste", "Ctrl+V", Cmd::Paste).when(writable).icon(Icon::Paste),
                Separator,
                item("Select All", "Ctrl+A", Cmd::SelectAll).when(has_doc).icon(Icon::SelectAll),
                item("Deselect", "Ctrl+Shift+A", Message::Deselect).when(has_sel).icon(Icon::SelectNone),
                Separator,
                item("Toggle Comment", "Ctrl+/", Cmd::ToggleComment).when(writable && self.comment_mark().is_some()),
                item("Toggle Bookmark", "Ctrl+B", Message::ToggleBookmark).when(has_doc).icon(Icon::BookmarkNew),
            ],
            MenuId::Recent => {
                let mut v: Vec<Entry> = self
                    .prefs
                    .recent
                    .iter()
                    .map(|p| {
                        let name = p.file_name().unwrap_or_default().to_string_lossy();
                        let icon = if p.is_dir() { Icon::Folder } else { Icon::for_file(&name) };
                        named(crate::prefs::recent_label(p), Some(Message::OpenRecent(p.clone()))).icon(icon).into()
                    })
                    .collect();
                if v.is_empty() {
                    v.push(grey("No recent documents or projects", "").into());
                }
                v.push(Separator);
                v.push(item("Clear List", "", Message::ClearRecent).when(!self.prefs.recent.is_empty()).icon(Icon::ClearHistory).into());
                v
            }
            MenuId::SearchMode => SEARCH_MODES.iter().map(|&(mode, name)| named(t(name).to_owned(), Some(Cmd::Search(mode).into())).mark(Mark::Radio(self.find_mode == mode)).into()).collect(),
            MenuId::SearchPlace => SEARCH_PLACES.iter().map(|&(place, name)| named(t(name).to_owned(), Some(Cmd::Place(place).into())).mark(Mark::Radio(self.search_place == place)).into()).collect(),
            MenuId::Edit => {
                let find = has_doc && !self.find_query.is_empty();
                let vi = self.vi.enabled;
                menu![
                    item("Undo", "Ctrl+Z", Cmd::Undo).when(doc.is_some_and(|d| d.buffer.can_undo())).icon(Icon::Undo),
                    item("Redo", "Ctrl+Shift+Z", Cmd::Redo).when(doc.is_some_and(|d| d.buffer.can_redo())).icon(Icon::Redo),
                    Separator,
                    item("Cut", "Ctrl+X", Cmd::Cut).when(writable).icon(Icon::Cut),
                    item("Copy", "Ctrl+C", Cmd::Copy).when(has_doc).icon(Icon::Copy),
                    grey("Copy as HTML", "").icon(Icon::Copy),
                    item("Copy File Location", "", Cmd::CopyPath).when(has_file).icon(Icon::Copy),
                    item("Paste", "Ctrl+V", Cmd::Paste).when(writable).icon(Icon::Paste),
                    item("Paste From File", "", Cmd::PasteFile).when(writable),
                    item("Swap with Clipboard Contents", "", Cmd::SwapClipboard).when(writable),
                    grey("Clipboard History Paste", "Ctrl+Alt+Shift+V"),
                    Separator,
                    sub("Input Modes", menu![
                        item("Switch to Next Input Mode", "Ctrl+Alt+V", Message::ToggleViMode),
                        Separator,
                        item("Normal", "", Cmd::ViMode(false)).mark(Mark::Radio(!vi)),
                        item("Vi Input Mode", "", Cmd::ViMode(true)).mark(Mark::Radio(vi)),
                    ]),
                    check("Overwrite Mode", "Ins", self.overwrite, Cmd::Overwrite).when(has_doc),
                    check("Read Only Mode", "", has_doc && !writable, Cmd::ReadOnly).when(has_doc),
                    Separator,
                    item("Find...", "Ctrl+F", Message::ToggleFind(false)).when(has_doc).icon(Icon::Find),
                    sub("Find Variants", menu![
                        item("Find Next", "F3", Message::FindNext).when(find).icon(Icon::Down),
                        item("Find Previous", "Shift+F3", Message::FindPrev).when(find).icon(Icon::Up),
                        item("Find Selected", "Ctrl+H", Cmd::FindSelected(true)).when(has_doc),
                        item("Find Selected Backwards", "Ctrl+Shift+H", Cmd::FindSelected(false)).when(has_doc),
                    ]),
                    item("Replace...", "Ctrl+R", Message::ToggleFind(true)).when(has_doc).icon(Icon::FindReplace),
                    Separator,
                    item("Find in Files", "Ctrl+Shift+F", Message::ShowBottom(BottomTab::Search)).icon(Icon::Find),
                    sub("Find in Files Variants", menu![
                        item("Go to Next Match", "F6", Cmd::NextHit(true)).when(!self.search_results.is_empty()),
                        item("Go to Previous Match", "Shift+F6", Cmd::NextHit(false)).when(!self.search_results.is_empty()),
                        grey("Find in Files (in a New Tab)", ""),
                        grey("Cut Matching Lines", "").icon(Icon::Cut),
                        item("Copy Matching Lines", "", Cmd::CopyHits).when(!self.search_results.is_empty()).icon(Icon::Copy),
                    ]),
                ]
            }
            MenuId::Selection => menu![
                item("Select All", "Ctrl+A", Cmd::SelectAll).when(has_doc).icon(Icon::SelectAll),
                item("Deselect", "Ctrl+Shift+A", Message::Deselect).when(has_sel).icon(Icon::SelectNone),
                grey("Block Selection Mode", "Ctrl+Shift+B").mark(Mark::Check(false)),
                Separator,
                item("Toggle Comment", "Ctrl+/", Cmd::ToggleComment).when(writable && self.comment_mark().is_some()),
                item("Join Lines", "Ctrl+J", Cmd::JoinLines).when(writable),
                sub("Capitalization", menu![
                    item("Uppercase", "Ctrl+U", Cmd::Uppercase).when(writable).icon(Icon::Uppercase),
                    item("Lowercase", "Ctrl+Shift+U", Cmd::Lowercase).when(writable).icon(Icon::Lowercase),
                    item("Capitalize", "Ctrl+Alt+U", Cmd::Capitalize).when(writable).icon(Icon::Capitalize),
                ]),
                Separator,
                item("Clean Indentation", "", Cmd::CleanIndent).when(writable),
                item("Convert Indentation to Spaces", "", Cmd::IndentToSpaces).when(writable),
                item("Convert Indentation to Tabs", "", Cmd::IndentToTabs).when(writable),
                grey("Format Indentation", ""),
                grey("Align On...", ""),
                grey("Apply Word Wrap", ""),
                Separator,
                item("Add Caret above Cursor", "Ctrl+Alt+Up", Cmd::AddCaret(false)).when(has_doc),
                item("Add Caret below Cursor", "Ctrl+Alt+Down", Cmd::AddCaret(true)).when(has_doc),
                item("Add Cursors to Line Ends", "Alt+Shift+I", Cmd::CaretsAtLineEnds).when(has_doc),
                item("Find and Select Next Occurrence", "Alt+J", Cmd::Occurrences(false)).when(has_doc),
                item("Find and Select All Occurrences", "Ctrl+Alt+Shift+J", Cmd::Occurrences(true)).when(has_doc),
            ],
            MenuId::View => {
                let views = |entry: fn(&App, &'static str, &ToolView) -> Item| TOOL_VIEWS.iter().map(move |(name, view)| Entry::from(entry(self, name, view)));
                let mut tool_views = menu![
                    check("Show Sidebars", "Ctrl+Alt+Shift+F", self.prefs.show_sidebars, Cmd::ToggleSidebars),
                    item("Hide All Tool Views", "", Cmd::HideToolViews),
                    Separator,
                ];
                tool_views.extend(views(|app, name, view| {
                    let (on, action) = match *view {
                        ToolView::Left(tab) => (app.left == Some(tab), Message::ToggleLeft(tab)),
                        ToolView::Bottom(tab) => (app.bottom == Some(tab), Message::ToggleBottom(tab)),
                    };
                    named(tf("Show {}", &[&t(name)]), Some(action)).mark(Mark::Check(on))
                }));
                let buttons = views(|app, name, _| {
                    named(tf("Show {} Button", &[&t(name)]), Some(Cmd::ToggleButton(name).into())).mark(Mark::Check(app.shows_button(name)))
                });
                let focus = views(|_, name, view| {
                    let action = match *view {
                        ToolView::Left(tab) => Cmd::ShowLeft(tab).into(),
                        ToolView::Bottom(tab) => Message::ShowBottom(tab),
                    };
                    named(tf("Focus {}", &[&t(name)]), Some(action))
                });
                menu![
                    sub("Split View", self.split_menu(has_doc)),
                    Separator,
                    sub("Tool Views", tool_views),
                    sub("Sidebar Buttons", buttons.collect()),
                    sub("Focus Toolview", focus.collect()),
                    sub("Windows", menu![named(self.title(), Some(Message::Wake))]),
                    Separator,
                    item("Enlarge Font", "Ctrl++", Message::Zoom(1.0)).icon(Icon::ZoomIn),
                    item("Shrink Font", "Ctrl+-", Message::Zoom(-1.0)).icon(Icon::ZoomOut),
                    item("Reset Font Size", "Ctrl+0", Cmd::ZoomReset).icon(Icon::ZoomReset),
                    Separator,
                    sub("Word Wrap", menu![
                        check("Dynamic Word Wrap", "F10", self.prefs.wrap, Message::ToggleWordWrap).icon(Icon::TextWrap),
                        sub("Dynamic Word Wrap Indicators", vec![]),
                        grey("Static Word Wrap", "").mark(Mark::Check(false)),
                        grey("Show Static Word Wrap Marker", "").mark(Mark::Check(false)),
                    ]),
                    sub("Borders", menu![
                        grey("Show Icon Border", "").mark(Mark::Check(false)),
                        grey("Show Line Numbers", "").mark(Mark::Check(true)),
                        grey("Show Scrollbar Marks", "").mark(Mark::Check(false)),
                        check("Show Scrollbar Mini-Map", "", self.prefs.show_minimap, Message::ToggleMinimap),
                    ]),
                    Separator,
                    sub("Code Folding", menu![
                        grey("Show Folding Markers", "").mark(Mark::Check(false)),
                        Separator,
                        item("Toggle Current Node", "", Cmd::Fold(crate::folding::Fold::Node)).when(has_doc),
                        item("Toggle Contained Nodes", "", Cmd::Fold(crate::folding::Fold::Contained)).when(has_doc),
                        Separator,
                        item("Fold Toplevel Nodes", "", Cmd::Fold(crate::folding::Fold::Toplevel)).when(has_doc),
                        item("Unfold Toplevel Nodes", "", Cmd::Fold(crate::folding::Fold::UnfoldToplevel)).when(has_doc),
                    ]),
                    Separator,
                    grey("Auto Reload Document", "").mark(Mark::Check(false)),
                    grey("Show Non-Printable Spaces", "").mark(Mark::Check(false)),
                    Separator,
                    check("Full Screen Mode", "F11", self.fullscreen, Cmd::FullScreen).icon(Icon::FullScreen),
                    grey("Force RTL Direction", "").mark(Mark::Check(false)),
                ]
            }
            MenuId::Go => {
                let history = self.viewspaces.get(&self.active_vs).map(|v| &v.history);
                let marks = doc.is_some_and(|d| !d.buffer.marks().all().is_empty());
                let marked = doc.is_some_and(|d| !d.bookmarks.is_empty());
                let mut bookmarks = menu![
                    item("Toggle Bookmark", "Ctrl+B", Message::ToggleBookmark).when(has_doc).icon(Icon::BookmarkNew),
                    item("Clear All Bookmarks", "", Cmd::ClearBookmarks).when(marked).icon(Icon::BookmarkRemove),
                ];
                if let Some(d) = doc.filter(|_| marked) {
                    bookmarks.push(Separator);
                    bookmarks.extend(d.bookmarks.iter().map(|&line| {
                        let text: String = d.buffer.line_text(line).trim().chars().take(48).collect();
                        named(format!("{} - \"{text}\"", line + 1), Some(Message::JumpToLine(line))).into()
                    }));
                }
                menu![
                    item("Quick Open", "Ctrl+Alt+O", Message::ToggleQuickOpen).icon(Icon::QuickOpen),
                    item("Last Used Views", "Ctrl+Tab", Message::ToggleQuickOpen).icon(Icon::Right),
                    Separator,
                    item("Go to Line...", "Ctrl+G", Message::GotoLine).when(has_doc),
                    Separator,
                    item("Previous Document", "Alt+Up", Cmd::CycleDoc(-1)).when(has_doc).icon(Icon::Up),
                    item("Next Document", "Alt+Down", Cmd::CycleDoc(1)).when(has_doc).icon(Icon::Down),
                    item("Show Active Document", "", Cmd::ShowLeft(LeftTab::Documents)).when(has_doc).icon(Icon::Sync),
                    Separator,
                    item("Next Tab", "Alt+Right", Message::CycleTab(1)).when(has_doc).icon(Icon::Right),
                    item("Previous Tab", "Alt+Left", Message::CycleTab(-1)).when(has_doc).icon(Icon::Left),
                    Separator,
                    item("Go to Previous Location", "Ctrl+1", Message::HistoryBack).when(history.is_some_and(|h| h.can_go_back())).icon(Icon::Left),
                    item("Go to Next Location", "Ctrl+Shift+1", Message::HistoryForward).when(history.is_some_and(|h| h.can_go_forward())).icon(Icon::Right),
                    Separator,
                    item("Go to Previous Editing Location", "Ctrl+E", Cmd::EditPlace(false)).when(!self.edit_places.is_empty()).icon(Icon::Left),
                    item("Go to Next Editing Location", "Ctrl+Shift+E", Cmd::EditPlace(true)).when(!self.edit_places.is_empty()).icon(Icon::Right),
                    Separator,
                    item("Go to Previous Modified Line", "", Cmd::ModifiedLine(false)).when(marks).icon(Icon::Left),
                    item("Go to Next Modified Line", "", Cmd::ModifiedLine(true)).when(marks).icon(Icon::Right),
                    Separator,
                    item("Go to Matching Bracket", "Ctrl+6", Cmd::MatchingBracket(false)).when(has_doc),
                    item("Select to Matching Bracket", "Ctrl+Shift+6", Cmd::MatchingBracket(true)).when(has_doc),
                    Separator,
                    sub("Bookmarks", bookmarks).icon(Icon::Bookmark),
                ]
            }
            MenuId::Projects => menu![
                grey("Activate Previous Project", "Ctrl+Alt+Left").icon(Icon::Left),
                grey("Activate Next Project", "Ctrl+Alt+Right").icon(Icon::Right),
                Separator,
                item("Close Project", "", Cmd::CloseProject).when(self.project.is_some()).icon(Icon::TabClose),
                item("Close All Projects", "", Cmd::CloseProject).when(self.project.is_some()).icon(Icon::TabClose),
                grey("Close Orphaned Projects", "").icon(Icon::TabClose),
                Separator,
                grey("Project TODOs", "").icon(Icon::Todo),
            ],
            MenuId::Lsp => menu![
                grey("Go to Definition", ""),
                grey("Go to Declaration", ""),
                grey("Go to Type Definition", ""),
                grey("Find Implementations", ""),
                grey("Highlight", ""),
                grey("Symbol Info", ""),
                grey("Search and Go to Symbol", "Ctrl+Alt+P"),
                grey("Format", "Ctrl+T, F"),
                grey("Expand Selection", "Ctrl+2"),
                grey("Shrink Selection", "Ctrl+Shift+2"),
                Separator,
                grey("Close All Dynamic Reference Tabs", ""),
                Separator,
                item("Restart LSP Server", "", Cmd::RestartLsp).when(has_doc),
                item("Restart All LSP Servers", "", Cmd::RestartLsp).when(has_doc),
                Separator,
                sub("More options", vec![]),
            ],
            MenuId::Sessions => {
                let sessions = |most: usize| -> Vec<Entry> {
                    let open = |(name, path): &(String, _)| named(name.clone(), Some(Message::OpenSession(std::path::PathBuf::clone(path)))).mark(Mark::Radio(false)).into();
                    self.sessions.iter().take(most).map(open).collect()
                };
                menu![
                    item("New Session", "", Message::CloseAll).icon(Icon::New),
                    sub("Recent Sessions", sessions(10)).icon(Icon::OpenRecent),
                    sub("All Sessions", sessions(usize::MAX)).icon(Icon::Sessions),
                    item("Manage Sessions...", "", Message::ManageSessions).icon(Icon::ProjectInfo),
                    Separator,
                    item("Save Session", "", Cmd::SaveSession).icon(Icon::Save),
                    item("Save Session As...", "", Message::SaveSessionAs).icon(Icon::SaveAs),
                ]
            }
            MenuId::Tools => {
                let lang = active.and_then(|id| self.doc_langs.get(&id)).copied();
                let languages = || -> Vec<Entry> {
                    let one = |&l: &LangId| {
                        let name = if l == LangId::PlainText { t("Normal") } else { l.display_name() };
                        named(name.to_owned(), Some(Cmd::Language(l).into())).mark(Mark::Radio(lang == Some(l))).when(has_doc).into()
                    };
                    LANGUAGES.iter().map(one).collect()
                };
                let ending = |name: &str, eol| {
                    named(name.to_owned(), Some(Cmd::LineEnding(eol).into())).mark(Mark::Radio(doc.is_some_and(|d| d.buffer.eol == eol))).when(writable)
                };
                let bom = doc.is_some_and(|d| d.buffer.encoding == EncodingInfo::Utf8 { bom: true });
                let has_problems = doc.and_then(|d| d.url.as_ref()).and_then(|u| self.lsp_diagnostics.get(u)).is_some_and(|d| !d.is_empty());
                menu![
                    sub("Mode", languages()),
                    sub("Highlighting", languages()),
                    sub("Indentation", vec![]),
                    Separator,
                    sub("Encoding", vec![]),
                    check("Add Byte Order Mark (BOM)", "", bom, Cmd::ToggleBom).when(writable),
                    sub("End of Line", menu![
                        ending("UNIX", LineEnding::Lf),
                        ending("Windows/DOS", LineEnding::CrLf),
                        ending("Macintosh", LineEnding::Cr),
                    ]),
                    Separator,
                    item("Show Terminal Panel", "F4", Message::ToggleBottom(BottomTab::Terminal)).icon(Icon::Terminal),
                    item("Focus Terminal Panel", "Ctrl+Shift+F4", Message::ShowBottom(BottomTab::Terminal)).icon(Icon::Swap),
                    grey("Split Terminal Vertically", "").icon(Icon::Split),
                    grey("Split Terminal Horizontally", "").icon(Icon::SplitRows),
                    grey("New Terminal Tab", "").icon(Icon::TabNew),
                    grey("Pipe to Terminal", "").icon(Icon::Terminal),
                    item("Synchronize Terminal with Current Document", "", Cmd::SyncTerminal).when(has_file),
                    grey("Run Current Document", ""),
                    grey("Filter Through Command...", "Ctrl+\\"),
                    Separator,
                    sub("Scripts", vec![]).icon(Icon::Context),
                    Separator,
                    grey("Switch to Command Line", "F7"),
                    Separator,
                    grey("Invoke Code Completion", "Ctrl+Space"),
                    sub("Word Completion", menu![
                        item("Reuse Word Above", "Ctrl+8", Cmd::ReuseWord(false)).when(has_doc),
                        item("Reuse Word Below", "Ctrl+9", Cmd::ReuseWord(true)).when(has_doc),
                    ]),
                    Separator,
                    sub("Spelling", vec![]),
                    sub("External Tools", vec![]),
                    sub("Diagnostics View", menu![
                        grey("Quick Fix", "Ctrl+.").icon(Icon::QuickOpen),
                        item("Next Item", "Alt+Shift+Right", Cmd::Problem(true)).when(has_problems).icon(Icon::Right),
                        item("Previous Item", "Alt+Shift+Left", Cmd::Problem(false)).when(has_problems).icon(Icon::Left),
                        grey("Clear Diagnostics Filter", "Alt+Shift+C").icon(Icon::ClearAll),
                        grey("Show Hover Info", "").icon(Icon::ClearAll),
                    ]),
                    sub("Text to Speech", vec![]),
                ]
            }
            MenuId::Settings => {
                let dark = self.palette.is_dark;
                let scheme = |label, on, to_dark| item(label, "", Cmd::Dark(to_dark)).mark(Mark::Radio(on));
                menu![
                    sub("Application Style", vec![]).icon(Icon::Style),
                    sub("Window Color Scheme", menu![scheme("Breeze Dark", dark, true), scheme("Breeze Light", !dark, false)]).icon(Icon::Colors),
                    sub("Editor Color Theme", menu![scheme("Breeze Dark", dark, true), scheme("Breeze Light", !dark, false)]).icon(Icon::Colors),
                    Separator,
                    check("Show Menubar", "Ctrl+M", self.prefs.show_menubar, Cmd::ToggleMenubar).icon(Icon::ShowMenu),
                    sub("Toolbars Shown", menu![check("Main Toolbar", "", self.prefs.show_toolbar, Cmd::ToggleToolbar)]),
                    check("Show Statusbar", "", self.prefs.show_status, Message::ToggleStatusBar),
                    check("Show Tabs", "", self.prefs.show_tabs, Cmd::ToggleTabs),
                    check("Show Path in Titlebar", "", self.prefs.title_path, Cmd::ToggleTitlePath),
                    check("Show Navigation Bar", "", self.prefs.show_path, Cmd::ToggleNavigation),
                    Separator,
                    grey("Configure Language...", "").icon(Icon::Locale),
                    grey("Configure Keyboard Shortcuts...", "Ctrl+Alt+,").icon(Icon::Keyboard),
                    grey("Configure Toolbars...", "").icon(Icon::Configure),
                    named(tf("Configure {}...", &[&"Crate"]), Some(Cmd::Dialog(crate::Dialog::Configure).into())).icon(Icon::Configure).key("Ctrl+Shift+,"),
                ]
            }
            MenuId::Help => menu![
                named(tf("{} Handbook", &[&"Crate"]), Some(Message::OpenUrl(crate::URL_HANDBOOK))).icon(Icon::Handbook).key("F1"),
                grey("What's This?", "Shift+F1").icon(Icon::ContextHelp),
                grey("Find Action...", "Ctrl+Alt+I").icon(Icon::Find),
                Separator,
                item("Welcome Page", "", Message::ShowWelcome).icon(Icon::AppLogo),
                grey("Report Bug...", "").icon(Icon::ReportBug),
                Separator,
                item("Donate", "", Message::OpenUrl(crate::URL_DONATE)).icon(Icon::Donate),
                Separator,
                named(tf("About {}", &[&"Crate"]), Some(Cmd::Dialog(crate::Dialog::About).into())).icon(Icon::AppLogo),
                item("About KDE", "", Message::OpenUrl(crate::URL_KDE)).icon(Icon::KdeLogo),
            ],
        }
    }

    fn split_menu(&self, has_doc: bool) -> Vec<Entry> {
        let split = self.viewspaces.len() > 1;
        let several = self.viewspaces.get(&self.active_vs).is_some_and(|v| v.tabs.len() > 1);
        let beside = |label, icon, x, y| item(label, "", Cmd::SplitBeside(x, y)).when(split).icon(icon);
        let splitter = |label, x, y| item(label, "", Cmd::MoveSplitter(x, y)).when(split);
        menu![
            item("Previous Split View", "Shift+F8", Cmd::CycleSplit(-1)).when(split).icon(Icon::Left),
            item("Next Split View", "F8", Cmd::CycleSplit(1)).when(split).icon(Icon::Right),
            Separator,
            beside("Left Split View", Icon::Left, -1, 0),
            beside("Right Split View", Icon::Right, 1, 0),
            beside("Upward Split View", Icon::Up, 0, -1),
            beside("Downward Split View", Icon::Down, 0, 1),
            Separator,
            item("Split Vertical", "Ctrl+Shift+L", Message::SplitVertical).icon(Icon::Split),
            item("Split Horizontal", "Ctrl+Shift+T", Message::SplitHorizontal).icon(Icon::SplitRows),
            item("Move Document to New Vertical Split", "", Cmd::MoveToSplit(true)).when(has_doc && several).icon(Icon::Split),
            item("Move Document to New Horizontal Split", "", Cmd::MoveToSplit(false)).when(has_doc && several).icon(Icon::SplitRows),
            item("Toggle Orientation", "", Cmd::ToggleOrientation).when(split),
            Separator,
            item("Close Current View", "Ctrl+Shift+R", Message::CloseSplit).when(split).icon(Icon::ViewClose),
            item("Close Inactive Views", "", Cmd::CloseInactive).when(split).icon(Icon::ViewClose),
            Separator,
            grey("Hide Inactive Views", "").mark(Mark::Check(false)).icon(Icon::FullScreen),
            item("Toggle Scroll Synchronization", "", Cmd::SyncScroll).icon(Icon::Link),
            Separator,
            splitter("Move Splitter Left", -1, 0),
            splitter("Move Splitter Right", 1, 0),
            splitter("Move Splitter Up", 0, -1),
            splitter("Move Splitter Down", 0, 1),
        ]
    }
}

impl Item {
    fn key(self, shortcut: &'static str) -> Self {
        Self { shortcut, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_match_the_keys_pressed() {
        let key = |c: &str| Key::Character(c.into());
        let (ctrl, shift, alt) = (Modifiers::CTRL, Modifiers::SHIFT, Modifiers::ALT);
        assert!(is_pressed("Ctrl+N", &key("n"), ctrl));
        assert!(!is_pressed("Ctrl+N", &key("n"), ctrl | shift));
        assert!(is_pressed("Ctrl++", &key("+"), ctrl) && is_pressed("Ctrl+-", &key("-"), ctrl));
        assert!(is_pressed("Ctrl+Alt+Shift+V", &key("V"), ctrl | alt | shift));
        assert!(is_pressed("F3", &Key::Named(Named::F3), Modifiers::empty()));
        assert!(is_pressed("Shift+F3", &Key::Named(Named::F3), shift) && !is_pressed("F3", &Key::Named(Named::F4), Modifiers::empty()));
        assert!(is_pressed("Alt+Right", &Key::Named(Named::ArrowRight), alt));
        assert!(!is_pressed("", &Key::Named(Named::Enter), Modifiers::empty()));
        assert!(!is_pressed("F", &key("f"), ctrl));
    }
}
