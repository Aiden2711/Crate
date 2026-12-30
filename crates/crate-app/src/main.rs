#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// The program is Crate.exe.
#![allow(non_snake_case)]
mod i18n;
mod languages;
mod icons;
mod menu;
mod carets;
mod commands;
mod completion;
mod folding;
mod panels;
mod editor_view;
mod minimap;
mod prefs;
mod scroll;
mod terminal;
mod theme;
mod ui;
mod wrap;

use crate_core::buffer::Cursor;
use crate_core::config::EditorConfig;
use crate_core::ext_plugin::load_plugins_from_dir;
use crate_core::find::{find_in_buffer, next_match_index, prev_match_index, replace_all_in_buffer, replacement_at, FindMode};
use crate_core::fuzzy::fuzzy_match;
use crate_core::git::{git_blame_line, GitBlameInfo};
use crate_core::lsp::{default_lsp_for_language, LspClient, LspEvent};
use crate_core::plugin::{Diagnostic, KatePlugin, PluginCommandDef, PluginManifest, PluginRegistry};
use crate_core::project::KateProject;
use crate_core::search::{search_folder, SearchMatch, SearchOptions};
use crate_core::session::{kate_sessions_dir, list_sessions, KateSessionIni};
use crate_core::urlinfo::UrlInfo;
use crate_core::vi::{ViAction, ViMode, ViState};
use crate_core::workspace::{DocId, DocManager, SplitNode, SplitOrientation, ViewSpace, ViewSpaceId};
use crate_syntax::{HighlightSpan, LangId, SyntaxCache};
use iced::keyboard::{self, key::Named, Key, Modifiers};
use iced::mouse;
use iced::time;
use iced::widget::text_input;
use iced::{window, Event, Size, Subscription, Task, Theme};
use menu::MenuId;
use commands::Cmd;
use prefs::Prefs;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use terminal::TerminalPanel;
use theme::BreezePalette;

/// Lines highlighted at startup, before the window size is known.
const INITIAL_LINES: usize = 100;
/// 9 pt, Kate's default editor font size.
const DEFAULT_FONT_SIZE: f32 = 12.0;
const TOAST_DURATION: Duration = Duration::from_secs(5);
const URL_HOMEPAGE: &str = "https://kate-editor.org";
const URL_CONTRIBUTE: &str = "https://kate-editor.org/join-us";
const URL_HANDBOOK: &str = "https://docs.kde.org/?application=kate";
const URL_DONATE: &str = "https://kate-editor.org/donate";
const URL_KDE: &str = "https://kde.org";
const SESSION_AUTOSAVE_DEBOUNCE: Duration = Duration::from_secs(5);
const FIND_INPUT_ID: &str = "find-input";
const QUICK_OPEN_ID: &str = "quick-open-input";
const SEARCH_INPUT_ID: &str = "search-input";
const TERMINAL_INPUT_ID: &str = "terminal-input";
const AUTOSAVE_FILENAME: &str = "crate-last.katesession";

/// Last pointer position, as `f32` bits.
static MOUSE_X: AtomicU32 = AtomicU32::new(0);
static MOUSE_Y: AtomicU32 = AtomicU32::new(0);

/// How soon a second press at the same place makes a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

fn mouse_x() -> f32 {
    f32::from_bits(MOUSE_X.load(Ordering::Relaxed))
}

fn mouse_y() -> f32 {
    f32::from_bits(MOUSE_Y.load(Ordering::Relaxed))
}

/// The last press on the text: when, where, and whether it was the first, second or third there.
#[derive(Clone, Copy)]
struct Click {
    time: Instant,
    view: ViewSpaceId,
    doc: DocId,
    at: Cursor,
    count: u8,
    /// What it chose, which dragging on from it keeps.
    chosen: (Cursor, Cursor),
}

/// Tool views on the left sidebar, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    Documents,
    Project,
    Git,
    Symbols,
}

/// Tool views on the bottom bar, left to right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BottomTab {
    Output,
    Diagnostics,
    Search,
    Project,
    Terminal,
}

/// Boxes that open over the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Configure,
    About,
}

/// One visible row of the project tree.
#[derive(Debug, Clone)]
struct TreeRow {
    depth: usize,
    path: PathBuf,
    is_dir: bool,
}

#[derive(Debug, Clone)]
enum Message {
    EventOccurred(Event),
    Frame(Instant),
    ScaleFactor(f32),
    Tick,
    Wake,
    NewDoc,
    OpenFileDialog,
    SaveDoc,
    SelectDoc(DocId),
    CloseDoc(DocId),
    SplitVertical,
    SplitHorizontal,
    CloseSplit,
    LineMouseDown(ViewSpaceId, DocId, usize, usize),
    LineMouseDrag(ViewSpaceId, DocId, usize, usize),
    LineRightPress(ViewSpaceId, DocId, usize, usize),
    PickCompletion(usize),
    PasteText(Option<String>),
    ToggleLeft(LeftTab),
    ToggleBottom(BottomTab),
    ShowBottom(BottomTab),
    OpenMenu(Option<MenuId>),
    HoverMenu(MenuId),
    /// The pointer is on an entry: of which level of submenus, and which, if it opens one.
    HoverEntry(usize, Option<usize>),
    Command(Cmd),
    CloseDialog,
    /// Close the open menu, then run the chosen action.
    MenuPick(Box<Message>),
    /// Make this pane active, then run the action.
    InView(ViewSpaceId, Box<Message>),
    Shortcut(&'static str, Modifiers),
    Escape,
    SaveDocAs,
    SaveAll,
    CloseAll,
    Quit,
    Deselect,
    OpenRecent(PathBuf),
    ClearRecent,
    OpenFolder,
    ReloadProject,
    ToggleTreeDir(PathBuf),
    SaveSessionAs,
    ManageSessions,
    GotoLine,
    CycleTab(isize),
    HistoryBack,
    HistoryForward,
    Zoom(f32),
    ScrollTo(usize),
    ToggleWordWrap,
    ToggleStatusBar,
    ToggleMinimap,
    ShowWelcome,
    CloseWelcome,
    ToggleShowWelcome,
    ClearOutput,
    CopyOutput,
    OutputFilter(String),
    PanelFilter(String),
    DiagnosticsFilter(String),
    ToggleErrors,
    ToggleWarnings,
    ClearDiagnostics,
    SearchReplaceChanged(String),
    ToggleSearchCase,
    ToggleSearchRegex,
    OpenUrl(&'static str),
    ToggleQuickOpen,
    QuickOpenInput(String),
    QuickOpenAccept,
    ToggleFind(bool), // true = show replace row too
    CloseFind,
    FindQueryChanged(String),
    FindReplaceChanged(String),
    FindToggleCase,
    FindAll,
    FindNext,
    FindSubmit,
    FindPrev,
    ReplaceCurrent,
    ReplaceAll,
    SearchQueryChanged(String),
    RunSearch,
    OpenSearchHit(PathBuf, usize, usize),
    ToggleBookmark,
    JumpToLine(usize),
    ToggleViMode,
    ToggleTheme,
    TogglePlugin(String, bool),
    LoadExternalPlugins,
    ToggleLsp,
    TermInputChanged(String),
    TermRun,
    TermHistoryUp,
    TermHistoryDown,
    TermKill,
    OpenSession(PathBuf),
    Wheel(ViewSpaceId, mouse::ScrollDelta),
    QuickOpenDoc(DocId),
    CloseRequested,
    PromptSave,
    PromptDiscard,
}

enum GitUpdate {
    Blame(DocId, usize, Option<GitBlameInfo>),
    Status(Option<GitStatus>),
}

#[derive(Clone, Copy)]
struct SavePrompt {
    doc: DocId,
    quitting: bool,
}

struct GitStatus {
    branch: String,
    /// Two-letter porcelain state and path.
    files: Vec<(String, PathBuf)>,
}

struct BuiltinPlugin(PluginManifest);
impl KatePlugin for BuiltinPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.0
    }
}

fn register_builtin_plugins(reg: &mut PluginRegistry) {
    let defs = [
        ("bookmarks", "Bookmarks", "Gutter bookmarks and quick line navigation", true, "bookmarks.toggle", "Toggle Bookmark"),
        ("rainbow-parens", "Rainbow Parentheses", "Colorize nested brackets by depth", false, "rainbow.toggle", "Toggle Rainbow Brackets"),
        ("search", "Search in Files", "Fast memchr/regex folder search sidebar", true, "search.focus", "Search Folder"),
        ("filetree", "Documents Tree", "Open documents sidebar panel", true, "filetree.focus", "Focus Documents"),
        ("project", "Project Manager", ".kateproject/.kateproject.local loader", true, "project.focus", "Focus Project"),
        ("tabswitcher", "Tab Switcher", "Quick Open fuzzy switcher with :line:col", true, "quickopen.toggle", "Quick Open"),
    ];
    for (id, name, desc, enabled, cmd_id, cmd_title) in defs {
        reg.register(Box::new(BuiltinPlugin(PluginManifest {
            id: id.into(),
            name: name.into(),
            version: "0.1.0".into(),
            description: desc.into(),
            enabled_by_default: enabled,
            commands: vec![PluginCommandDef {
                id: cmd_id.into(),
                title: cmd_title.into(),
                shortcut: None,
            }],
        })));
    }
}

struct App {
    t0: Instant,
    self_test: bool,
    self_test_done: bool,
    self_test_frames: usize,
    /// Kate dims its colors while another window has the keyboard.
    window_focused: bool,
    palette: BreezePalette,
    docs: DocManager,
    doc_configs: BTreeMap<DocId, EditorConfig>,
    doc_langs: BTreeMap<DocId, LangId>,
    /// The snapshot each document's colours belong to, and the colours.
    hl_cache: BTreeMap<DocId, Vec<HighlightSpan>>,
    /// Text version, language and lines that `hl_cache` was computed for.
    maps: BTreeMap<ViewSpaceId, ui::Map>,
    /// The text each mini-map was last checked against, to tell when typing has paused.
    map_seen: BTreeMap<ViewSpaceId, u64>,
    hl_done: BTreeMap<DocId, (u64, LangId, usize, usize)>,
    syntax: SyntaxCache,
    row_cache: scroll::RowCache,
    depth_cache: scroll::DepthCache,
    split_root: SplitNode,
    viewspaces: BTreeMap<ViewSpaceId, ViewSpace>,
    active_vs: ViewSpaceId,
    next_vs_id: ViewSpaceId,
    left: Option<LeftTab>,
    bottom: Option<BottomTab>,
    menu: Option<MenuId>,
    /// The entries whose submenus are open, from the menu inwards.
    submenu: Vec<usize>,
    dialog: Option<Dialog>,
    /// Typing replaces what follows the cursor.
    overwrite: bool,
    fullscreen: bool,
    sync_scroll: bool,
    /// Where the text was changed, the latest last, and the one Go to Editing Location is at.
    edit_places: Vec<(DocId, Cursor)>,
    edit_at: usize,
    /// The match of Search in Files that was gone to.
    search_at: Option<usize>,
    save_prompt: Option<SavePrompt>,
    /// Documents whose changes the user chose to drop while closing.
    discarded: BTreeSet<DocId>,
    prefs: Prefs,
    window_size: Size,
    font_size: f32,
    /// Everything shown in the Output tool view.
    output: Vec<String>,
    toast_at: Option<Instant>,
    tree_expanded: BTreeSet<PathBuf>,
    tree_rows: Vec<TreeRow>,
    git_status: Option<GitStatus>,
    /// Document, revision and `(line, name)` entries of the symbol outline.
    symbols: Option<(DocId, usize, Vec<(usize, String)>)>,
    // Quick Open
    quick_open_open: bool,
    quick_open_query: String,
    // Single-file Find / Replace
    find_open: bool,
    find_show_replace: bool,
    find_query: String,
    find_replace: String,
    find_case_sensitive: bool,
    find_mode: FindMode,
    find_matches: Vec<(usize, usize)>,
    find_active_idx: Option<usize>,
    /// Document, edit serial and options that `find_matches` belongs to.
    find_key: Option<(DocId, u64, String, bool, FindMode)>,
    // Folder search
    search_query: String,
    search_replace: String,
    search_place: panels::SearchPlace,
    search_case: bool,
    search_regex: bool,
    /// The text of the filter below a left panel.
    left_filter: String,
    output_filter: String,
    diag_filter: String,
    hide_errors: bool,
    hide_warnings: bool,
    /// A folder was opened by hand, so its files are shown.
    folder_opened: bool,
    search_results: Vec<SearchMatch>,
    workspace_root: PathBuf,
    project: Option<(PathBuf, KateProject)>,
    sessions: Vec<(String, PathBuf)>,
    autosave_session_path: Option<PathBuf>,
    session_dirty_at: Option<Instant>,
    // External tools
    git_blame: Option<(DocId, usize, GitBlameInfo)>,
    git_tx: Sender<GitUpdate>,
    git_rx: Receiver<GitUpdate>,
    /// Tells the interface that a background result is waiting.
    wake: iced::futures::channel::mpsc::UnboundedSender<()>,
    lsp: Option<LspClient>,
    lsp_ready: bool,
    /// The state of each document the language server has last been told of.
    lsp_sent: std::collections::HashMap<DocId, u64>,
    lsp_diagnostics: BTreeMap<String, Vec<Diagnostic>>,
    terminal: TerminalPanel,
    // Mouse drag state
    dragging: Option<(ViewSpaceId, DocId)>,
    vi: ViState,
    plugins: PluginRegistry,
    status_msg: String,
    current_modifiers: Modifiers,
    last_click: Option<Click>,
    /// Where the context menu was asked for.
    context_at: (f32, f32),
    completion: Option<completion::Completion>,
    reuse: Option<completion::Reuse>,
}

impl App {
    fn new(self_test: bool, force_new: bool, initial_args: Vec<String>) -> (Self, Task<Message>) {
        let t0 = Instant::now();
        let workspace_root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let project = KateProject::find_upward(&workspace_root)
            .and_then(|p| KateProject::load_with_local(&p).ok().map(|proj| (p, proj)));
        let sessions_dir = kate_sessions_dir();
        let sessions = sessions_dir.as_deref().map(list_sessions).unwrap_or_default();
        let autosave_session_path = sessions_dir.map(|d| d.join(AUTOSAVE_FILENAME));

        let mut prefs = Prefs::load(!self_test);
        let mut docs = DocManager::new();
        let mut doc_configs = BTreeMap::new();
        let mut doc_langs = BTreeMap::new();
        let (wake, woken) = iced::futures::channel::mpsc::unbounded();
        let mut vs = ViewSpace::new(1);

        let mut args = initial_args;
        let plus_cursor = UrlInfo::parse_plus_line_arg(&mut args);
        let had_explicit_args = !args.is_empty();
        let mut opened_any = false;

        for arg in args {
            let info = UrlInfo::parse(&arg);
            if let Some(path) = info.local_path {
                let doc_id = if path.is_file() {
                    docs.open_path(path.clone()).ok()
                } else if !path.is_dir() {
                    Some(docs.open_new_at_path(path.clone()))
                } else {
                    None
                };
                if let Some(doc_id) = doc_id {
                    if path.is_file() {
                        prefs.add_recent(&path);
                    }
                    let lang = LangId::from_path(Some(&path));
                    doc_langs.insert(doc_id, lang);
                    if let Some(doc) = docs.get(doc_id) {
                        doc_configs.insert(doc_id, EditorConfig::resolve(Some(&path), &doc.buffer));
                    }
                    vs.open_doc(doc_id);
                    if let Some(c) = info.cursor.or(plus_cursor) {
                        if let Some(st) = vs.view_states.get_mut(&doc_id) {
                            st.cursor = c;
                            st.scroll_line = c.line.saturating_sub(10);
                            st.scroll_row = 0;
                        }
                    }
                    opened_any = true;
                }
            }
        }

        // Restore last auto-saved Kate session when launched with no file args and no --new/--self-test
        if !opened_any && !had_explicit_args && !force_new && !self_test {
            if let Some(sp) = &autosave_session_path {
                if sp.is_file() {
                    if let Ok(ini) = KateSessionIni::load(sp) {
                        for u in ini.open_document_urls() {
                            if let Some(path) = UrlInfo::parse(&u).local_path {
                                if path.is_file() {
                                    if let Ok(doc_id) = docs.open_path(path.clone()) {
                                        let lang = LangId::from_path(Some(&path));
                                        doc_langs.insert(doc_id, lang);
                                        if let Some(doc) = docs.get(doc_id) {
                                            doc_configs.insert(doc_id, EditorConfig::resolve(Some(&path), &doc.buffer));
                                        }
                                        vs.open_doc(doc_id);
                                        if let Some((line, col)) = ini.view_cursor(0, &u) {
                                            if let Some(st) = vs.view_states.get_mut(&doc_id) {
                                                st.cursor = Cursor::new(line, col);
                                                st.scroll_line = line.saturating_sub(10);
                                            }
                                        }
                                        opened_any = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if had_explicit_args && opened_any {
            let _ = prefs.save(); // reported on the next change if the folder is not writable
        }
        // With nothing to show, the pane has no document and draws the welcome page instead.
        if !opened_any && (force_new || !prefs.show_welcome) {
            let doc_id = docs.create_untitled();
            doc_langs.insert(doc_id, LangId::PlainText);
            if let Some(doc) = docs.get(doc_id) {
                doc_configs.insert(doc_id, EditorConfig::resolve(None, &doc.buffer));
            }
            vs.open_doc(doc_id);
        }

        let mut viewspaces = BTreeMap::new();
        viewspaces.insert(1, vs);

        let mut plugins = PluginRegistry::new();
        register_builtin_plugins(&mut plugins);
        let (git_tx, git_rx) = mpsc::channel();
        let terminal = TerminalPanel::new(workspace_root.clone());

        let mut app = Self {
                t0,
                self_test,
                self_test_done: false,
                self_test_frames: 0,
                window_focused: true,
                palette: if prefs.dark { BreezePalette::DARK } else { BreezePalette::LIGHT },
                docs,
                doc_configs,
                doc_langs,
                hl_cache: BTreeMap::new(),
                maps: BTreeMap::new(),
                map_seen: BTreeMap::new(),
                hl_done: BTreeMap::new(),
                syntax: SyntaxCache::default(),
                row_cache: Default::default(),
                depth_cache: Default::default(),
                split_root: SplitNode::Leaf(1),
                viewspaces,
                active_vs: 1,
                next_vs_id: 2,
                left: None,
                bottom: None,
                menu: None,
                submenu: Vec::new(),
                dialog: None,
                overwrite: false,
                fullscreen: false,
                sync_scroll: false,
                edit_places: Vec::new(),
                edit_at: 0,
                search_at: None,
                save_prompt: None,
                discarded: BTreeSet::new(),
                prefs,
                window_size: Size::new(1280.0, 800.0),
                font_size: DEFAULT_FONT_SIZE,
                output: Vec::new(),
                toast_at: None,
                tree_expanded: BTreeSet::new(),
                tree_rows: Vec::new(),
                git_status: None,
                symbols: None,
                quick_open_open: false,
                quick_open_query: String::new(),
                find_open: false,
                find_show_replace: false,
                find_query: String::new(),
                find_replace: String::new(),
                find_case_sensitive: false,
                find_mode: FindMode::Plain,
                find_matches: Vec::new(),
                find_active_idx: None,
                find_key: None,
                search_query: String::new(),
                search_replace: String::new(),
                search_place: Default::default(),
                search_case: false,
                search_regex: false,
                left_filter: String::new(),
                output_filter: String::new(),
                diag_filter: String::new(),
                hide_errors: false,
                hide_warnings: false,
                folder_opened: false,
                search_results: Vec::new(),
                workspace_root,
                project,
                sessions,
                autosave_session_path,
                session_dirty_at: None,
                git_blame: None,
                git_tx,
                git_rx,
                wake,
                lsp: None,
                lsp_ready: false,
                lsp_sent: Default::default(),
                lsp_diagnostics: BTreeMap::new(),
                terminal,
                dragging: None,
                vi: ViState::new(false),
                plugins,
                status_msg: "Ready".into(),
                current_modifiers: Modifiers::empty(),
                last_click: None,
                context_at: (0.0, 0.0),
                completion: None,
                reuse: None,
        };
        for id in app.doc_langs.keys().copied().collect::<Vec<_>>() {
            app.request_highlight(id);
        }
        (app, Task::run(woken, |()| Message::Wake))
    }

    fn active_doc_id(&self) -> Option<DocId> {
        self.viewspaces.get(&self.active_vs)?.active_doc
    }

    fn active_cursor(&self) -> Cursor {
        let Some(vs) = self.viewspaces.get(&self.active_vs) else {
            return Cursor::new(0, 0);
        };
        vs.active_doc
            .and_then(|d| vs.view_states.get(&d))
            .map(|s| s.cursor)
            .unwrap_or_default()
    }

    fn active_selection_range(&self, doc_id: DocId) -> Option<(usize, usize)> {
        let doc = self.docs.get(doc_id)?;
        let vs = self.viewspaces.get(&self.active_vs)?;
        let st = vs.view_states.get(&doc_id)?;
        let anchor = st.anchor?;
        if anchor == st.cursor {
            return None;
        }
        let a = doc.buffer.cursor_to_byte(anchor);
        let b = doc.buffer.cursor_to_byte(st.cursor);
        Some((a.min(b), a.max(b)))
    }

    fn clear_selection(&mut self, doc_id: DocId) {
        if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
            if let Some(st) = vs.view_states.get_mut(&doc_id) {
                st.anchor = None;
            }
        }
    }

    fn set_active_cursor(&mut self, doc_id: DocId, cursor: Cursor, record_history: bool, keep_selection: bool) {
        let clamped = self
            .docs
            .get(doc_id)
            .map(|d| d.buffer.clamp_cursor(cursor))
            .unwrap_or(cursor);
        let has_url = self.docs.get(doc_id).is_some_and(|d| d.url.is_some());
        let visible = self.visible_lines(self.active_vs);
        let active = self.active_vs;
        let mut top = None;
        if let Some(doc) = self.docs.get_mut(doc_id) {
            doc.buffer.reveal(clamped.line);
        }
        if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
            let st = vs.view_states.entry(doc_id).or_default();
            let origin = st.cursor;
            if keep_selection {
                if st.anchor.is_none() {
                    st.anchor = Some(st.cursor);
                }
            } else {
                st.anchor = None;
            }
            st.cursor = clamped;
            st.carets.clear();
            top = Some(st.scroll_line);
            if record_history {
                if origin.line.abs_diff(clamped.line) > visible {
                    // Remember where the jump started, so Back returns there.
                    vs.history.record(doc_id, origin, has_url, visible, false);
                }
                vs.history.record(doc_id, clamped, has_url, visible, false);
            }
        }
        self.reveal_cursor(active, doc_id);
        let now = self.viewspaces.get(&active).and_then(|v| v.view_states.get(&doc_id)).map(|s| s.scroll_line);
        if now != top {
            self.request_highlight(doc_id);
        }
    }

    fn request_highlight(&mut self, doc_id: DocId) {
        let Some(doc) = self.docs.get(doc_id) else { return };
        let lang = self.doc_langs.get(&doc_id).copied().unwrap_or(LangId::PlainText);
        if lang == LangId::PlainText {
            self.hl_cache.remove(&doc_id);
            self.hl_done.remove(&doc_id);
            return;
        }
        let scroll = self
            .viewspaces
            .values()
            .find_map(|vs| vs.view_states.get(&doc_id).map(|s| s.scroll_line))
            .unwrap_or(0);
        // Scrolling inside what is already coloured changes nothing.
        let serial = doc.buffer.serial();
        if let Some(&(done, of, from, to)) = self.hl_done.get(&doc_id) {
            if done == serial && of == lang && (from == 0 || scroll >= from + 5) && (scroll + INITIAL_LINES <= to || to >= doc.buffer.len_lines()) && scroll >= from {
                return;
            }
        }
        let start_line = scroll.saturating_sub(15);
        let hidden: usize = doc.buffer.folds().iter().map(|f| f.1 - f.0).sum();
        let end_line = (scroll + INITIAL_LINES + 30 + hidden).min(doc.buffer.len_lines());
        let start_byte = doc.buffer.line_to_byte(start_line);
        let end_byte = if end_line >= doc.buffer.len_lines() {
            doc.buffer.len_bytes()
        } else {
            doc.buffer.line_to_byte(end_line)
        };
        let spans = self.syntax.highlight(doc_id, lang, doc.buffer.rope(), start_byte..end_byte);
        self.hl_cache.insert(doc_id, spans);
        self.hl_done.insert(doc_id, (serial, lang, start_line, end_line));
    }

    /// Measures and draws tabs as wide as a document wants them.
    pub fn use_tabs_of(&self, doc_id: DocId) -> usize {
        let width = self.doc_configs.get(&doc_id).map_or(4, |c| c.tab_width);
        wrap::set_tab_width(width);
        width
    }

    fn refresh_doc_config(&mut self, doc_id: DocId) {
        if let Some(doc) = self.docs.get(doc_id) {
            let cfg = EditorConfig::resolve(doc.path.as_deref(), &doc.buffer);
            self.doc_configs.insert(doc_id, cfg);
        }
    }

    fn mark_session_dirty(&mut self) {
        if !self.self_test {
            self.session_dirty_at = Some(Instant::now());
        }
    }

    fn flush_session_if_needed(&mut self, force: bool) {
        let Some(dirty_at) = self.session_dirty_at else {
            return;
        };
        if !force && dirty_at.elapsed() < SESSION_AUTOSAVE_DEBOUNCE {
            return;
        }
        let Some(path) = self.autosave_session_path.clone() else {
            self.session_dirty_at = None;
            return;
        };
        if self.build_session().save_atomic(&path).is_ok() {
            self.session_dirty_at = None;
        }
    }

    fn build_session(&self) -> KateSessionIni {
        let mut ini = KateSessionIni::default();
        let open_docs: Vec<(String, Option<String>)> = self
            .docs
            .docs()
            .iter()
            .filter_map(|d| d.url.clone().map(|u| (u, Some(d.buffer.encoding.label().into()))))
            .collect();
        ini.set_open_documents(&open_docs);
        ini.set_active_viewspace(0);
        if let Some(vs) = self.viewspaces.get(&self.active_vs) {
            for doc in self.docs.docs() {
                if let (Some(url), Some(st)) = (&doc.url, vs.view_states.get(&doc.id)) {
                    ini.set_view_cursor(0, url, st.cursor.line, st.cursor.col);
                }
            }
        }
        ini
    }

    fn refresh_find_matches(&mut self) {
        if !self.find_open {
            self.find_key = None;
            self.find_matches.clear();
            self.find_active_idx = None;
            return;
        }
        self.search_document();
    }

    /// Looks for the query in the active document, unless that was done already.
    pub fn search_document(&mut self) {
        if self.find_query.is_empty() {
            self.find_key = None;
            self.find_matches.clear();
            self.find_active_idx = None;
            return;
        }
        let Some(doc_id) = self.active_doc_id() else { return };
        let Some(doc) = self.docs.get(doc_id) else { return };
        let key = (doc_id, doc.buffer.serial(), self.find_query.clone(), self.find_case_sensitive, self.find_mode);
        let found = if self.find_key.as_ref() == Some(&key) {
            // Finding nothing is a result too: searching again costs the same.
            Ok(std::mem::take(&mut self.find_matches))
        } else {
            let (pattern, regex) = self.find_mode.pattern(&self.find_query);
            find_in_buffer(&doc.buffer, &pattern, self.find_case_sensitive, regex)
        };
        match found {
            Ok(hits) => {
                self.find_key = Some(key);
                let cur_byte = doc.buffer.cursor_to_byte(self.active_cursor());
                self.find_active_idx = next_match_index(&hits, cur_byte);
                self.find_matches = hits;
            }
            Err(e) => {
                self.find_key = None;
                self.find_matches.clear();
                self.find_active_idx = None;
                self.status_msg = i18n::tf("Regex error: {}", &[&e]);
            }
        }
    }

    fn delete_selection_if_any(&mut self, doc_id: DocId) -> Option<Cursor> {
        let (s, e) = self.active_selection_range(doc_id)?;
        let cur = self.active_cursor();
        let doc = self.docs.get_mut(doc_id)?;
        doc.buffer.delete_range(s, e, cur);
        let nc = doc.buffer.byte_to_cursor(s);
        self.clear_selection(doc_id);
        Some(nc)
    }

    /// What one, two or three clicks at a place choose: the place, its word or its line.
    fn chosen_by_clicks(&self, doc_id: DocId, at: Cursor, count: u8) -> (Cursor, Cursor) {
        let Some(doc) = self.docs.get(doc_id) else { return (at, at) };
        match count {
            2 => doc.buffer.word_around(at).map_or((at, at), |(from, to)| (Cursor::new(at.line, from), Cursor::new(at.line, to))),
            3 => {
                let end = if at.line + 1 < doc.buffer.len_lines() { Cursor::new(at.line + 1, 0) } else { Cursor::new(at.line, doc.buffer.line_len(at.line)) };
                (Cursor::new(at.line, 0), end)
            }
            _ => (at, at),
        }
    }

    /// A left press on the text, at the place under the pointer.
    fn press_at(&mut self, vs_id: ViewSpaceId, doc_id: DocId, cur: Cursor) {
        self.active_vs = vs_id;
        // Alt+click puts a further cursor there, or takes away the one that is.
        if self.current_modifiers.alt() {
            let mut carets = self.carets(doc_id);
            match carets.iter().position(|c| c.1 == cur) {
                Some(i) if carets.len() > 1 => drop(carets.remove(i)),
                Some(_) => {}
                None => carets.insert(0, (None, cur)),
            }
            self.last_click = None;
            self.dragging = None;
            return self.set_carets(doc_id, carets);
        }
        let shift = self.current_modifiers.shift();
        let count = self
            .last_click
            .filter(|c| !shift && c.time.elapsed() < DOUBLE_CLICK && (c.view, c.doc) == (vs_id, doc_id))
            .filter(|c| c.at.line == cur.line && c.at.col.abs_diff(cur.col) <= 1)
            .map_or(1, |c| c.count % 3 + 1);
        let chosen = self.chosen_by_clicks(doc_id, cur, count);
        self.last_click = Some(Click { time: Instant::now(), view: vs_id, doc: doc_id, at: cur, count, chosen });
        if let Some(vs) = self.viewspaces.get_mut(&vs_id) {
            let st = vs.view_states.entry(doc_id).or_default();
            // Shift+click stretches the selection from where it started.
            st.carets.clear();
            (st.anchor, st.cursor) = if shift { (Some(st.anchor.unwrap_or(st.cursor)), cur) } else { (Some(chosen.0), chosen.1) };
        }
        self.dragging = Some((vs_id, doc_id));
    }

    /// The pointer moved with the button down.
    fn drag_to(&mut self, vs_id: ViewSpaceId, doc_id: DocId, cur: Cursor) {
        if self.dragging != Some((vs_id, doc_id)) {
            return;
        }
        // After a double or triple click, whole words or lines are taken.
        let unit = self.last_click.filter(|c| c.count > 1).map(|c| (c.chosen, self.chosen_by_clicks(doc_id, cur, c.count)));
        if let Some(vs) = self.viewspaces.get_mut(&vs_id) {
            let st = vs.view_states.entry(doc_id).or_default();
            match unit {
                Some(((from, to), (start, _))) if start < from => (st.anchor, st.cursor) = (Some(to), start),
                Some(((from, to), (_, end))) => (st.anchor, st.cursor) = (Some(from), end.max(to)),
                None => st.cursor = cur,
            }
        }
    }

    /// A right press on the text: opens the context menu there.
    fn right_press_at(&mut self, vs_id: ViewSpaceId, doc_id: DocId, cur: Cursor) {
        self.active_vs = vs_id;
        let inside = self.active_selection_range(doc_id).zip(self.docs.get(doc_id)).is_some_and(|((start, end), doc)| {
            let at = doc.buffer.cursor_to_byte(cur);
            start <= at && at <= end
        });
        if !inside {
            self.set_active_cursor(doc_id, cur, false, false);
        }
        self.dragging = None;
        self.menu = Some(MenuId::Context);
        self.submenu.clear();
        self.context_at = (mouse_x(), mouse_y());
    }

    /// The place in a document under the pointer, on a given row of a line.
    fn cursor_under_pointer(&self, vs_id: ViewSpaceId, doc_id: DocId, line: usize, row: usize) -> Cursor {
        let col = self.column_from_mouse_x(vs_id, doc_id, line, row, mouse_x());
        let cur = Cursor::new(line, col);
        self.docs.get(doc_id).map_or(cur, |d| d.buffer.clamp_cursor(cur))
    }

    /// Column under a window x coordinate, from the shaped line so wide characters are exact.
    fn column_from_mouse_x(&self, vs_id: ViewSpaceId, doc_id: DocId, line: usize, row: usize, mouse_x: f32) -> usize {
        let Some(doc) = self.docs.get(doc_id) else { return 0 };
        let line = line.min(doc.buffer.len_lines().saturating_sub(1));
        let rows = self.line_rows(vs_id, doc_id, doc, line);
        let row = row.min(rows.len() - 1);
        let text = Self::row_text(doc.buffer.line(line), &rows, row, 4096);
        let left = self.view_rect(vs_id).x + ui::gutter_width(doc.buffer.len_lines(), self.font_size, self.is_code(doc_id)) + ui::text_gap(self.is_code(doc_id));
        let indent = rows[row].indent as f32 * ui::cell_width(self.font_size);
        let col = rows[row].ch + ui::column_at(&text, self.font_size, (mouse_x - left - indent).max(0.0));
        // The end of a wrapped row is the start of the next one.
        rows.get(row + 1).map_or(col, |next| col.min(next.ch - 1))
    }

    /// Report something: it appears briefly in the bottom bar and stays in the Output view.
    fn status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
    }

    fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.status(i18n::tf("Could not save settings: {}", &[&e]));
        }
    }

    fn remember_recent(&mut self, path: &Path) {
        self.prefs.add_recent(path);
        self.save_prefs();
    }

    fn set_workspace(&mut self, root: PathBuf) {
        self.project = KateProject::find_upward(&root)
            .and_then(|p| KateProject::load_with_local(&p).ok().map(|proj| (p, proj)));
        self.terminal.cwd = root.clone();
        self.workspace_root = root;
        self.git_status = None;
        self.refresh_tree();
        self.request_git_status();
    }

    fn refresh_tree(&mut self) {
        fn walk(dir: &Path, depth: usize, open: &BTreeSet<PathBuf>, rows: &mut Vec<TreeRow>) {
            let Ok(entries) = std::fs::read_dir(dir) else { return };
            let mut items: Vec<(bool, PathBuf)> = entries
                .flatten()
                .filter(|e| !matches!(e.file_name().to_str(), Some(".git" | "target" | "node_modules")))
                .map(|e| (e.path().is_dir(), e.path()))
                .collect();
            items.sort_by_key(|(is_dir, p)| (!is_dir, p.to_string_lossy().to_lowercase()));
            for (is_dir, path) in items {
                rows.push(TreeRow { depth, path: path.clone(), is_dir });
                if is_dir && open.contains(&path) {
                    walk(&path, depth + 1, open, rows);
                }
            }
        }
        self.tree_rows.clear();
        walk(&self.workspace_root, 0, &self.tree_expanded, &mut self.tree_rows);
    }

    fn request_git_status(&self) {
        let root = self.workspace_root.clone();
        let (tx, wake) = (self.git_tx.clone(), self.wake.clone());
        thread::spawn(move || {
            let _ = tx.send(GitUpdate::Status(git_status(&root)));
            let _ = wake.unbounded_send(());
        });
    }

    fn refresh_symbols(&mut self) {
        let Some(id) = self.active_doc_id() else {
            self.symbols = None;
            return;
        };
        let Some(doc) = self.docs.get(id) else { return };
        let rev = doc.buffer.revision();
        if self.symbols.as_ref().is_some_and(|(d, r, _)| (*d, *r) == (id, rev)) {
            return;
        }
        self.symbols = Some((id, rev, outline(&doc.buffer.text())));
    }

    fn save_active_doc_as(&mut self) {
        let Some(doc_id) = self.active_doc_id() else { return };
        let Some(path) = rfd::FileDialog::new().save_file() else { return };
        let Some(doc) = self.docs.get_mut(doc_id) else { return };
        if let Err(e) = doc.buffer.save_file(&path) {
            self.status(i18n::tf("Save failed: {}", &[&e]));
            return;
        }
        self.set_doc_path(doc_id, path.clone());
        self.status(i18n::tf("Saved {}", &[&path.display()]));
        self.flush_session_if_needed(true);
    }

    /// Ask what to do with unsaved changes. False when there is nothing to ask.
    fn prompt_if_modified(&mut self, id: DocId, quitting: bool) -> bool {
        let modified = self.docs.get(id).is_some_and(|d| d.buffer.modified);
        if modified && !self.discarded.contains(&id) {
            self.menu = None;
            self.save_prompt = Some(SavePrompt { doc: id, quitting });
            return true;
        }
        false
    }

    /// Carry on with the close that the prompt interrupted.
    fn resume_close(&mut self, prompt: SavePrompt) -> Task<Message> {
        self.update(if prompt.quitting { Message::CloseRequested } else { Message::CloseDoc(prompt.doc) })
    }

    fn go_to_history(&mut self, back: bool) {
        let Some(vs) = self.viewspaces.get_mut(&self.active_vs) else { return };
        let entry = if back { vs.history.back() } else { vs.history.forward() };
        let Some((doc_id, cursor)) = entry.map(|e| (e.doc_id, e.cursor)) else { return };
        vs.open_doc(doc_id);
        self.set_active_cursor(doc_id, cursor, false, false);
        self.request_highlight(doc_id);
    }

    fn focus(id: &'static str) -> Task<Message> {
        let id = text_input::Id::new(id);
        Task::batch([text_input::focus(id.clone()), text_input::select_all(id)])
    }

    fn show_bottom(&mut self, tab: BottomTab) -> Task<Message> {
        self.bottom = Some(tab);
        match tab {
            BottomTab::Search => Self::focus(SEARCH_INPUT_ID),
            BottomTab::Terminal => Self::focus(TERMINAL_INPUT_ID),
            _ => Task::none(),
        }
    }

    fn open_path(&mut self, path: PathBuf, goto_line: Option<usize>) {
        match self.docs.open_path(path.clone()) {
            Ok(doc_id) => {
                let lang = LangId::from_path(Some(&path));
                self.doc_langs.insert(doc_id, lang);
                self.refresh_doc_config(doc_id);
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.open_doc(doc_id);
                }
                if let Some(line) = goto_line {
                    self.set_active_cursor(doc_id, Cursor::new(line, 0), true, false);
                }
                self.request_highlight(doc_id);
                self.notify_lsp_change(doc_id);
                self.refresh_find_matches();
                self.mark_session_dirty();
                self.remember_recent(&path);
                self.status_msg = i18n::tf("Opened {}", &[&path.display()]);
            }
            Err(e) => self.status_msg = i18n::tf("Open failed: {}", &[&e]),
        }
    }

    fn save_active_doc(&mut self) {
        let Some(doc_id) = self.active_doc_id() else { return };
        let path_opt = self.docs.get(doc_id).and_then(|d| d.path.clone());
        let Some(path) = path_opt else {
            self.save_active_doc_as();
            return;
        };
        if let Some(doc) = self.docs.get_mut(doc_id) {
            match doc.buffer.save_file(&path) {
                Ok(()) => self.status_msg = i18n::tf("Saved {}", &[&path.display()]),
                Err(e) => self.status_msg = i18n::tf("Save failed: {}", &[&e]),
            }
        }
        self.request_highlight(doc_id);
        self.request_git_blame(doc_id, self.active_cursor().line);
        if self.lsp_ready {
            if let (Some(client), Some(doc)) = (self.lsp.as_mut(), self.docs.get(doc_id)) {
                if let Some(uri) = doc.url.as_deref() {
                    let _ = client.did_save(uri, &doc.buffer.text());
                }
            }
        }
        self.mark_session_dirty();
        self.flush_session_if_needed(true);
    }

    fn notify_lsp_open(&mut self, doc_id: DocId) {
        if !self.lsp_ready {
            return;
        }
        let lang_id = self
            .doc_langs
            .get(&doc_id)
            .map(|l| l.display_name().to_ascii_lowercase())
            .unwrap_or_else(|| "plaintext".into());
        let Some(doc) = self.docs.get(doc_id) else { return };
        self.lsp_sent.insert(doc_id, doc.buffer.serial());
        if let (Some(client), Some(uri)) = (self.lsp.as_mut(), doc.url.as_deref()) {
            let _ = client.did_open(uri, &lang_id, &doc.buffer.text());
        }
    }

    fn request_git_blame(&self, doc_id: DocId, line: usize) {
        let Some(path) = self.docs.get(doc_id).and_then(|d| d.path.clone()) else { return };
        let (tx, wake) = (self.git_tx.clone(), self.wake.clone());
        thread::spawn(move || {
            let info = git_blame_line(&path, line);
            let _ = tx.send(GitUpdate::Blame(doc_id, line, info));
            let _ = wake.unbounded_send(());
        });
    }

    fn notify_lsp_change(&mut self, doc_id: DocId) {
        if !self.lsp_ready {
            return;
        }
        let Some(doc) = self.docs.get(doc_id) else { return };
        // Once for each state of the text, however many places ask.
        let serial = doc.buffer.serial();
        if self.lsp_sent.insert(doc_id, serial) == Some(serial) {
            return;
        }
        if let (Some(client), Some(uri)) = (self.lsp.as_mut(), &doc.url) {
            let _ = client.did_change_full(uri, serial as i64 + 1, &doc.buffer.text());
        }
    }

    /// Gives a document a new file name, as after Save As or Rename.
    pub fn set_doc_path(&mut self, doc_id: DocId, path: PathBuf) {
        let Some(doc) = self.docs.get_mut(doc_id) else { return };
        doc.title = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        doc.url = Some(UrlInfo::parse(&path.to_string_lossy()).url);
        doc.path = Some(path.clone());
        self.doc_langs.insert(doc_id, LangId::from_path(Some(&path)));
        self.refresh_doc_config(doc_id);
        self.request_highlight(doc_id);
        self.remember_recent(&path);
        self.mark_session_dirty();
    }

    fn handle_key(&mut self, key: Key, modifiers: Modifiers, text_opt: Option<String>) -> Task<Message> {
        let free = self.save_prompt.is_none() && self.dialog.is_none() && self.menu.is_none() && !self.find_open;
        if free && self.completion_key(&key, modifiers) {
            return Task::none();
        }
        let serial = |app: &Self| app.active_doc_id().and_then(|id| app.docs.get(id)).map(|d| d.buffer.serial());
        let was = serial(self);
        let task = self.press_key(key.clone(), modifiers, text_opt.clone());
        let typed = text_opt.filter(|_| serial(self) != was);
        self.completion_after(&key, modifiers, typed.as_deref());
        task
    }

    fn press_key(&mut self, key: Key, modifiers: Modifiers, text_opt: Option<String>) -> Task<Message> {
        // When modals / find bar are open, only handle global Esc / Ctrl+F / Ctrl+P
        if self.save_prompt.is_some() {
            return match key {
                Key::Named(Named::Escape) => self.update(Message::Escape),
                Key::Named(Named::Enter) => self.update(Message::PromptSave),
                _ => Task::none(),
            };
        }
        if self.dialog.is_some() {
            return if key == Key::Named(Named::Escape) { self.update(Message::CloseDialog) } else { Task::none() };
        }
        if key == Key::Named(Named::Escape) && (self.menu.is_some() || self.quick_open_open || self.find_open) {
            return self.update(Message::Escape);
        }
        // Alt+Tab belongs to the desktop, even when the window hears of it.
        if modifiers.alt() && key == Key::Named(Named::Tab) {
            return Task::none();
        }
        self.menu = None;
        if self.quick_open_open {
            return Task::none();
        }

        let ctrl = modifiers.control() || modifiers.command();
        let shift = modifiers.shift();
        // AltGr arrives as Ctrl+Alt, with the character it types.
        let typed = modifiers.alt() && (modifiers.control() || modifiers.command()) && text_opt.as_deref().is_some_and(|t| t.chars().any(|c| !c.is_control()));
        let ctrl = ctrl && !typed;

        // The menus hold the shortcuts. Building them for every letter typed would be a waste.
        let function = matches!(&key, Key::Named(name) if format!("{name:?}").strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok()));
        if !typed && (ctrl || modifiers.alt() || function || key == Key::Named(Named::Insert)) {
            if let Some(Ok(action)) = self.shortcut(&key, modifiers) {
                return self.update(action);
            }
        }

        if !self.find_open && !self.vi.enabled {
            if let Some(id) = self.active_doc_id() {
                if self.caret_key(id, &key, modifiers, text_opt.as_deref()) {
                    return Task::none();
                }
            }
        }

        if ctrl {
            match &key {
                // Shortcuts Crate had before it took Kate's.
                Key::Character(c) => match c.as_str() {
                    "p" | "P" => return self.update(Message::ToggleQuickOpen),
                    "y" | "Y" => return self.run(Cmd::Redo),
                    "v" | "V" if shift => return self.update(Message::ToggleViMode),
                    "`" => return self.update(Message::ToggleBottom(BottomTab::Terminal)),
                    "+" | "=" => return self.update(Message::Zoom(1.0)),
                    "r" | "R" if self.vi.enabled && self.vi.mode == ViMode::Normal => return self.run(Cmd::Redo),
                    _ => {}
                },
                Key::Named(Named::ArrowUp) if self.bottom == Some(BottomTab::Terminal) => return self.update(Message::TermHistoryUp),
                Key::Named(Named::ArrowDown) if self.bottom == Some(BottomTab::Terminal) => return self.update(Message::TermHistoryDown),
                Key::Named(Named::Tab) => return self.update(Message::ToggleQuickOpen),
                Key::Named(side @ (Named::ArrowLeft | Named::ArrowRight)) if !self.find_open => {
                    let cur = self.active_cursor();
                    if let Some(id) = self.active_doc_id() {
                        self.set_active_cursor(id, self.moved(id, cur, *side, true), false, shift);
                    }
                }
                Key::Named(side @ (Named::Backspace | Named::Delete)) if !self.find_open => {
                    let cur = self.active_cursor();
                    if let Some((id, doc)) = self.active_doc_id().and_then(|id| Some((id, self.docs.get(id)?))) {
                        let range = self.active_selection_range(id).unwrap_or_else(|| {
                            let other = if *side == Named::Backspace { doc.buffer.word_left(cur) } else { doc.buffer.word_right(cur) };
                            let (a, b) = (doc.buffer.cursor_to_byte(cur), doc.buffer.cursor_to_byte(other));
                            (a.min(b), a.max(b))
                        });
                        if range.0 < range.1 {
                            self.replace(id, range.0, range.1, "");
                        }
                    }
                }
                Key::Named(edge @ (Named::Home | Named::End)) if !self.find_open => {
                    if let Some(doc_id) = self.active_doc_id() {
                        let to = match edge {
                            Named::End => self.docs.get(doc_id).map(|d| d.buffer.byte_to_cursor(d.buffer.len_bytes())).unwrap_or_default(),
                            _ => Cursor::new(0, 0),
                        };
                        self.set_active_cursor(doc_id, to, true, shift);
                    }
                }
                _ => {}
            }
            return Task::none();
        }

        // Don't steal typing while Find bar input has focus
        if self.find_open {
            if key == Key::Named(Named::Enter) {
                return if shift {
                    self.update(Message::FindPrev)
                } else {
                    self.update(Message::FindNext)
                };
            }
            return Task::none();
        }

        let Some(doc_id) = self.active_doc_id() else {
            return Task::none();
        };
        let cur = self.active_cursor();

        // Vi modal handling when enabled
        if self.vi.enabled {
            match &key {
                Key::Named(Named::Escape) => {
                    if let Some(doc) = self.docs.get(doc_id) {
                        if let ViAction::ExitToNormal(next_c) = self.vi.handle_escape(&doc.buffer, cur) {
                            self.set_active_cursor(doc_id, next_c, false, false);
                        }
                    }
                    return Task::none();
                }
                Key::Named(Named::Enter) if self.vi.mode == ViMode::Command => {
                    let cmd = std::mem::take(&mut self.vi.command_buf);
                    self.vi.mode = ViMode::Normal;
                    return self.execute_vi_command(&cmd);
                }
                Key::Named(Named::Backspace) if self.vi.mode == ViMode::Command => {
                    self.vi.command_backspace();
                    return Task::none();
                }
                Key::Character(c) if self.vi.mode != ViMode::Insert => {
                    // `key` ignores Shift and AltGr; the text has the character really typed, such as `:` or `G`.
                    if let Some(ch) = text_opt.as_deref().unwrap_or(c).chars().next() {
                        let action = if let Some(doc) = self.docs.get_mut(doc_id) {
                            self.vi.handle_char(ch, false, &mut doc.buffer, cur)
                        } else {
                            ViAction::None
                        };
                        match action {
                            ViAction::CursorMoved(nc) | ViAction::EnterInsert(nc) => {
                                self.set_active_cursor(doc_id, nc, true, self.vi.mode == ViMode::Visual);
                                self.request_highlight(doc_id);
                            }
                            ViAction::BufferEdited(nc) => {
                                self.set_active_cursor(doc_id, nc, false, false);
                                self.request_highlight(doc_id);
                                self.refresh_find_matches();
                                self.mark_session_dirty();
                            }
                            ViAction::Undo => {
                                if let Some(nc) = self.docs.get_mut(doc_id).and_then(|d| d.buffer.undo(cur)) {
                                    self.set_active_cursor(doc_id, nc, false, false);
                                    self.request_highlight(doc_id);
                                }
                            }
                            ViAction::Redo => {
                                if let Some(nc) = self.docs.get_mut(doc_id).and_then(|d| d.buffer.redo(cur)) {
                                    self.set_active_cursor(doc_id, nc, false, false);
                                    self.request_highlight(doc_id);
                                }
                            }
                            ViAction::StatusMessage(m) => self.status_msg = m,
                            ViAction::ExecuteCommand(cmd) => return self.execute_vi_command(&cmd),
                            _ => {}
                        }
                        return Task::none();
                    }
                }
                _ => {}
            }
        }

        // Standard editing & navigation (with Shift+Arrow selection!)
        let indent_str = self
            .doc_configs
            .get(&doc_id)
            .map(|c| {
                if c.replace_tabs {
                    " ".repeat(c.indent_width)
                } else {
                    "\t".to_owned()
                }
            })
            .unwrap_or_else(|| "    ".to_owned());

        let moves = matches!(
            key,
            Key::Named(Named::ArrowLeft | Named::ArrowRight | Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End | Named::PageUp | Named::PageDown | Named::F10)
        );
        if !moves && self.docs.get(doc_id).is_some_and(|d| d.buffer.read_only) {
            return Task::none();
        }

        match key {
            Key::Named(name @ (Named::ArrowLeft | Named::ArrowRight | Named::ArrowUp | Named::ArrowDown | Named::Home | Named::End | Named::PageUp | Named::PageDown)) => {
                let jump = matches!(name, Named::PageUp | Named::PageDown);
                self.set_active_cursor(doc_id, self.moved(doc_id, cur, name, false), jump, shift);
            }
            Key::Named(Named::F10) => self.toggle_word_wrap(),
            Key::Named(Named::Enter) => {
                let cur = self.delete_selection_if_any(doc_id).unwrap_or(cur);
                let mut added = 0;
                if let Some(doc) = self.docs.get_mut(doc_id) {
                    let (indent, strip) = doc.buffer.newline_indent(cur);
                    let pos = doc.buffer.cursor_to_byte(cur);
                    added = indent.chars().count();
                    doc.buffer.replace_range(pos, pos + strip, &format!("\n{indent}"), cur);
                }
                self.set_active_cursor(doc_id, Cursor::new(cur.line + 1, added), false, false);
                self.request_highlight(doc_id);
                self.notify_lsp_change(doc_id);
                self.refresh_find_matches();
                self.mark_session_dirty();
            }
            Key::Named(Named::Tab) if shift => {
                let width = self.doc_configs.get(&doc_id).map_or(4, |c| c.indent_width);
                self.edit_lines(|lines| {
                    let unindent = |l: &String| {
                        let blanks = l.bytes().take(width).take_while(|&b| b == b' ').count();
                        l[if l.starts_with('\t') { 1 } else { blanks }..].to_owned()
                    };
                    lines.iter().map(unindent).collect()
                });
            }
            Key::Named(Named::Tab) if self.active_selection_range(doc_id).is_some() => {
                self.edit_lines(|lines| lines.iter().map(|l| if l.is_empty() { String::new() } else { format!("{indent_str}{l}") }).collect());
            }
            Key::Named(Named::Tab) => {
                let added = indent_str.chars().count();
                if let Some(doc) = self.docs.get_mut(doc_id) {
                    let pos = doc.buffer.cursor_to_byte(cur);
                    doc.buffer.insert_at(pos, &indent_str, cur);
                }
                self.set_active_cursor(doc_id, Cursor::new(cur.line, cur.col + added), false, false);
                self.request_highlight(doc_id);
                self.mark_session_dirty();
            }
            Key::Named(Named::Backspace) => {
                if let Some(nc) = self.delete_selection_if_any(doc_id) {
                    self.set_active_cursor(doc_id, nc, false, false);
                    self.request_highlight(doc_id);
                    self.refresh_find_matches();
                    self.mark_session_dirty();
                    return Task::none();
                }
                let next_c = if let Some(doc) = self.docs.get_mut(doc_id) {
                    let end = doc.buffer.cursor_to_byte(cur);
                    if end > 0 {
                        let start = if cur.col > 0 {
                            doc.buffer.cursor_to_byte(Cursor::new(cur.line, cur.col - 1))
                        } else {
                            doc.buffer.floor_char_boundary(end - 1)
                        };
                        doc.buffer.delete_range(start, end, cur);
                        Some(doc.buffer.byte_to_cursor(start))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(nc) = next_c {
                    self.set_active_cursor(doc_id, nc, false, false);
                    self.request_highlight(doc_id);
                    self.refresh_find_matches();
                    self.mark_session_dirty();
                }
            }
            Key::Named(Named::Delete) => {
                if let Some(nc) = self.delete_selection_if_any(doc_id) {
                    self.set_active_cursor(doc_id, nc, false, false);
                } else if let Some(doc) = self.docs.get_mut(doc_id) {
                    let start = doc.buffer.cursor_to_byte(cur);
                    if start < doc.buffer.len_bytes() {
                        let next_byte = doc
                            .buffer
                            .rope()
                            .byte_slice(start..)
                            .chars()
                            .next()
                            .map(|c| start + c.len_utf8())
                            .unwrap_or(start);
                        doc.buffer.delete_range(start, next_byte, cur);
                    }
                }
                self.request_highlight(doc_id);
                self.notify_lsp_change(doc_id);
                self.refresh_find_matches();
                self.mark_session_dirty();
            }
            Key::Named(Named::Space) => {
                let cur = self.delete_selection_if_any(doc_id).unwrap_or(cur);
                if let Some(doc) = self.docs.get_mut(doc_id) {
                    let pos = doc.buffer.cursor_to_byte(cur);
                    doc.buffer.insert_at(pos, " ", cur);
                }
                self.set_active_cursor(doc_id, Cursor::new(cur.line, cur.col + 1), false, false);
                self.request_highlight(doc_id);
                self.notify_lsp_change(doc_id);
                self.refresh_find_matches();
                self.mark_session_dirty();
            }
            _ => {
                if let Some(txt) = text_opt {
                    let printable: String = txt.chars().filter(|c| !c.is_control()).collect();
                    if !printable.is_empty() {
                        let cur = self.delete_selection_if_any(doc_id).unwrap_or(cur);
                        let added_chars = printable.chars().count();
                        if let Some(doc) = self.docs.get_mut(doc_id) {
                            let pos = doc.buffer.cursor_to_byte(cur);
                            // Overwrite mode takes away as many letters, but never the end of the line.
                            let after = cur.col + if self.overwrite { added_chars } else { 0 };
                            let end = doc.buffer.cursor_to_byte(Cursor::new(cur.line, after)).max(pos);
                            doc.buffer.replace_range(pos, end, &printable, cur);
                        }
                        self.set_active_cursor(doc_id, Cursor::new(cur.line, cur.col + added_chars), false, false);
                        self.request_highlight(doc_id);
                        self.refresh_find_matches();
                        self.mark_session_dirty();
                    }
                }
            }
        }
        Task::none()
    }

    fn execute_vi_command(&mut self, cmd: &str) -> Task<Message> {
        let trimmed = cmd.trim();
        match trimmed {
            "w" => self.save_active_doc(),
            "q" | "q!" => {
                if let Some(id) = self.active_doc_id() {
                    if trimmed == "q!" {
                        self.discarded.insert(id);
                    }
                    return self.update(Message::CloseDoc(id));
                }
            }
            "wq" => {
                self.save_active_doc();
                if let Some(id) = self.active_doc_id() {
                    return self.update(Message::CloseDoc(id));
                }
            }
            _ => {
                if let Ok(line_1based) = trimmed.parse::<usize>() {
                    if let Some(id) = self.active_doc_id() {
                        self.set_active_cursor(id, Cursor::new(line_1based.saturating_sub(1), 0), true, false);
                        self.status_msg = i18n::tf("Line {}", &[&line_1based]);
                    }
                } else if !trimmed.is_empty() {
                    self.status_msg = i18n::tf("Unknown command: :{}", &[&trimmed]);
                }
            }
        }
        Task::none()
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        const MAX_OUTPUT_LINES: usize = 500;
        let before = self.status_msg.clone();
        let text = |app: &Self| app.active_doc_id().and_then(|id| Some((id, app.docs.get(id)?.buffer.serial())));
        let was = text(self);
        let task = self.handle(msg);
        if let (Some((id, old)), Some((now, new))) = (was, text(self)) {
            if id == now && old != new {
                self.remember_edit(id);
                self.notify_lsp_change(id);
            }
        }
        // Reload All and the like change documents that are not in front.
        let behind: Vec<DocId> = self.lsp_sent.iter().filter(|&(&id, &sent)| self.docs.get(id).is_some_and(|d| d.buffer.serial() != sent)).map(|(&id, _)| id).collect();
        behind.into_iter().for_each(|id| self.notify_lsp_change(id));
        self.add_missing_maps();
        if self.status_msg != before {
            self.output.push(self.status_msg.clone());
            if self.output.len() > MAX_OUTPUT_LINES {
                self.output.remove(0);
            }
            self.toast_at = Some(Instant::now());
        }
        task
    }

    fn remember_edit(&mut self, id: DocId) {
        const MOST: usize = 64;
        let place = (id, self.active_cursor());
        if self.edit_places.last().is_some_and(|&(of, at)| of == id && at.line == place.1.line) {
            self.edit_places.pop();
        }
        self.edit_places.push(place);
        if self.edit_places.len() > MOST {
            self.edit_places.remove(0);
        }
        self.edit_at = self.edit_places.len();
    }

    fn handle(&mut self, msg: Message) -> Task<Message> {
        if let Some(doc_id) = self.active_doc_id() {
            self.use_tabs_of(doc_id);
        }
        while let Ok(upd) = self.git_rx.try_recv() {
            match upd {
                GitUpdate::Status(status) => self.git_status = status,
                GitUpdate::Blame(id, line, info) => {
                    self.git_blame = info.map(|b| (id, line, b));
                }
            }
        }
        let lsp_events = self.lsp.as_ref().map(LspClient::poll_events).unwrap_or_default();
        for ev in lsp_events {
            match ev {
                LspEvent::Initialized => {
                    self.lsp_ready = true;
                    let srv_name = if let Some(client) = self.lsp.as_mut() {
                        let _ = client.send_initialized();
                        client.server_name().to_owned()
                    } else {
                        String::new()
                    };
                    self.status_msg = i18n::tf("LSP connected: {}", &[&srv_name]);
                    if let Some(doc_id) = self.active_doc_id() {
                        self.notify_lsp_open(doc_id);
                    }
                }
                LspEvent::Diagnostics { uri, items } => {
                    let count = items.len();
                    self.lsp_diagnostics.insert(uri, items);
                    self.status_msg = i18n::tf("LSP diagnostics: {}", &[&count]);
                }
                LspEvent::Exited(reason) => {
                    self.lsp = None;
                    self.lsp_ready = false;
                    self.lsp_sent.clear();
                    self.status_msg = i18n::tf("LSP exited: {}", &[&reason]);
                    break;
                }
            }
        }
        self.terminal.poll();

        match msg {
            Message::Wake => {} // results were drained above
            Message::Tick => {
                self.refresh_maps();
                self.flush_session_if_needed(false);
                if self.left == Some(LeftTab::Symbols) {
                    self.refresh_symbols();
                }
                if self.toast_at.is_some_and(|t| t.elapsed() > TOAST_DURATION) {
                    self.toast_at = None;
                }
            }
            Message::Frame(_now) => {
                if self.self_test && !self.self_test_done {
                    self.self_test_frames += 1;
                    if self.self_test_frames >= 3 {
                        self.self_test_done = true;
                        let elapsed = self.t0.elapsed().as_secs_f64() * 1000.0;
                        let (ws, priv_mb) = mem_mb();
                        let hl_count: usize = self.hl_cache.values().map(Vec::len).sum();
                        println!(
                            "SELF_TEST_OK first_frames_ms={elapsed:.2} ws_mb={ws:.2} priv_mb={priv_mb:.2} docs={} plugins={} hl_spans={hl_count}",
                            self.docs.docs().len(),
                            self.plugins.manifests().len()
                        );
                        return window::get_latest().and_then(window::close);
                    }
                }
            }
            Message::ScaleFactor(scale) => iced_tiny_skia::scroll::set_scale(scale),
            Message::EventOccurred(ev) => match ev {
                Event::Window(window::Event::Opened { size, .. }) => {
                    self.window_size = size;
                    // A restored cursor may be further down than the estimate used to scroll to it.
                    if let Some(id) = self.active_doc_id() {
                        self.reveal_cursor(self.active_vs, id);
                        self.request_highlight(id);
                    }
                    // Line height depends on it, and should not change after the first frame.
                    return window::get_latest().and_then(window::get_scale_factor).map(Message::ScaleFactor);
                }
                Event::Window(window::Event::Resized(size)) => self.window_size = size,
                Event::Window(window::Event::Focused) => self.window_focused = true,
                Event::Window(window::Event::Unfocused) => self.window_focused = false,
                Event::Window(window::Event::FileDropped(path)) => {
                    if path.is_dir() {
                        self.remember_recent(&path);
                    }
                    return self.update(Message::OpenRecent(path));
                }
                Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                    self.current_modifiers = m;
                }
                Event::Keyboard(keyboard::Event::KeyPressed { key, modified_key, mut modifiers, text, .. }) => {
                    self.current_modifiers = modifiers;
                    let slash = Key::Character("/".into());
                    let key = if modifiers.control() && modified_key == slash {
                        modifiers.remove(Modifiers::SHIFT);
                        slash
                    } else {
                        key
                    };
                    return self.handle_key(key, modifiers, text.map(|s| s.to_string()));
                }
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    self.dragging = None;
                }
                _ => {}
            },
            Message::LineMouseDown(vs_id, doc_id, line, row) => {
                self.press_at(vs_id, doc_id, self.cursor_under_pointer(vs_id, doc_id, line, row));
            }
            Message::LineMouseDrag(vs_id, doc_id, line, row) => {
                self.drag_to(vs_id, doc_id, self.cursor_under_pointer(vs_id, doc_id, line, row));
            }
            Message::LineRightPress(vs_id, doc_id, line, row) => {
                self.right_press_at(vs_id, doc_id, self.cursor_under_pointer(vs_id, doc_id, line, row));
            }
            Message::PickCompletion(index) => self.pick_completion(index),
            Message::PasteText(Some(text)) => {
                if let Some(id) = self.active_doc_id().filter(|&id| self.carets(id).len() > 1) {
                    self.paste_carets(id, &text);
                    return Task::none();
                }
                if let Some(doc_id) = self.active_doc_id().filter(|&id| self.docs.get(id).is_some_and(|d| !d.buffer.read_only)) {
                    let cur = self.delete_selection_if_any(doc_id).unwrap_or_else(|| self.active_cursor());
                    if let Some(doc) = self.docs.get_mut(doc_id) {
                        let pos = doc.buffer.cursor_to_byte(cur);
                        let end = doc.buffer.insert_at(pos, &text, cur);
                        let nc = doc.buffer.byte_to_cursor(end);
                        self.set_active_cursor(doc_id, nc, false, false);
                    }
                    self.request_highlight(doc_id);
                    self.refresh_find_matches();
                    self.mark_session_dirty();
                }
            }
            Message::PasteText(None) => {}
            Message::Wheel(vs_id, delta) => {
                const LINES_PER_NOTCH: f32 = 3.0;
                const CELLS_PER_NOTCH: f32 = 6.0;
                let (mut x, mut y) = match delta {
                    mouse::ScrollDelta::Lines { x, y } => (-x * CELLS_PER_NOTCH, -y * LINES_PER_NOTCH),
                    mouse::ScrollDelta::Pixels { x, y } => {
                        (-x / ui::cell_width(self.font_size), -y / ui::line_height(self.font_size))
                    }
                };
                // Shift turns the wheel sideways.
                if self.current_modifiers.shift() && x == 0.0 {
                    (x, y) = (y / LINES_PER_NOTCH * CELLS_PER_NOTCH, 0.0);
                }
                // Scroll the pane under the pointer without making it the active one.
                let views: Vec<ViewSpaceId> = if self.sync_scroll { self.viewspaces.keys().copied().collect() } else { vec![vs_id] };
                for view in views {
                    self.scroll_view(view, y as isize, x as isize);
                }
            }
            Message::QuickOpenDoc(id) => {
                self.quick_open_open = false;
                return self.update(Message::SelectDoc(id));
            }
            Message::PromptSave => {
                let Some(prompt) = self.save_prompt.take() else { return Task::none() };
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.open_doc(prompt.doc);
                }
                self.save_active_doc();
                if self.docs.get(prompt.doc).is_none_or(|d| !d.buffer.modified) {
                    return self.resume_close(prompt);
                }
                self.discarded.clear(); // the save failed or was cancelled, so nothing closes
            }
            Message::PromptDiscard => {
                let Some(prompt) = self.save_prompt.take() else { return Task::none() };
                self.discarded.insert(prompt.doc);
                return self.resume_close(prompt);
            }
            Message::CloseRequested => {
                let modified: Vec<DocId> = self.docs.docs().iter().filter(|d| d.buffer.modified).map(|d| d.id).collect();
                if modified.into_iter().any(|id| self.prompt_if_modified(id, true)) {
                    return Task::none();
                }
                self.flush_session_if_needed(true);
                return window::get_latest().and_then(window::close);
            }

            Message::NewDoc => {
                let id = self.docs.create_untitled();
                self.doc_langs.insert(id, LangId::PlainText);
                self.refresh_doc_config(id);
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.open_doc(id);
                }
                self.status_msg = i18n::t("New document").into();
            }
            Message::OpenFileDialog => {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    self.open_path(path, None);
                }
            }
            Message::SaveDoc => self.save_active_doc(),
            Message::SelectDoc(id) => {
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.open_doc(id);
                }
                self.request_highlight(id);
                self.refresh_find_matches();
            }
            Message::CloseDoc(id) => {
                // Only the last view of a document can lose changes.
                let views = self.viewspaces.values().filter(|vs| vs.tabs.contains(&id)).count();
                if views <= 1 && self.prompt_if_modified(id, false) {
                    return Task::none();
                }
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.close_doc(id);
                }
                if !self.viewspaces.values().any(|vs| vs.tabs.contains(&id)) {
                    self.docs.close(id);
                    self.discarded.remove(&id);
                    self.doc_configs.remove(&id);
                    self.doc_langs.remove(&id);
                    self.hl_cache.remove(&id);
                    self.syntax.forget(id);
                    self.hl_done.remove(&id);
                    self.lsp_sent.remove(&id);
                }
                self.mark_session_dirty();
                self.flush_session_if_needed(true);
            }
            Message::SplitVertical => self.split_active(SplitOrientation::Vertical),
            Message::SplitHorizontal => self.split_active(SplitOrientation::Horizontal),
            Message::CloseSplit => {
                if self.viewspaces.len() > 1 {
                    let closing = self.active_vs;
                    if let Some(next_root) = self.split_root.clone().remove_leaf(closing) {
                        self.split_root = next_root;
                        self.viewspaces.remove(&closing);
                        self.active_vs = *self.viewspaces.keys().next().unwrap();
                    }
                }
            }
            Message::ToggleLeft(tab) => {
                self.left = if self.left == Some(tab) { None } else { Some(tab) };
                self.left_filter.clear();
                match self.left {
                    Some(LeftTab::Project) => self.refresh_tree(),
                    Some(LeftTab::Git) => self.request_git_status(),
                    Some(LeftTab::Symbols) => self.refresh_symbols(),
                    _ => {}
                }
            }
            Message::ToggleBottom(tab) => {
                if self.bottom == Some(tab) {
                    self.bottom = None;
                } else {
                    return self.show_bottom(tab);
                }
            }
            Message::ShowBottom(tab) => return self.show_bottom(tab),
            Message::OpenMenu(menu) => {
                self.menu = if self.menu == menu { None } else { menu };
                self.submenu.clear();
            }
            Message::HoverMenu(menu) => {
                if self.menu.is_some_and(|open| open != menu && open != MenuId::Context) {
                    self.menu = Some(menu);
                    self.submenu.clear();
                }
            }
            Message::HoverEntry(level, entry) => {
                self.submenu.truncate(level);
                self.submenu.extend(entry);
            }
            Message::Command(cmd) => return self.run(cmd),
            Message::CloseDialog => self.dialog = None,
            Message::MenuPick(action) => {
                self.menu = None;
                return self.update(*action);
            }
            Message::InView(vs_id, action) => {
                if self.viewspaces.contains_key(&vs_id) {
                    self.active_vs = vs_id;
                }
                return self.update(*action);
            }
            Message::Shortcut(key, modifiers) => return self.handle_key(Key::Character(key.into()), modifiers, None),
            Message::Escape => {
                if self.completing().is_some() {
                    self.completion = None;
                    return Task::none();
                }
                if self.save_prompt.take().is_some() {
                    self.discarded.clear();
                } else if self.menu.is_some() {
                    self.menu = None;
                } else if self.dialog.is_some() {
                    self.dialog = None;
                } else if self.quick_open_open {
                    self.quick_open_open = false;
                } else if self.find_open {
                    return self.update(Message::CloseFind);
                }
            }
            Message::SaveDocAs => self.save_active_doc_as(),
            Message::SaveAll => {
                let mut failed = Vec::new();
                let ids: Vec<DocId> = self.docs.docs().iter().filter(|d| d.buffer.modified).map(|d| d.id).collect();
                let mut saved = 0;
                for id in ids {
                    let Some(doc) = self.docs.get_mut(id) else { continue };
                    match doc.path.clone().map(|p| doc.buffer.save_file(&p)) {
                        Some(Ok(())) => saved += 1,
                        Some(Err(e)) => failed.push(format!("{}: {e}", self.docs.get(id).map_or("", |d| &d.title))),
                        None => failed.push(i18n::tf("{}: no file name yet, use Save As", &[&ui::doc_title(doc)])),
                    }
                }
                self.status_msg = if failed.is_empty() {
                    i18n::tf("Saved {} file(s)", &[&saved])
                } else {
                    i18n::tf("Saved {} file(s). Not saved: {}", &[&saved, &failed.join("; ")])
                };
            }
            Message::CloseAll => {
                // Keep anything with unsaved changes open rather than discarding it.
                let (keep, close): (Vec<_>, Vec<_>) = self.docs.docs().iter().partition(|d| d.buffer.modified);
                let kept = keep.len();
                let close: Vec<DocId> = close.iter().map(|d| d.id).collect();
                for id in close {
                    for vs in self.viewspaces.values_mut() {
                        vs.close_doc(id);
                    }
                    let _ = self.update(Message::CloseDoc(id));
                }
                if kept > 0 {
                    self.status_msg = i18n::tf("{} document(s) with unsaved changes were kept open", &[&kept]);
                }
            }
            Message::Quit => return self.update(Message::CloseRequested),
            Message::Deselect => {
                if let Some(id) = self.active_doc_id() {
                    self.clear_selection(id);
                }
            }
            Message::OpenRecent(path) => {
                if path.is_dir() {
                    self.set_workspace(path);
                    self.folder_opened = true;
                    self.left = Some(LeftTab::Project);
                } else {
                    self.open_path(path, None);
                }
            }
            Message::ClearRecent => {
                self.prefs.recent.clear();
                self.save_prefs();
            }
            Message::OpenFolder => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    self.remember_recent(&dir);
                    self.set_workspace(dir);
                    self.folder_opened = true;
                    self.left = Some(LeftTab::Project);
                }
            }
            Message::ReloadProject => self.set_workspace(self.workspace_root.clone()),
            Message::ToggleTreeDir(dir) => {
                if !self.tree_expanded.remove(&dir) {
                    self.tree_expanded.insert(dir);
                }
                self.refresh_tree();
            }
            Message::SaveSessionAs => {
                let mut dialog = rfd::FileDialog::new().add_filter("katesession", &["katesession"]);
                if let Some(dir) = kate_sessions_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.save_file() {
                    self.status_msg = match self.build_session().save_atomic(&path) {
                        Ok(()) => i18n::tf("Saved session {}", &[&path.display()]),
                        Err(e) => i18n::tf("Session save failed: {}", &[&e]),
                    };
                    self.sessions = kate_sessions_dir().as_deref().map(list_sessions).unwrap_or_default();
                }
            }
            Message::ManageSessions => {
                let mut dialog = rfd::FileDialog::new().add_filter("katesession", &["katesession"]);
                if let Some(dir) = kate_sessions_dir().filter(|d| d.is_dir()) {
                    dialog = dialog.set_directory(dir);
                }
                if let Some(path) = dialog.pick_file() {
                    return self.update(Message::OpenSession(path));
                }
            }
            Message::GotoLine => {
                if self.active_doc_id().is_some() {
                    self.quick_open_open = true;
                    self.quick_open_query = ":".into();
                    let id = text_input::Id::new(QUICK_OPEN_ID);
                    return Task::batch([text_input::focus(id.clone()), text_input::move_cursor_to_end(id)]);
                }
            }
            Message::CycleTab(step) => {
                if let Some(vs) = self.viewspaces.get(&self.active_vs) {
                    if let Some(i) = vs.tabs.iter().position(|&d| Some(d) == vs.active_doc) {
                        let next = (i as isize + step).rem_euclid(vs.tabs.len() as isize) as usize;
                        return self.update(Message::SelectDoc(vs.tabs[next]));
                    }
                }
            }
            Message::HistoryBack => self.go_to_history(true),
            Message::HistoryForward => self.go_to_history(false),
            Message::Zoom(step) => self.font_size = (self.font_size + step).clamp(6.0, 40.0),
            Message::ScrollTo(line) => {
                if let Some(id) = self.active_doc_id() {
                    if let Some(st) = self.viewspaces.get_mut(&self.active_vs).and_then(|v| v.view_states.get_mut(&id)) {
                        (st.scroll_line, st.scroll_row) = (line, 0);
                    }
                    self.request_highlight(id);
                }
            }
            Message::ToggleWordWrap => self.toggle_word_wrap(),
            Message::ToggleStatusBar => {
                self.prefs.show_status = !self.prefs.show_status;
                self.save_prefs();
            }
            Message::ToggleMinimap => {
                self.prefs.show_minimap = !self.prefs.show_minimap;
                self.save_prefs();
            }
            Message::ShowWelcome => {
                self.find_open = false;
                if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                    vs.active_doc = None;
                }
            }
            Message::CloseWelcome => {
                let last = self.viewspaces.get(&self.active_vs).and_then(|vs| vs.tabs.last().copied());
                return self.update(last.map_or(Message::NewDoc, Message::SelectDoc));
            }
            Message::ToggleShowWelcome => {
                self.prefs.show_welcome = !self.prefs.show_welcome;
                self.save_prefs();
            }
            Message::ClearOutput => self.output.clear(),
            Message::CopyOutput => return iced::clipboard::write(self.output.join("\n")),
            Message::OutputFilter(text) => self.output_filter = text,
            Message::PanelFilter(text) => self.left_filter = text,
            Message::DiagnosticsFilter(text) => self.diag_filter = text,
            Message::ToggleErrors => self.hide_errors = !self.hide_errors,
            Message::ToggleWarnings => self.hide_warnings = !self.hide_warnings,
            Message::ClearDiagnostics => self.lsp_diagnostics.clear(),
            Message::SearchReplaceChanged(text) => self.search_replace = text,
            Message::ToggleSearchCase => self.search_case = !self.search_case,
            Message::ToggleSearchRegex => self.search_regex = !self.search_regex,
            Message::OpenUrl(url) => {
                let opener = if cfg!(windows) { "explorer" } else { "xdg-open" };
                if let Err(e) = crate_core::command(opener).arg(url).spawn() {
                    self.status_msg = i18n::tf("Could not open {}: {}", &[&url, &e]);
                }
            }
            Message::ToggleQuickOpen => {
                self.quick_open_open = !self.quick_open_open;
                self.quick_open_query.clear();
                if self.quick_open_open {
                    return Self::focus(QUICK_OPEN_ID);
                }
            }
            Message::QuickOpenInput(q) => self.quick_open_query = q,
            Message::QuickOpenAccept => {
                let (query_base, line_opt) = parse_quick_open_query(&self.quick_open_query);
                if query_base.is_empty() {
                    if let (Some(doc_id), Some(line)) = (self.active_doc_id(), line_opt) {
                        self.set_active_cursor(doc_id, Cursor::new(line, 0), true, false);
                    }
                } else if let Some((_, doc_id, path)) = self.quick_open_candidates(query_base).into_iter().next() {
                    if let Some(id) = doc_id {
                        if let Some(vs) = self.viewspaces.get_mut(&self.active_vs) {
                            vs.open_doc(id);
                        }
                        if let Some(line) = line_opt {
                            self.set_active_cursor(id, Cursor::new(line, 0), true, false);
                        }
                    } else if let Some(p) = path {
                        self.open_path(p, line_opt);
                    }
                }
                self.quick_open_open = false;
            }

            Message::ToggleFind(show_replace) => {
                if self.active_doc_id().is_none() {
                    return Task::none();
                }
                self.find_open = true;
                self.find_show_replace = show_replace;
                self.refresh_find_matches();
                // Select any previous query so typing replaces it.
                return Self::focus(FIND_INPUT_ID);
            }
            Message::CloseFind => {
                self.find_open = false;
                self.find_key = None;
                self.find_matches.clear();
                self.find_active_idx = None;
            }
            Message::FindQueryChanged(q) => {
                self.find_query = q;
                self.refresh_find_matches();
            }
            Message::FindReplaceChanged(r) => self.find_replace = r,
            Message::FindToggleCase => {
                self.find_case_sensitive = !self.find_case_sensitive;
                self.refresh_find_matches();
            }
            Message::FindAll => {
                self.refresh_find_matches();
                self.status_msg = i18n::tf("Found {} match(es)", &[&self.find_matches.len()]);
            }
            // Enter in the search field; Shift+Enter searches backwards.
            Message::FindSubmit => {
                return if self.current_modifiers.shift() {
                    self.update(Message::FindPrev)
                } else {
                    self.update(Message::FindNext)
                };
            }
            Message::FindNext => {
                if let Some(doc_id) = self.active_doc_id() {
                    self.refresh_find_matches();
                    if let Some(doc) = self.docs.get(doc_id) {
                        let from = doc.buffer.cursor_to_byte(self.active_cursor()).saturating_add(1);
                        if let Some(idx) = next_match_index(&self.find_matches, from) {
                            self.find_active_idx = Some(idx);
                            let (s, _) = self.find_matches[idx];
                            let c = doc.buffer.byte_to_cursor(s);
                            self.set_active_cursor(doc_id, c, true, false);
                        }
                    }
                }
            }
            Message::FindPrev => {
                if let Some(doc_id) = self.active_doc_id() {
                    self.refresh_find_matches();
                    if let Some(doc) = self.docs.get(doc_id) {
                        let from = doc.buffer.cursor_to_byte(self.active_cursor());
                        if let Some(idx) = prev_match_index(&self.find_matches, from) {
                            self.find_active_idx = Some(idx);
                            let (s, _) = self.find_matches[idx];
                            let c = doc.buffer.byte_to_cursor(s);
                            self.set_active_cursor(doc_id, c, true, false);
                        }
                    }
                }
            }
            Message::ReplaceCurrent => {
                if let (Some(doc_id), Some(idx)) = (self.active_doc_id(), self.find_active_idx) {
                    if let Some(&(s, e)) = self.find_matches.get(idx) {
                        let cur = self.active_cursor();
                        if let Some(doc) = self.docs.get_mut(doc_id) {
                            let (pattern, regex) = self.find_mode.pattern(&self.find_query);
                            let template = self.find_mode.replacement(&self.find_replace);
                            let new = replacement_at(&doc.buffer, &pattern, &template, self.find_case_sensitive, regex, s);
                            let end = doc.buffer.replace_range(s, e, &new, cur);
                            let nc = doc.buffer.byte_to_cursor(end);
                            self.set_active_cursor(doc_id, nc, false, false);
                        }
                        self.request_highlight(doc_id);
                        self.refresh_find_matches();
                        self.mark_session_dirty();
                    }
                }
            }
            Message::ReplaceAll => {
                if let Some(doc_id) = self.active_doc_id() {
                    let cur = self.active_cursor();
                    let res = self.docs.get_mut(doc_id).map(|d| {
                        let (pattern, regex) = self.find_mode.pattern(&self.find_query);
                        let new = self.find_mode.replacement(&self.find_replace);
                        replace_all_in_buffer(&mut d.buffer, &pattern, &new, self.find_case_sensitive, regex, cur)
                    });
                    match res {
                        Some(Ok(n)) => {
                            self.status_msg = i18n::tf("Replaced {} occurrence(s)", &[&n]);
                            self.request_highlight(doc_id);
                            self.refresh_find_matches();
                            self.mark_session_dirty();
                        }
                        Some(Err(e)) => self.status_msg = i18n::tf("Replace error: {}", &[&e]),
                        None => {}
                    }
                }
            }
            Message::SearchQueryChanged(q) => self.search_query = q,
            Message::RunSearch => {
                let found = if self.search_place == panels::SearchPlace::Folder {
                    let opts = SearchOptions {
                        query: self.search_query.clone(),
                        case_sensitive: self.search_case,
                        use_regex: self.search_regex,
                        max_results: 500,
                        ..Default::default()
                    };
                    search_folder(&self.workspace_root, &opts)
                } else {
                    self.search_documents()
                };
                match found {
                    Ok(hits) => {
                        self.search_at = None;
                        self.status_msg = i18n::tf("Found {} match(es)", &[&hits.len()]);
                        self.search_results = hits;
                    }
                    Err(e) => self.status_msg = i18n::tf("Search error: {}", &[&e]),
                }
            }
            Message::OpenSearchHit(path, line, col) => {
                self.open_path(path, Some(line));
                if let Some(id) = self.active_doc_id() {
                    self.set_active_cursor(id, Cursor::new(line, col), true, false);
                }
            }
            Message::ToggleBookmark => {
                if let Some(doc_id) = self.active_doc_id() {
                    let line = self.active_cursor().line;
                    if let Some(doc) = self.docs.get_mut(doc_id) {
                        let added = doc.toggle_bookmark(line);
                        self.status_msg = if added {
                            i18n::tf("Bookmark added at line {}", &[&(line + 1)])
                        } else {
                            i18n::tf("Bookmark removed at line {}", &[&(line + 1)])
                        };
                    }
                }
            }
            Message::JumpToLine(line) => {
                if let Some(doc_id) = self.active_doc_id() {
                    self.set_active_cursor(doc_id, Cursor::new(line, 0), true, false);
                }
            }
            Message::ToggleViMode => {
                let on = self.vi.toggle();
                self.status_msg = if on { i18n::t("Vi Mode ON (NORMAL)").into() } else { i18n::t("Vi Mode OFF").into() };
            }
            Message::ToggleTheme => {
                self.palette = if self.palette.is_dark {
                    BreezePalette::LIGHT
                } else {
                    BreezePalette::DARK
                };
                self.prefs.dark = self.palette.is_dark;
                self.save_prefs();
            }
            Message::TogglePlugin(id, enabled) => {
                self.plugins.set_enabled(&id, enabled);
                self.status_msg = i18n::tf("Plugin {}: {}", &[&id, &i18n::t(if enabled { "enabled" } else { "disabled" })]);
            }
            Message::LoadExternalPlugins => {
                let dir = self.workspace_root.join("plugins");
                let (loaded, errs) = load_plugins_from_dir(&dir);
                let count = loaded.len();
                for p in loaded {
                    self.plugins.register(Box::new(p));
                }
                self.status_msg = if errs.is_empty() {
                    i18n::tf("Loaded {} external plugin(s) from {}", &[&count, &dir.display()])
                } else {
                    i18n::tf("Loaded {}; {} error(s): {}", &[&count, &errs.len(), &errs[0]])
                };
            }
            Message::ToggleLsp => {
                if self.lsp.is_some() {
                    self.lsp = None;
                    self.lsp_ready = false;
                    self.lsp_sent.clear();
                    self.lsp_diagnostics.clear();
                    self.status_msg = i18n::t("LSP stopped").into();
                } else {
                    let lang_name = self
                        .active_doc_id()
                        .and_then(|id| self.doc_langs.get(&id))
                        .map(|l| l.display_name())
                        .unwrap_or("Rust");
                    if let Some((bin, args)) = default_lsp_for_language(lang_name) {
                        let root_uri = UrlInfo::parse(&self.workspace_root.to_string_lossy()).url;
                        match LspClient::spawn(bin, args, &root_uri) {
                            Ok(client) => {
                                self.lsp = Some(client);
                                self.lsp_ready = false;
                                self.status_msg = i18n::tf("Starting {}...", &[&bin]);
                            }
                            Err(e) => self.status_msg = e,
                        }
                    } else {
                        self.status_msg = i18n::tf("No default LSP configured for {}", &[&lang_name]);
                    }
                }
            }
            Message::TermInputChanged(s) => self.terminal.input = s,
            Message::TermRun => {
                let cmd = std::mem::take(&mut self.terminal.input);
                self.terminal.run_command(&cmd);
            }
            Message::TermHistoryUp => self.terminal.history_up(),
            Message::TermHistoryDown => self.terminal.history_down(),
            Message::TermKill => {
                self.terminal.kill_running();
                self.status_msg = i18n::t("Stopped running shell command").into();
            }
            Message::OpenSession(path) => match KateSessionIni::load(&path) {
                Ok(ini) => {
                    let mut opened = 0usize;
                    for u in ini.open_document_urls() {
                        if let Some(p) = UrlInfo::parse(&u).local_path {
                            if p.is_file() {
                                let line = ini.view_cursor(0, &u).map(|(l, _)| l);
                                self.open_path(p, line);
                                opened += 1;
                            }
                        }
                    }
                    self.status_msg = i18n::tf("Loaded session ({} file(s))", &[&opened]);
                }
                Err(e) => self.status_msg = i18n::tf("Session load failed: {}", &[&e]),
            },
        }
        Task::none()
    }

    fn split_active(&mut self, orientation: SplitOrientation) {
        let new_id = self.next_vs_id;
        self.next_vs_id += 1;
        let mut new_vs = ViewSpace::new(new_id);
        if let Some(active_doc) = self.active_doc_id() {
            new_vs.open_doc(active_doc);
        }
        self.split_root.split_leaf(self.active_vs, new_id, orientation);
        self.viewspaces.insert(new_id, new_vs);
        self.active_vs = new_id;
    }

    fn quick_open_candidates(&self, query: &str) -> Vec<(i32, Option<DocId>, Option<PathBuf>)> {
        let mut out = Vec::new();
        for doc in self.docs.docs() {
            if let Some(score) = fuzzy_match(query, &doc.title) {
                out.push((score + score / 6, Some(doc.id), doc.path.clone()));
            }
        }
        out.sort_by(|a, b| b.0.cmp(&a.0));
        out
    }

    fn title(&self) -> String {
        let name = match self.active_doc_id().and_then(|id| self.docs.get(id)) {
            Some(doc) => ui::doc_title(doc),
            None => i18n::t("Welcome").to_owned(),
        };
        let path = self.active_doc_id().and_then(|id| self.docs.get(id)?.path.as_deref()).filter(|_| self.prefs.title_path);
        match path.and_then(Path::parent) {
            Some(folder) => format!("{name} [{}]  - Crate", folder.display()),
            None => format!("{name}  - Crate"),
        }
    }

    fn theme(&self) -> Theme {
        if self.palette.is_dark {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        // Pointer movement is only noted, so that moving the mouse does not rebuild the window. A focused
        // text field captures every key; Esc and the shortcuts a field has no use for must still reach the app.
        let events = iced::event::listen_with(|event, status, _window| {
            if let Event::Mouse(mouse::Event::CursorMoved { position }) = &event {
                MOUSE_X.store(position.x.to_bits(), Ordering::Relaxed);
                MOUSE_Y.store(position.y.to_bits(), Ordering::Relaxed);
                return None;
            }
            if status != iced::event::Status::Captured {
                // Only what `update` acts on: each message rebuilds the window.
                return matches!(
                    event,
                    Event::Window(
                        window::Event::Opened { .. }
                            | window::Event::Resized(_)
                            | window::Event::Focused
                            | window::Event::Unfocused
                            | window::Event::FileDropped(_)
                    )
                        | Event::Keyboard(keyboard::Event::ModifiersChanged(_) | keyboard::Event::KeyPressed { .. })
                        | Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                )
                .then_some(Message::EventOccurred(event));
            }
            let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = &event else { return None };
            match key {
                Key::Named(Named::Escape) => Some(Message::Escape),
                Key::Named(Named::F1 | Named::F3 | Named::F4 | Named::F5 | Named::F8 | Named::F11) => Some(Message::EventOccurred(event)),
                Key::Character(c) if modifiers.command() && !modifiers.alt() && is_app_shortcut(c) => {
                    Some(Message::EventOccurred(event))
                }
                _ => None,
            }
        });
        // A timer only while something is waiting on time or on an unannounced result.
        let every = |ms| time::every(Duration::from_millis(ms)).map(|_| Message::Tick);
        let ticker = if self.lsp.is_some() || self.terminal.is_running() {
            every(100)
        } else if self.maps_are_stale() {
            every(200)
        } else if self.toast_at.is_some() || self.session_dirty_at.is_some() || self.left == Some(LeftTab::Symbols) {
            every(500)
        } else {
            Subscription::none()
        };
        if self.self_test {
            Subscription::batch([events, ticker, window::frames().map(Message::Frame)])
        } else {
            let close = window::close_requests().map(|_| Message::CloseRequested);
            Subscription::batch([events, ticker, close])
        }
    }
}

/// Ctrl shortcuts that work while a text field has focus; editing keys such as Ctrl+C stay with the field.
fn is_app_shortcut(key: &str) -> bool {
    matches!(key.to_ascii_lowercase().as_str(), "f" | "g" | "h" | "m" | "n" | "o" | "p" | "q" | "r" | "s" | "`" | "+" | "-")
}

fn git_status(root: &Path) -> Option<GitStatus> {
    let out = crate_core::command("git").current_dir(root).args(["status", "--porcelain", "-b", "-z"]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let top = crate_core::command("git").current_dir(root).args(["rev-parse", "--show-toplevel"]).output().ok()?;
    let top = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    Some(parse_git_status(&text, &top))
}

fn parse_git_status(text: &str, top: &Path) -> GitStatus {
    let mut status = GitStatus { branch: String::new(), files: Vec::new() };
    let mut fields = text.split('\0');
    while let Some(field) = fields.next() {
        if let Some(branch) = field.strip_prefix("## ") {
            status.branch = branch.split("...").next().unwrap_or(branch).to_owned();
        } else if let (Some(state), Some(path)) = (field.get(..2), field.get(3..)) {
            if state.starts_with(['R', 'C']) {
                fields.next(); // the old name follows a rename or copy
            }
            status.files.push((state.trim().to_owned(), top.join(path)));
        }
    }
    status
}

/// Definitions found by their keywords, as `(line, "keyword name")`.
fn outline(text: &str) -> Vec<(usize, String)> {
    const MODIFIERS: [&str; 10] =
        ["pub", "pub(crate)", "pub(super)", "async", "unsafe", "export", "default", "static", "const", "abstract"];
    const KEYWORDS: [&str; 13] = [
        "fn", "struct", "enum", "trait", "impl", "mod", "class", "def", "function", "interface", "union", "namespace",
        "macro_rules!",
    ];
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let mut words = line.split_whitespace().skip_while(|w| MODIFIERS.contains(w));
        let Some(keyword) = words.next() else { continue };
        if keyword == "impl" || keyword.starts_with("impl<") {
            out.push((i, line.trim().trim_end_matches('{').trim_end().to_owned()));
        } else if KEYWORDS.contains(&keyword) {
            let name: String = words
                .next()
                .unwrap_or_default()
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
                .collect();
            if !name.is_empty() {
                out.push((i, format!("{keyword} {name}")));
            }
        }
    }
    out
}

fn parse_quick_open_query(q: &str) -> (&str, Option<usize>) {
    if let Some(colon) = q.find(':') {
        let base = &q[..colon];
        let line_str = q[colon + 1..].split(':').next().unwrap_or("");
        let line = line_str.parse::<usize>().ok().map(|n| n.saturating_sub(1));
        (base, line)
    } else {
        (q, None)
    }
}

#[cfg(windows)]
fn mem_mb() -> (f64, f64) {
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc as *mut _ as *mut _, pmc.cb) != 0 {
            return (
                pmc.WorkingSetSize as f64 / (1024.0 * 1024.0),
                pmc.PrivateUsage as f64 / (1024.0 * 1024.0),
            );
        }
    }
    (0.0, 0.0)
}

#[cfg(not(windows))]
fn mem_mb() -> (f64, f64) {
    (0.0, 0.0)
}

const WINDOW_ICON_RGBA: &[u8] = include_bytes!("../../../assets/icons/crate-64.rgba");

/// Linux desktops match a window to its menu entry by this name; a Flatpak's entry carries its own.
#[cfg(target_os = "linux")]
fn platform_settings() -> window::settings::PlatformSpecific {
    let application_id = std::env::var("FLATPAK_ID").unwrap_or_else(|_| "crate".to_owned());
    window::settings::PlatformSpecific { application_id, ..Default::default() }
}

#[cfg(not(target_os = "linux"))]
fn platform_settings() -> window::settings::PlatformSpecific {
    Default::default()
}

fn main() -> iced::Result {
    // A release build on Windows has no console of its own, so a double click opens no black window.
    // Started from a terminal, it borrows that one for what it prints.
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let self_test = raw_args.iter().any(|a| a == "--self-test");
    let force_new = raw_args.iter().any(|a| a == "--new");
    let file_args: Vec<String> = raw_args
        .into_iter()
        .filter(|a| a != "--self-test" && a != "--new")
        .collect();

    let icon = window::icon::from_rgba(WINDOW_ICON_RGBA.to_vec(), 64, 64).ok();
    iced::application(App::title, App::update, App::view)
        .settings(iced::Settings { default_text_size: ui::UI_SIZE.into(), ..Default::default() })
        .default_font(ui::UI_FONT)
        .window(window::Settings { platform_specific: platform_settings(), size: Size::new(1280.0, 800.0), min_size: Some(Size::new(ui::menu_bar_width().ceil().clamp(720.0, 1280.0), 420.0)), icon, ..Default::default() })
        .theme(App::theme)
        .subscription(App::subscription)
        .exit_on_close_request(false)
        .run_with(move || App::new(self_test, force_new, file_args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_status_reads_branch_renames_and_spaces() {
        let s = parse_git_status("## main...origin/main\0 M a b.rs\0R  new.rs\0old.rs\0?? x\0", Path::new("/r"));
        assert_eq!(s.branch, "main");
        let files: Vec<_> = s.files.iter().map(|(st, p)| (st.as_str(), p.clone())).collect();
        let at = |n: &str| Path::new("/r").join(n);
        assert_eq!(files, vec![("M", at("a b.rs")), ("R", at("new.rs")), ("??", at("x"))]);
    }

    #[test]
    fn menu_shortcuts_edit_the_document() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        app.doc_langs.insert(id, LangId::Python);
        let press = |app: &mut App, key: Key, modifiers: Modifiers, text: Option<&str>| {
            let _ = app.handle_key(key, modifiers, text.map(str::to_owned));
        };
        let letter = |app: &mut App, c: &str, modifiers| press(app, Key::Character(c.into()), modifiers, None);
        let named = |app: &mut App, key| press(app, Key::Named(key), Modifiers::empty(), None);
        let text = |app: &App| app.docs.get(id).unwrap().buffer.text();
        let (ctrl, shift, alt) = (Modifiers::CTRL, Modifiers::SHIFT, Modifiers::ALT);

        let _ = app.update(Message::PasteText(Some("one two\n  three".into())));
        letter(&mut app, "a", ctrl);
        letter(&mut app, "u", ctrl);
        assert_eq!(text(&app), "ONE TWO\n  THREE");
        letter(&mut app, "z", ctrl);
        assert_eq!(text(&app), "one two\n  three");
        letter(&mut app, "z", ctrl | shift);
        assert_eq!(text(&app), "ONE TWO\n  THREE");
        letter(&mut app, "a", ctrl);
        letter(&mut app, "u", ctrl | shift);
        letter(&mut app, "a", ctrl);
        letter(&mut app, "u", ctrl | alt);
        assert_eq!(text(&app), "One Two\n  Three");

        letter(&mut app, "/", ctrl);
        assert_eq!(text(&app), "# One Two\n#   Three");
        letter(&mut app, "/", ctrl);
        letter(&mut app, "j", ctrl);
        assert_eq!(text(&app), "One Two Three");

        // AltGr types its character, though it arrives as Ctrl+Alt.
        named(&mut app, Named::End);
        press(&mut app, Key::Character("u".into()), ctrl | alt, Some("\u{20ac}"));
        assert_eq!(text(&app), "One Two Three\u{20ac}");

        named(&mut app, Named::Home);
        named(&mut app, Named::Insert);
        press(&mut app, Key::Character("x".into()), Modifiers::empty(), Some("XY"));
        assert_eq!(text(&app), "XYe Two Three\u{20ac}");
        named(&mut app, Named::Insert);

        let _ = app.run(Cmd::ReadOnly);
        press(&mut app, Key::Character("q".into()), Modifiers::empty(), Some("q"));
        named(&mut app, Named::Backspace);
        let _ = app.update(Message::PasteText(Some("no".into())));
        assert_eq!(text(&app), "XYe Two Three\u{20ac}");
        let _ = app.run(Cmd::ReadOnly);

        assert!(!app.find_open);
        letter(&mut app, "r", ctrl);
        assert!(app.find_open && app.find_show_replace);
        let wrap = app.prefs.wrap;
        named(&mut app, Named::F10);
        assert_ne!(app.prefs.wrap, wrap);
    }

    #[test]
    fn everyday_editing_works_as_in_kate() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        let vs = app.active_vs;
        let key = |app: &mut App, key: Named, m: Modifiers| {
            let _ = app.handle_key(Key::Named(key), m, None);
        };
        let text = |app: &App| app.docs.get(id).unwrap().buffer.text();
        let chosen = |app: &App| app.active_selection_range(id).map(|(a, b)| text(app)[a..b].to_owned());
        let at = |app: &App| (app.active_cursor().line, app.active_cursor().col);
        let put = |app: &mut App, line, col| app.set_active_cursor(id, Cursor::new(line, col), false, false);
        let (none, ctrl, shift) = (Modifiers::empty(), Modifiers::CTRL, Modifiers::SHIFT);
        let _ = app.update(Message::PasteText(Some("fn main() {\n    one two\n}".into())));

        // Words.
        put(&mut app, 1, 4);
        key(&mut app, Named::ArrowRight, ctrl);
        assert_eq!(at(&app), (1, 8));
        key(&mut app, Named::ArrowRight, ctrl | shift);
        assert_eq!(chosen(&app).as_deref(), Some("two"));
        key(&mut app, Named::ArrowLeft, ctrl);
        assert_eq!((at(&app), chosen(&app)), ((1, 8), None));
        key(&mut app, Named::Backspace, ctrl);
        assert_eq!(text(&app), "fn main() {\n    two\n}");
        key(&mut app, Named::Delete, ctrl);
        assert_eq!(text(&app), "fn main() {\n    \n}");

        // Home stops at the first letter, then at the margin.
        put(&mut app, 0, 0);
        let _ = app.update(Message::PasteText(Some("  ".into())));
        put(&mut app, 0, 6);
        key(&mut app, Named::Home, none);
        assert_eq!(at(&app), (0, 2));
        key(&mut app, Named::Home, none);
        assert_eq!(at(&app), (0, 0));
        key(&mut app, Named::Home, none);
        assert_eq!(at(&app), (0, 2));

        // Enter keeps the indentation.
        put(&mut app, 0, 13);
        key(&mut app, Named::Enter, none);
        assert_eq!((text(&app).lines().nth(1), at(&app)), (Some("  "), (1, 2)));

        // Tab and Shift+Tab move the chosen lines.
        app.press_at(vs, id, Cursor::new(0, 3));
        app.current_modifiers = shift;
        app.press_at(vs, id, Cursor::new(1, 1));
        app.current_modifiers = none;
        app.dragging = None;
        assert_eq!(chosen(&app).as_deref(), Some("n main() {\n "), "Shift+click extends");
        let before = text(&app);
        key(&mut app, Named::Tab, none);
        let after = text(&app);
        assert!(after.starts_with("      fn main() {\n      \n"), "{after:?}");
        key(&mut app, Named::Tab, shift);
        assert_eq!(text(&app), before);
    }

    #[test]
    fn clicks_choose_words_and_lines() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let _ = app.update(Message::NewDoc);
        let id = app.active_doc_id().unwrap();
        let vs = app.active_vs;
        let _ = app.update(Message::PasteText(Some("alpha beta gamma\nsecond".into())));
        let chosen = |app: &App| app.active_selection_range(id).map(|(a, b)| app.docs.get(id).unwrap().buffer.text()[a..b].to_owned());
        app.press_at(vs, id, Cursor::new(0, 8));
        assert_eq!(chosen(&app), None);
        app.press_at(vs, id, Cursor::new(0, 8));
        assert_eq!(chosen(&app).as_deref(), Some("beta"));
        app.press_at(vs, id, Cursor::new(0, 8));
        assert_eq!(chosen(&app).as_deref(), Some("alpha beta gamma\n"));
        app.press_at(vs, id, Cursor::new(0, 8));
        assert_eq!(chosen(&app), None, "a fourth click starts over");

        // Dragging after a double click takes whole words.
        app.press_at(vs, id, Cursor::new(0, 8));
        app.drag_to(vs, id, Cursor::new(0, 13));
        assert_eq!(chosen(&app).as_deref(), Some("beta gamma"));
        app.drag_to(vs, id, Cursor::new(0, 2));
        assert_eq!(chosen(&app).as_deref(), Some("alpha beta"));
        app.dragging = None;

        // A right click inside the selection keeps it; outside, it moves the cursor.
        app.right_press_at(vs, id, Cursor::new(0, 3));
        assert_eq!((app.menu, chosen(&app).as_deref()), (Some(MenuId::Context), Some("alpha beta")));
        app.right_press_at(vs, id, Cursor::new(1, 2));
        assert_eq!((app.active_cursor(), chosen(&app)), (Cursor::new(1, 2), None));
        let labels: Vec<String> = app
            .menu_entries(MenuId::Context)
            .into_iter()
            .filter_map(|e| match e {
                menu::Entry::Item(item) => Some(item.label),
                menu::Entry::Separator => None,
            })
            .collect();
        for wanted in ["Undo", "Cut", "Copy", "Paste", "Select All", "Toggle Bookmark"] {
            assert!(labels.iter().any(|l| l == i18n::t(wanted)), "{wanted} in {labels:?}");
        }
    }

    #[test]
    fn a_dropped_file_opens() {
        let (mut app, _) = App::new(true, true, Vec::new());
        let file = std::env::temp_dir().join(format!("crate-drop-{}.txt", std::process::id()));
        std::fs::write(&file, "dropped").unwrap();
        let _ = app.update(Message::EventOccurred(Event::Window(window::Event::FileDropped(file.clone()))));
        let opened = app.active_doc_id().and_then(|id| app.docs.get(id)).map(|d| d.buffer.text());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(opened.as_deref(), Some("dropped"));
    }

    #[test]
    fn outline_finds_definitions() {
        let src = "pub(crate) async fn run(x: u8) {}\nimpl App {\n    fn a() {}\n}\nclass Foo(Bar):\nlet fnord = 1;\n";
        let names: Vec<_> = outline(src).into_iter().collect();
        let want = [(0, "fn run"), (1, "impl App"), (2, "fn a"), (4, "class Foo")];
        assert_eq!(names, want.map(|(l, n)| (l, n.to_owned())));
    }
}
