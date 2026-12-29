pub mod buffer;
pub mod config;
pub mod ext_plugin;
pub mod find;
mod fold;
pub mod fuzzy;
pub mod git;
pub mod lsp;
pub mod marks;
mod motion;
pub mod plugin;
pub mod project;
pub mod search;
pub mod session;
pub mod urlinfo;
pub mod vi;
pub mod workspace;

pub use buffer::{Cursor, EncodingInfo, LineEnding, TextBuffer};
pub use config::EditorConfig;
pub use ext_plugin::{ExternalPlugin, ExternalPluginDescriptor, load_plugins_from_dir};
pub use find::{find_in_buffer, find_in_str, next_match_index, prev_match_index, replace_all_in_buffer};
pub use fuzzy::fuzzy_match;
pub use git::{git_blame_line, git_line_markers, GitBlameInfo, GitLineMark};
pub use lsp::{default_lsp_for_language, LspClient, LspEvent};
pub use plugin::{Diagnostic, DiagnosticSeverity, KatePlugin, PluginCommandDef, PluginManifest, PluginRegistry};
pub use project::KateProject;
pub use search::{search_folder, SearchMatch, SearchOptions};
pub use session::KateSessionIni;
pub use urlinfo::{normalize_url, UrlInfo};
pub use vi::{ViAction, ViMode, ViState};
pub use workspace::{DocId, DocManager, DocViewState, Document, LocationHistory, SplitNode, SplitOrientation, ViewSpace, ViewSpaceId};

/// A command to run another program. On Windows it opens no console window of its own, which a
/// program without a console would otherwise flash for every `git` it runs.
pub fn command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    command
}
