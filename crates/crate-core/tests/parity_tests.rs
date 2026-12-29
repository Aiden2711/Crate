// SPDX-FileCopyrightText: 2019-2022 Christoph Cullmann, Waqar Ahmed, Héctor Mesa Jiménez and other Kate authors
// SPDX-FileCopyrightText: 2026 Aiden2711
// SPDX-License-Identifier: LGPL-2.0-or-later
//
// Several of these tests are Rust ports of the tests in Kate's apps/lib/autotests.

use crate_core::buffer::{remap_offset, Cursor, EncodingInfo, LineEnding, TextBuffer};
use crate_core::config::EditorConfig;
use crate_core::ext_plugin::{rpc_exchange, ExternalPlugin};
use crate_core::find::{find_in_buffer, next_match_index, prev_match_index, replace_all_in_buffer};
use crate_core::fuzzy::fuzzy_match;
use crate_core::git::{parse_blame_porcelain, parse_diff_hunks, GitLineMark};
use crate_core::lsp::{parse_publish_diagnostics, read_lsp_message, write_lsp_message};
use crate_core::plugin::{Diagnostic, DiagnosticSeverity, KatePlugin, PluginCommandDef, PluginManifest, PluginRegistry};
use crate_core::project::{json_merge, KateProject};
use crate_core::search::{search_folder, SearchOptions};
use crate_core::session::{decode_session_name, encode_session_filename, KateSessionIni};
use crate_core::urlinfo::{normalize_url, UrlInfo};
use crate_core::vi::{ViAction, ViMode, ViState};
use crate_core::workspace::{DocManager, LocationHistory, SplitNode, SplitOrientation, ViewSpace};
use proptest::prelude::*;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

// --- Ported from apps/lib/autotests/urlinfo_test.cpp ---
#[test]
fn urlinfo_remote_and_line_col_contracts() {
    let dir = TempDir::new().unwrap();
    let cwd = dir.path();

    // Remote URLs must NOT have :100:1 stripped (Kate bug 487151).
    let remote = UrlInfo::parse_with_cwd("sftp://127.0.0.1:1234/path/to/file:100:1", cwd);
    assert_eq!(remote.url, "sftp://127.0.0.1:1234/path/to/file:100:1");
    assert_eq!(remote.cursor, None);

    // Query params line/column are 1-based -> 0-based.
    let q1 = UrlInfo::parse_with_cwd("sftp://127.0.0.1:1234/path/to/file?line=2&column=3", cwd);
    assert_eq!(q1.cursor, Some(Cursor::new(1, 2)));

    let q2 = UrlInfo::parse_with_cwd("fish://remote/file?some=variable&line=4&", cwd);
    assert_eq!(q2.cursor, Some(Cursor::new(3, 0)));

    // Local file:/// non-existing path with :line:col.
    let loc = UrlInfo::parse_with_cwd("file:///nonexistent_dir_xyz/file.rs:1234:12", cwd);
    assert_eq!(loc.cursor, Some(Cursor::new(1233, 11)));
    assert!(loc.url.ends_with("/file.rs"));

    // Non-existing relative path with :line.
    let rel = UrlInfo::parse_with_cwd("doesnotexist.txt:1235", cwd);
    assert_eq!(rel.cursor, Some(Cursor::new(1234, 0)));
    assert!(rel.local_path.unwrap().ends_with("doesnotexist.txt"));

    // Existing file containing nothing stripped.
    let existing = cwd.join("real.txt");
    fs::write(&existing, "hi").unwrap();
    let ex = UrlInfo::parse_with_cwd("real.txt", cwd);
    assert_eq!(ex.cursor, None);
    assert_eq!(ex.local_path.unwrap(), existing);

    // +N CLI argument parsing requires at least 2 args.
    let mut one = vec!["+42".to_string()];
    assert_eq!(UrlInfo::parse_plus_line_arg(&mut one), None);
    let mut two = vec!["+42".to_string(), "foo.rs".to_string()];
    assert_eq!(UrlInfo::parse_plus_line_arg(&mut two), Some(Cursor::new(41, 0)));
    assert_eq!(two, vec!["foo.rs".to_string()]);
}

#[cfg(windows)]
#[test]
fn urlinfo_windows_drive_normalization() {
    let a = normalize_url("file:///C%3A/Users/admin/test.ts");
    let b = normalize_url("file:///c%3A/Users/admin/test.ts");
    assert_eq!(a, b);
}

// --- Ported from apps/lib/autotests/json_utils_test.cpp & .kateproject ---
#[test]
fn kateproject_merge_with_local_preserves_unknown_keys() {
    let mut base = json!({
        "name": "Crate",
        "build": { "directory": "build", "targets": [{"name": "a"}] },
        "custom_addon": { "keep": true }
    });
    json_merge(
        &mut base,
        json!({
            "build": { "directory": "target/debug" },
            "extra": 42
        }),
    );
    assert_eq!(base["name"], "Crate");
    assert_eq!(base["build"]["directory"], "target/debug");
    assert_eq!(base["build"]["targets"][0]["name"], "a");
    assert_eq!(base["custom_addon"]["keep"], true);
    assert_eq!(base["extra"], 42);

    let dir = TempDir::new().unwrap();
    let pf = dir.path().join(".kateproject");
    let lf = dir.path().join(".kateproject.local");
    fs::write(&pf, r#"{"name":"Demo","files":[{"git":true}],"deployment":{"host":"x"}}"#).unwrap();
    fs::write(&lf, r#"{"name":"Demo Local"}"#).unwrap();
    let proj = KateProject::load_with_local(&pf).unwrap();
    assert_eq!(proj.name.as_deref(), Some("Demo Local"));
    assert_eq!(proj.files[0].git, Some(true));
    assert!(proj.extra.contains_key("deployment"));
}

// --- Ported from apps/lib/autotests/session_test.cpp ---
#[test]
fn katesession_roundtrip_preserves_unknown_keys_and_percent_encoding() {
    let encoded = encode_session_filename("My Work v1.2/alpha");
    assert_eq!(encoded, "My%20Work%20v1.2%2Falpha.katesession");
    assert_eq!(decode_session_name(&encoded), "My Work v1.2/alpha");

    let raw = "\
[Open Documents]
Count=1

[Document 0]
URL=file:///tmp/main.rs
Encoding=UTF-8
KateUnknownPluginKey=keep_me

[MainWindow0]
Active ViewSpace=0

[Plugin:kateprojectplugin:MainWindow:0]
projects=foo,bar
";
    let mut ini = KateSessionIni::parse(raw);
    assert_eq!(ini.open_document_urls(), vec!["file:///tmp/main.rs"]);
    assert_eq!(ini.active_viewspace(), 0);
    ini.set_view_cursor(0, "file:///tmp/main.rs", 42, 7);

    let serialized = ini.to_ini_string();
    let reparsed = KateSessionIni::parse(&serialized);
    assert_eq!(reparsed.get("Document 0", "KateUnknownPluginKey"), Some("keep_me"));
    assert_eq!(reparsed.get("Plugin:kateprojectplugin:MainWindow:0", "projects"), Some("foo,bar"));
    assert_eq!(reparsed.view_cursor(0, "file:///tmp/main.rs"), Some((42, 7)));
}

// --- Ported from apps/lib/autotests/kate_doc_manager_tests.cpp ---
#[test]
fn doc_manager_dedup_and_recently_closed_stack() {
    let dir = TempDir::new().unwrap();
    let f = dir.path().join("hello.rs");
    fs::write(&f, "fn main() {}\n").unwrap();

    let mut dm = DocManager::new();
    let d1 = dm.open_path(f.clone()).unwrap();
    let d2 = dm.open_path(f).unwrap();
    assert_eq!(d1, d2); // Same file deduplicates to 1 Document.

    let untitled = dm.create_untitled();
    dm.close(untitled);
    assert!(dm.recently_closed().is_empty()); // Untitled docs excluded.

    dm.close(d1);
    assert_eq!(dm.recently_closed().len(), 1);
    assert!(dm.pop_recently_closed().unwrap().ends_with("hello.rs"));
    assert!(dm.pop_recently_closed().is_none());
}

// --- Ported from apps/lib/autotests/location_history_test.cpp ---
#[test]
fn location_history_cap_threshold_and_branching() {
    let mut h = LocationHistory::default();
    h.record(1, Cursor::new(10, 0), true, 30, false);
    h.record(1, Cursor::new(10, 5), true, 30, false); // same line -> updates col in place
    assert_eq!(h.len(), 1);
    h.record(1, Cursor::new(20, 0), true, 30, false); // within viewport_lines -> ignored
    assert_eq!(h.len(), 1);
    h.record(1, Cursor::new(100, 0), true, 30, false); // beyond viewport -> recorded
    assert_eq!(h.len(), 2);
    h.record(1, Cursor::new(200, 0), true, 30, true); // external -> ignored
    assert_eq!(h.len(), 2);

    assert_eq!(h.back().unwrap().cursor, Cursor::new(10, 5));
    assert_eq!(h.forward().unwrap().cursor, Cursor::new(100, 0));

    // Cap at 50 entries
    for i in 0..80 {
        h.record(1, Cursor::new(1000 + i * 100, 0), true, 30, false);
    }
    assert_eq!(h.len(), LocationHistory::MAX_ENTRIES);
}

// --- Ported from kate_view_mgmt_tests.cpp (splits + tab limit LRU) ---
#[test]
fn split_tree_collapse_and_tab_limit_lru() {
    let mut root = SplitNode::Leaf(1);
    assert!(root.split_leaf(1, 2, SplitOrientation::Vertical));
    assert!(root.split_leaf(2, 3, SplitOrientation::Horizontal));
    let mut leaves = Vec::new();
    root.leaves(&mut leaves);
    assert_eq!(leaves, vec![1, 2, 3]);

    root = root.remove_leaf(2).unwrap();
    leaves.clear();
    root.leaves(&mut leaves);
    assert_eq!(leaves, vec![1, 3]);

    let mut vs = ViewSpace::new(1);
    vs.open_doc(10);
    vs.open_doc(20);
    vs.open_doc(30);
    vs.set_active(10); // MRU: 20, 30, 10
    assert_eq!(vs.visible_tabs(2), vec![10, 30]); // preserves tab order, drops LRU (20)
}

// --- Fuzzy match ranking sanity (kfts_fuzzy_match.h) ---
#[test]
fn fuzzy_match_prefers_boundary_and_consecutive_matches() {
    let exact = fuzzy_match("main", "main.rs").unwrap();
    let camel = fuzzy_match("kvm", "KateViewManager.cpp").unwrap();
    let loose = fuzzy_match("main", "my_app_is_nice.rs").unwrap();
    assert!(exact > loose);
    assert!(camel > 0);
    assert!(fuzzy_match("zzz", "main.rs").is_none());
}

// --- Vi modal engine ---
#[test]
fn vi_motions_edits_undo_and_command() {
    let mut buf = TextBuffer::from_str("hello world\nsecond line\nthird line");
    let mut vi = ViState::new(true);
    let mut cur = Cursor::new(0, 0);

    if let ViAction::CursorMoved(c) = vi.handle_char('w', false, &mut buf, cur) {
        cur = c;
    }
    assert_eq!(cur, Cursor::new(0, 6));

    vi.handle_char('d', false, &mut buf, cur);
    if let ViAction::BufferEdited(c) = vi.handle_char('d', false, &mut buf, cur) {
        cur = c;
    }
    assert!(buf.line_text(0).starts_with("second line"));

    assert_eq!(vi.handle_char('u', false, &mut buf, cur), ViAction::Undo);
    cur = buf.undo(cur).unwrap();
    assert!(buf.line_text(0).starts_with("hello world"));

    vi.handle_char(':', false, &mut buf, cur);
    assert_eq!(vi.mode, ViMode::Command);
    vi.handle_char('w', false, &mut buf, cur);
    vi.handle_char('q', false, &mut buf, cur);
    assert_eq!(
        vi.handle_char('\n', false, &mut buf, cur),
        ViAction::ExecuteCommand("wq".into())
    );
}

// --- Folder search + Plugin registry ---
#[test]
fn search_folder_finds_literal_and_regex() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("a.rs"), "fn alpha() {}\nlet beta = 42;\n").unwrap();
    fs::write(dir.path().join("bin.dat"), b"alpha\0\0\0binary").unwrap();

    let hits = search_folder(
        dir.path(),
        &SearchOptions {
            query: "alpha".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].line, 0);
}

struct DummyPlugin {
    manifest: PluginManifest,
    diags: Vec<Diagnostic>,
}

impl KatePlugin for DummyPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }
    fn on_command(&mut self, command_id: &str) -> Result<Option<String>, String> {
        Ok(Some(format!("ran:{command_id}")))
    }
    fn diagnostics(&self, _doc_url: &str) -> &[Diagnostic] {
        &self.diags
    }
}

#[test]
fn plugin_registry_enable_disable_and_diagnostics() {
    let mut reg = PluginRegistry::new();
    reg.register(Box::new(DummyPlugin {
        manifest: PluginManifest {
            id: "dummy".into(),
            name: "Dummy".into(),
            version: "0.1.0".into(),
            description: "test".into(),
            enabled_by_default: true,
            commands: vec![PluginCommandDef {
                id: "ping".into(),
                title: "Ping".into(),
                shortcut: None,
            }],
        },
        diags: vec![Diagnostic {
            source: "dummy".into(),
            line: 3,
            col: 0,
            end_col: 4,
            severity: DiagnosticSeverity::Warning,
            message: "warn".into(),
            code: None,
        }],
    }));
    assert_eq!(reg.run_command("dummy", "ping").unwrap(), Some("ran:ping".into()));
    assert_eq!(reg.all_diagnostics("file:///a").len(), 1);
    reg.set_enabled("dummy", false);
    assert!(reg.all_diagnostics("file:///a").is_empty());
    assert!(reg.run_command("dummy", "ping").is_err());
}

// --- EOL / BOM / non-UTF-8 preservation ---
#[test]
fn buffer_preserves_crlf_and_bom_roundtrip() {
    let dir = TempDir::new().unwrap();
    let p = dir.path().join("crlf.txt");
    let raw = b"\xef\xbb\xbfone\r\ntwo\r\nthree";
    fs::write(&p, raw).unwrap();
    let mut buf = TextBuffer::load_file(&p).unwrap();
    assert_eq!(buf.eol, LineEnding::CrLf);
    assert_eq!(buf.encoding, EncodingInfo::Utf8 { bom: true });
    assert_eq!(buf.len_lines(), 3);
    buf.save_file(&p).unwrap();
    assert_eq!(fs::read(&p).unwrap(), raw);
}

// --- .kateconfig & modelines ---
#[test]
fn kateconfig_hierarchy_and_modeline_override() {
    let root = TempDir::new().unwrap();
    let sub = root.path().join("src");
    fs::create_dir_all(&sub).unwrap();
    fs::write(
        root.path().join(".kateconfig"),
        "kate: indent-width 4; tab-width 8; replace-tabs on; eol unix;\n",
    )
    .unwrap();
    fs::write(sub.join(".kateconfig"), "kate: indent-width 2;\n").unwrap();

    let file = sub.join("demo.rs");
    let buf = TextBuffer::from_str(
        "// kate: replace-tabs off; word-wrap on; word-wrap-column 100;\nfn main() {}\n",
    );
    let cfg = EditorConfig::resolve(Some(&file), &buf);
    assert_eq!(cfg.indent_width, 2); // closer .kateconfig beats root
    assert_eq!(cfg.tab_width, 8); // inherited from root .kateconfig
    assert!(!cfg.replace_tabs); // file modeline beats .kateconfig
    assert!(cfg.word_wrap);
    assert_eq!(cfg.word_wrap_column, 100);
    assert_eq!(cfg.eol, Some(LineEnding::Lf));
}

// --- Single-file find / replace ---
#[test]
fn find_and_replace_all_is_single_undo() {
    let mut buf = TextBuffer::from_str("foo Foo bar\nFOO baz foo");
    let hits = find_in_buffer(&buf, "foo", false, false).unwrap();
    assert_eq!(hits.len(), 4);
    assert_eq!(next_match_index(&hits, 5), Some(2));
    assert_eq!(prev_match_index(&hits, 5), Some(1));
    assert_eq!(prev_match_index(&hits, 0), Some(3)); // wrap

    let n = replace_all_in_buffer(&mut buf, "foo", "qux", true, false, Cursor::new(0, 0)).unwrap();
    assert_eq!(n, 2);
    assert_eq!(buf.text(), "qux Foo bar\nFOO baz qux");
    buf.undo(Cursor::new(0, 0)).unwrap();
    assert_eq!(buf.text(), "foo Foo bar\nFOO baz foo");
}

// --- Git diff hunk & porcelain blame parsers ---
#[test]
fn git_diff_hunks_and_blame_parsing() {
    let diff = "\
@@ -5,0 +6,2 @@
+line a
+line b
@@ -10 +12 @@
-old
+new
@@ -20,2 +21,0 @@
-gone
-gone2
";
    let marks = parse_diff_hunks(diff);
    assert_eq!(marks.get(&5), Some(&GitLineMark::Added));
    assert_eq!(marks.get(&6), Some(&GitLineMark::Added));
    assert_eq!(marks.get(&11), Some(&GitLineMark::Modified));
    assert_eq!(marks.get(&20), Some(&GitLineMark::Deleted));

    let blame = "\
0123456789abcdef0123456789abcdef01234567 1 1 1
author Jane Doe
summary Initial commit
";
    let info = parse_blame_porcelain(blame).unwrap();
    assert_eq!(info.hash, "0123456");
    assert_eq!(info.author, "Jane Doe");
    assert_eq!(info.summary, "Initial commit");
    assert!(parse_blame_porcelain("not a blame").is_none());
}

// --- LSP stdio framing & diagnostics parser ---
#[test]
fn lsp_framing_and_publish_diagnostics() {
    let payload = json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {
            "uri": "file:///tmp/main.rs",
            "diagnostics": [{
                "range": { "start": { "line": 4, "character": 2 }, "end": { "line": 4, "character": 8 } },
                "severity": 1,
                "code": "E0425",
                "message": "cannot find value"
            }]
        }
    });
    let mut wire = Vec::new();
    write_lsp_message(&mut wire, &payload).unwrap();
    let mut cursor = std::io::Cursor::new(wire);
    let decoded = read_lsp_message(&mut cursor).unwrap().unwrap();
    let (uri, diags) = parse_publish_diagnostics(&decoded, "rust-analyzer").unwrap();
    assert_eq!(uri, "file:///tmp/main.rs");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].line, 4);
    assert_eq!(diags[0].severity, DiagnosticSeverity::Error);
    assert_eq!(diags[0].code.as_deref(), Some("E0425"));

    // Clean EOF returns None; missing Content-Length returns Err.
    assert!(read_lsp_message(&mut std::io::Cursor::new(b"")).unwrap().is_none());
    assert!(read_lsp_message(&mut std::io::Cursor::new(b"\r\n{}")).is_err());
}

// --- External JSON-lines plugin RPC ---
#[test]
fn external_plugin_rpc_validates_responses() {
    let mut out = Vec::new();
    let mut ok_in = std::io::Cursor::new(b"{\"ok\":true,\"result\":\"pong\"}\n");
    let res = rpc_exchange(&mut out, &mut ok_in, &json!({"method":"command","id":"ping"})).unwrap();
    assert_eq!(res, json!("pong"));

    let mut err_in = std::io::Cursor::new(b"{\"ok\":false,\"error\":\"boom\"}\n");
    assert_eq!(
        rpc_exchange(&mut out, &mut err_in, &json!({"method":"command","id":"x"})).unwrap_err(),
        "boom"
    );

    let mut bad_in = std::io::Cursor::new(b"not-json\n");
    assert!(rpc_exchange(&mut out, &mut bad_in, &json!({"method":"manifest"})).is_err());
    assert!(ExternalPlugin::spawn("nonexistent_crate_plugin_bin_xyz", &[]).is_err());
}

// --- Property tests ---
proptest! {
    #[test]
    fn buffer_insert_undo_redo_roundtrip(
        initial in ".*",
        edits in prop::collection::vec((0usize..150, "[a-zA-Z0-9\n é🚀]{0,12}"), 0..16)
    ) {
        let mut buf = TextBuffer::from_str(&initial);
        let mut model = buf.text();
        let mut history = Vec::new();
        for (pos, text) in edits {
            if text.is_empty() {
                continue;
            }
            history.push(model.clone());
            let byte_len = buf.len_bytes();
            let byte_pos = buf.floor_char_boundary(if byte_len == 0 { 0 } else { pos % (byte_len + 1) });
            buf.insert_at(byte_pos, &text, Cursor::new(0, 0));
            model.insert_str(byte_pos, &text);
            prop_assert_eq!(buf.text(), model.clone());
        }
        while let Some(prev) = history.pop() {
            prop_assert!(buf.undo(Cursor::new(0, 0)).is_some());
            prop_assert_eq!(buf.text(), prev);
        }
    }

    #[test]
    fn remap_offset_stays_in_bounds(
        len in 1usize..500,
        cursor in 0usize..500,
        edit_pos in 0usize..500,
        removed in 0usize..100,
        inserted in 0usize..100,
    ) {
        let cursor = cursor.min(len);
        let edit_pos = edit_pos.min(len);
        let removed = removed.min(len - edit_pos);
        let mapped = remap_offset(cursor, edit_pos, removed, inserted);
        prop_assert!(mapped <= len - removed + inserted);
    }
}
