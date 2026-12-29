use crate_core::buffer::{Cursor, EncodingInfo, LineEnding, TextBuffer};
use crate_core::config::EditorConfig;
use crate_core::ext_plugin::load_plugins_from_dir;
use crate_core::find::find_in_buffer;
use crate_core::git::{git_blame_line, git_line_markers, GitLineMark};
use crate_core::lsp::{LspClient, LspEvent};
use crate_core::plugin::{DiagnosticSeverity, PluginRegistry};
use crate_core::project::KateProject;
use crate_core::session::KateSessionIni;
use crate_core::urlinfo::UrlInfo;
use crate_core::vi::{ViAction, ViState};
use crate_core::workspace::{LocationHistory, SplitNode, SplitOrientation};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use tempfile::TempDir;

// --- 1. Real upstream kate-master/.kateproject & .kateconfig compatibility ---
#[test]
fn real_upstream_kate_master_project_and_config_load() {
    let kate_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Kate Source Code")
        .join("kate-master");
    if !kate_root.is_dir() {
        eprintln!("skipping: kate-master not found at {}", kate_root.display());
        return;
    }

    let proj_path = KateProject::find_upward(&kate_root.join("apps/lib")).expect("find .kateproject");
    let proj = KateProject::load_with_local(&proj_path).expect("parse real kate-master .kateproject");
    assert_eq!(proj.name.as_deref(), Some("Kate"));
    assert_eq!(proj.files[0].git, Some(true)); // upstream uses integer 1!
    assert!(proj.exclude_patterns.iter().any(|p| p == "^po"));
    assert!(proj.build.is_some());

    let cpp_sample = kate_root.join("apps/lib/kateapp.cpp");
    let buf = TextBuffer::load_file(&cpp_sample).expect("load kateapp.cpp");
    let cfg = EditorConfig::resolve(Some(&cpp_sample), &buf);
    assert_eq!(cfg.indent_width, 4);
    assert!(cfg.replace_tabs);
    assert_eq!(cfg.indent_mode.as_deref(), Some("cstyle"));
}

// --- 2. Complex multi-window / splitter / plugin .katesession round-trip ---
#[test]
fn realistic_katesession_multi_splitter_roundtrip() {
    let raw = "\
[Open Documents]
Count=2

[Document 0]
URL=file:///C:/Dev/main.rs
Encoding=UTF-8
stashedFile=stash/doc0
checksum=deadbeef

[Document 1]
URL=file:///C:/Dev/lib.rs
Encoding=UTF-8

[Open MainWindows]
Count=1

[MainWindow0]
Active ViewSpace=1

[MainWindow0-Splitter 0]
Orientation=1
Sizes=640,640
Children=MainWindow0-ViewSpace 0,MainWindow0-ViewSpace 1

[MainWindow0-ViewSpace 0]
Active View=0
Count=1
Documents=0
View 0=0

[MainWindow0-ViewSpace 1]
Active View=0
Count=1
Documents=1
View 0=1

[MainWindow0-ViewSpace 1 file:///C:/Dev/lib.rs]
CursorLine=12
CursorColumn=4
";
    let mut ini = KateSessionIni::parse(raw);
    assert_eq!(ini.open_document_urls().len(), 2);
    assert_eq!(ini.active_viewspace(), 1);
    assert_eq!(ini.view_cursor(1, "file:///C:/Dev/lib.rs"), Some((12, 4)));
    assert_eq!(ini.get("Document 0", "stashedFile"), Some("stash/doc0"));
    assert_eq!(ini.get("MainWindow0-Splitter 0", "Sizes"), Some("640,640"));

    ini.set_view_cursor(1, "file:///C:/Dev/lib.rs", 25, 9);
    let reparsed = KateSessionIni::parse(&ini.to_ini_string());
    assert_eq!(reparsed.view_cursor(1, "file:///C:/Dev/lib.rs"), Some((25, 9)));
    assert_eq!(reparsed.get("Document 0", "checksum"), Some("deadbeef"));
}

// --- 3. Real git repo integration test (diff markers + blame) ---
#[test]
fn real_git_repo_markers_and_blame() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipping: git not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.path())
            .args(args)
            .output()
            .expect("run git");
        assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    };

    run_git(&["init"]);
    run_git(&["config", "user.email", "tester@example.com"]);
    run_git(&["config", "user.name", "Crate Tester"]);

    let file = dir.path().join("sample.txt");
    fs::write(&file, "line 1\nline 2\nline 3\nline 4\n").unwrap();
    run_git(&["add", "sample.txt"]);
    run_git(&["commit", "-m", "initial fixture"]);

    // Modify line 2 and append line 5
    fs::write(&file, "line 1\nline TWO\nline 3\nline 4\nline 5\n").unwrap();

    let marks = git_line_markers(&file);
    assert_eq!(marks.get(&1), Some(&GitLineMark::Modified));
    assert_eq!(marks.get(&4), Some(&GitLineMark::Added));

    let blame = git_blame_line(&file, 0).expect("blame line 0");
    assert_eq!(blame.author, "Crate Tester");
    assert_eq!(blame.summary, "initial fixture");
    assert_eq!(blame.hash.len(), 7);
}

// --- 4. Real out-of-process ExternalPlugin E2E test ---
#[test]
fn real_external_plugin_spawn_command_and_registry() {
    if Command::new("python").arg("--version").output().is_err() {
        eprintln!("skipping: python not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let script = dir.path().join("echo_plugin.py");
    fs::write(
        &script,
        r#"import sys, json
for line in sys.stdin:
    req = json.loads(line)
    if req.get("method") == "manifest":
        resp = {"ok": True, "result": {
            "id": "py-echo",
            "name": "Python Echo",
            "version": "1.0.0",
            "description": "E2E test plugin",
            "enabled_by_default": True,
            "commands": [{"id": "hello", "title": "Say Hello", "shortcut": None}]
        }}
    elif req.get("method") == "command" and req.get("id") == "hello":
        resp = {"ok": True, "result": "hello-from-plugin"}
    else:
        resp = {"ok": False, "error": "unknown command"}
    sys.stdout.write(json.dumps(resp) + "\n")
    sys.stdout.flush()
"#,
    )
    .unwrap();

    let desc = dir.path().join("echo.json");
    fs::write(
        &desc,
        serde_json::json!({
            "executable": "python",
            "args": [script.to_string_lossy()]
        })
        .to_string(),
    )
    .unwrap();

    let (loaded, errs) = load_plugins_from_dir(dir.path());
    assert!(errs.is_empty(), "plugin load errors: {errs:?}");
    assert_eq!(loaded.len(), 1);

    let mut reg = PluginRegistry::new();
    for p in loaded {
        reg.register(Box::new(p));
    }
    assert_eq!(
        reg.run_command("py-echo", "hello").unwrap(),
        Some("hello-from-plugin".into())
    );
    assert_eq!(
        reg.run_command("py-echo", "nope").unwrap_err(),
        "unknown command"
    );
}

// --- 5. Real LSP stdio E2E test (deterministic Python mock LSP server) ---
#[test]
fn real_lsp_stdio_handshake_and_diagnostics() {
    if Command::new("python").arg("--version").output().is_err() {
        eprintln!("skipping: python not installed");
        return;
    }
    let dir = TempDir::new().unwrap();
    let server = dir.path().join("mock_lsp.py");
    fs::write(
        &server,
        r#"import sys, json

def read_msg():
    cl = None
    while True:
        line = sys.stdin.buffer.readline()
        if not line:
            return None
        s = line.decode("ascii").strip()
        if not s:
            break
        if s.lower().startswith("content-length:"):
            cl = int(s.split(":", 1)[1].strip())
    return json.loads(sys.stdin.buffer.read(cl).decode("utf-8"))

def write_msg(obj):
    data = json.dumps(obj).encode("utf-8")
    sys.stdout.buffer.write(f"Content-Length: {len(data)}\r\n\r\n".encode("ascii") + data)
    sys.stdout.buffer.flush()

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method")
    if method == "initialize":
        write_msg({"jsonrpc": "2.0", "id": msg["id"], "result": {"capabilities": {}}})
    elif method == "textDocument/didOpen":
        uri = msg["params"]["textDocument"]["uri"]
        write_msg({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": [{
                    "range": {"start": {"line": 2, "character": 0}, "end": {"line": 2, "character": 5}},
                    "severity": 1,
                    "message": "mock syntax error"
                }]
            }
        })
    elif method == "shutdown":
        write_msg({"jsonrpc": "2.0", "id": msg["id"], "result": None})
        break
"#,
    )
    .unwrap();

    let uri = UrlInfo::parse(&dir.path().to_string_lossy()).url;
    let mut client = LspClient::spawn("python", &[server.to_str().unwrap()], &uri).expect("spawn mock lsp");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut got_init = false;
    while Instant::now() < deadline && !got_init {
        for ev in client.poll_events() {
            if matches!(ev, LspEvent::Initialized) {
                got_init = true;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(got_init, "expected LSP Initialized event");

    client.send_initialized().unwrap();
    let doc_uri = crate_core::urlinfo::normalize_url(&format!("{uri}/main.rs"));
    client.did_open(&doc_uri, "rust", "fn main() {\n\nerror\n}").unwrap();

    let mut got_diag = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !got_diag {
        for ev in client.poll_events() {
            if let LspEvent::Diagnostics { uri: u, items } = ev {
                assert_eq!(u, doc_uri);
                assert_eq!(items.len(), 1);
                assert_eq!(items[0].severity, DiagnosticSeverity::Error);
                assert_eq!(items[0].message, "mock syntax error");
                got_diag = true;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(got_diag, "expected LSP Diagnostics event");
    client.shutdown();
}

// --- 6. Live rust-analyzer handshake probe (when installed on host) ---
#[test]
fn live_rust_analyzer_initialize_if_installed() {
    if !Command::new("rust-analyzer")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipping: rust-analyzer component not installed");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let root_uri = UrlInfo::parse(&root.to_string_lossy()).url;
    let mut client = LspClient::spawn("rust-analyzer", &[], &root_uri).expect("spawn rust-analyzer");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut got_init = false;
    while Instant::now() < deadline && !got_init {
        for ev in client.poll_events() {
            if matches!(ev, LspEvent::Initialized) {
                got_init = true;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(got_init, "rust-analyzer did not complete initialize within 10s");
    client.send_initialized().unwrap();
    client.shutdown();
}

// --- 6b. Live rust-analyzer didOpen -> publishDiagnostics -> didChange clear ---
#[test]
fn live_rust_analyzer_did_open_and_did_change_diagnostics() {
    if !Command::new("rust-analyzer")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        eprintln!("skipping: rust-analyzer component not installed");
        return;
    }

    let dir = TempDir::new().unwrap();
    let src_dir = dir.path().join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"ra_probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let main_rs = src_dir.join("main.rs");
    let broken = "fn main() {\n    let x: u32 = \"not_a_number\";\n    let _ = x;\n}\n";
    let fixed = "fn main() {\n    let x: u32 = 42;\n    let _ = x;\n}\n";
    fs::write(&main_rs, broken).unwrap();

    let root_uri = UrlInfo::parse(&dir.path().to_string_lossy()).url;
    let doc_uri = crate_core::urlinfo::normalize_url(&UrlInfo::parse(&main_rs.to_string_lossy()).url);
    let mut client = LspClient::spawn("rust-analyzer", &[], &root_uri).expect("spawn rust-analyzer");

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut got_init = false;
    while Instant::now() < deadline && !got_init {
        for ev in client.poll_events() {
            if matches!(ev, LspEvent::Initialized) {
                got_init = true;
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(got_init, "rust-analyzer failed to initialize");
    client.send_initialized().unwrap();
    client.did_open(&doc_uri, "rust", broken).unwrap();

    let mut saw_error = false;
    let mut last_msg = String::new();
    let mut last_src = String::new();
    let diag_deadline = Instant::now() + Duration::from_secs(45);
    while Instant::now() < diag_deadline && !saw_error {
        for ev in client.poll_events() {
            if let LspEvent::Diagnostics { items, .. } = ev {
                if let Some(err) = items.iter().find(|d| d.severity == DiagnosticSeverity::Error) {
                    saw_error = true;
                    last_msg = err.message.clone();
                    last_src = err.source.clone();
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("rust-analyzer diagnostic received: {saw_error} | src={last_src} | {last_msg}");
    assert!(saw_error, "expected at least one Error diagnostic from rust-analyzer for type mismatch");

    // Fix the type error via didChange + save + didSave so both native and cargo-check diagnostics clear
    fs::write(&main_rs, fixed).unwrap();
    client.did_change_full(&doc_uri, 2, fixed).unwrap();
    client.did_save(&doc_uri, fixed).unwrap();
    let mut cleared = false;
    let clear_deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < clear_deadline && !cleared {
        for ev in client.poll_events() {
            if let LspEvent::Diagnostics { uri, items } = ev {
                println!("  post-fix publishDiagnostics uri={uri} count={}", items.len());
                if uri == doc_uri && !items.iter().any(|d| d.severity == DiagnosticSeverity::Error) {
                    cleared = true;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("rust-analyzer diagnostics cleared after didChange+didSave: {cleared}");
    assert!(cleared, "expected rust-analyzer errors to clear after fixing code via didChange+didSave");

    client.shutdown();
}

// --- 7. Pathological inputs, Vi counts, LocationHistory pruning, Split collapse ---
#[test]
fn pathological_buffers_vi_counts_and_workspace_edge_cases() {
    // 10 MB single unwrapped line
    let long = "a".repeat(10 * 1024 * 1024);
    let t = Instant::now();
    let mut buf = TextBuffer::from_str(&long);
    assert!(t.elapsed() < Duration::from_secs(2));
    assert_eq!(buf.len_lines(), 1);
    buf.insert_at(5_000_000, "Z", Cursor::new(0, 0));
    assert_eq!(buf.len_bytes(), 10 * 1024 * 1024 + 1);
    buf.undo(Cursor::new(0, 0)).unwrap();
    assert_eq!(buf.len_bytes(), 10 * 1024 * 1024);

    // Invalid UTF-8 + BOM + mixed EOL handled safely without panic
    let dir = TempDir::new().unwrap();
    let bad = dir.path().join("bad.bin");
    fs::write(&bad, b"\xef\xbb\xbfone\r\ntwo\rthree\n\xff\xfe\x80").unwrap();
    let loaded = TextBuffer::load_file(&bad).unwrap();
    assert_eq!(loaded.encoding, EncodingInfo::LossyNonUtf8);
    assert_eq!(loaded.eol, LineEnding::CrLf);
    assert_eq!(loaded.len_lines(), 4);

    // Invalid regex returns clean Err
    assert!(find_in_buffer(&loaded, "[unclosed", false, true).is_err());

    // Vi counts: 2j, 2dd, yy, p, gg, G
    let mut vbuf = TextBuffer::from_str("L0\nL1\nL2\nL3\nL4\n");
    let mut vi = ViState::new(true);
    let mut cur = Cursor::new(0, 0);
    vi.handle_char('2', false, &mut vbuf, cur);
    if let ViAction::CursorMoved(c) = vi.handle_char('j', false, &mut vbuf, cur) {
        cur = c;
    }
    assert_eq!(cur.line, 2);
    vi.handle_char('2', false, &mut vbuf, cur);
    vi.handle_char('d', false, &mut vbuf, cur);
    if let ViAction::BufferEdited(c) = vi.handle_char('d', false, &mut vbuf, cur) {
        cur = c;
    }
    assert!(vbuf.line_text(2).starts_with("L4"));
    vi.handle_char('g', false, &mut vbuf, cur);
    if let ViAction::CursorMoved(c) = vi.handle_char('g', false, &mut vbuf, cur) {
        cur = c;
    }
    assert_eq!(cur, Cursor::new(0, 0));

    // LocationHistory prune on doc close
    let mut hist = LocationHistory::default();
    hist.record(1, Cursor::new(10, 0), true, 10, false);
    hist.record(2, Cursor::new(50, 0), true, 10, false);
    hist.record(1, Cursor::new(100, 0), true, 10, false);
    hist.prune_doc(1);
    assert_eq!(hist.len(), 1);
    assert_eq!(hist.back(), None);

    // SplitNode removing last leaf returns None
    let root = SplitNode::Leaf(1);
    assert!(root.remove_leaf(1).is_none());
    let mut two = SplitNode::Leaf(1);
    two.split_leaf(1, 2, SplitOrientation::Vertical);
    assert!(matches!(two.remove_leaf(1), Some(SplitNode::Leaf(2))));
}
