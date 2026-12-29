use crate::plugin::{Diagnostic, DiagnosticSeverity};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

const MAX_LSP_BODY_BYTES: usize = 32 * 1024 * 1024;

/// Encode a JSON value using LSP `Content-Length` stdio framing.
pub fn write_lsp_message(writer: &mut impl Write, msg: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

/// Decode one LSP `Content-Length`-framed JSON message. Returns `Ok(None)` on clean EOF.
pub fn read_lsp_message(reader: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut content_len: Option<usize> = None;
    let mut header = String::new();
    loop {
        header.clear();
        let n = reader.read_line(&mut header)?;
        if n == 0 {
            return Ok(None);
        }
        let line = header.trim_end_matches(['\r', '\n']);
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<usize>().ok();
            }
        }
    }
    let len = content_len.ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "missing Content-Length header")
    })?;
    if len > MAX_LSP_BODY_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "LSP message exceeds size cap",
        ));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let val = serde_json::from_slice(&body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

/// Extract `(uri, Vec<Diagnostic>)` from a `textDocument/publishDiagnostics` notification.
pub fn parse_publish_diagnostics(msg: &Value, source: &str) -> Option<(String, Vec<Diagnostic>)> {
    if msg.get("method")?.as_str()? != "textDocument/publishDiagnostics" {
        return None;
    }
    let params = msg.get("params")?;
    let uri = crate::urlinfo::normalize_url(params.get("uri")?.as_str()?);
    let arr = params.get("diagnostics")?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for d in arr {
        let start = d.pointer("/range/start");
        let end = d.pointer("/range/end");
        let line = start.and_then(|s| s.get("line")).and_then(Value::as_u64).unwrap_or(0) as usize;
        let col = start.and_then(|s| s.get("character")).and_then(Value::as_u64).unwrap_or(0) as usize;
        let end_col = end.and_then(|e| e.get("character")).and_then(Value::as_u64).unwrap_or(col as u64) as usize;
        let severity = match d.get("severity").and_then(Value::as_u64) {
            Some(1) => DiagnosticSeverity::Error,
            Some(2) => DiagnosticSeverity::Warning,
            Some(3) => DiagnosticSeverity::Information,
            _ => DiagnosticSeverity::Hint,
        };
        let message = d.get("message").and_then(Value::as_str).unwrap_or("").to_owned();
        let source_field = d
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or(source)
            .to_owned();
        let code = d.get("code").map(|c| match c {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
        out.push(Diagnostic {
            source: source_field,
            line,
            col,
            end_col,
            severity,
            message,
            code,
        });
    }
    Some((uri, out))
}

/// Events surfaced from the LSP reader thread to the UI.
#[derive(Debug, Clone)]
pub enum LspEvent {
    Initialized,
    Diagnostics { uri: String, items: Vec<Diagnostic> },
    Exited(String),
}

/// Minimal stdio JSON-RPC LSP client (supports `initialize`, `didOpen`, `didChange`,
/// `didSave`, and `publishDiagnostics`).
pub struct LspClient {
    server_name: String,
    stdin: ChildStdin,
    rx: Receiver<LspEvent>,
    child: Child,
    next_id: u64,
}

impl LspClient {
    pub fn spawn(program: &str, args: &[&str], root_uri: &str) -> Result<Self, String> {
        let mut child = crate::command(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to start {program}: {e}"))?;
        let stdin = child.stdin.take().ok_or("LSP stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("LSP stdout unavailable")?;
        let (tx, rx): (Sender<LspEvent>, Receiver<LspEvent>) = mpsc::channel();
        let name = program.to_owned();
        let reader_name = name.clone();

        thread::Builder::new()
            .name("crate-lsp-reader".into())
            .spawn(move || {
                let mut br = BufReader::new(stdout);
                loop {
                    match read_lsp_message(&mut br) {
                        Ok(Some(msg)) => {
                            if msg.get("id").and_then(Value::as_u64) == Some(1) && msg.get("result").is_some() {
                                let _ = tx.send(LspEvent::Initialized);
                            } else if let Some((uri, items)) = parse_publish_diagnostics(&msg, &reader_name) {
                                let _ = tx.send(LspEvent::Diagnostics { uri, items });
                            }
                        }
                        Ok(None) => {
                            let _ = tx.send(LspEvent::Exited("EOF".into()));
                            return;
                        }
                        Err(e) => {
                            let _ = tx.send(LspEvent::Exited(e.to_string()));
                            return;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        let mut client = Self {
            server_name: name,
            stdin,
            rx,
            child,
            next_id: 2,
        };
        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "processId": std::process::id(),
                "rootUri": root_uri,
                "capabilities": {
                    "textDocument": {
                        "publishDiagnostics": {}
                    }
                }
            }
        });
        write_lsp_message(&mut client.stdin, &init).map_err(|e| e.to_string())?;
        Ok(client)
    }

    pub fn server_name(&self) -> &str {
        &self.server_name
    }

    pub fn send_initialized(&mut self) -> Result<(), String> {
        let msg = json!({"jsonrpc": "2.0", "method": "initialized", "params": {}});
        write_lsp_message(&mut self.stdin, &msg).map_err(|e| e.to_string())
    }

    pub fn did_open(&mut self, uri: &str, language_id: &str, text: &str) -> Result<(), String> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": {
                    "uri": uri,
                    "languageId": language_id,
                    "version": 1,
                    "text": text
                }
            }
        });
        write_lsp_message(&mut self.stdin, &msg).map_err(|e| e.to_string())
    }

    pub fn did_change_full(&mut self, uri: &str, version: i64, text: &str) -> Result<(), String> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didChange",
            "params": {
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }]
            }
        });
        write_lsp_message(&mut self.stdin, &msg).map_err(|e| e.to_string())
    }

    pub fn did_save(&mut self, uri: &str, text: &str) -> Result<(), String> {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didSave",
            "params": {
                "textDocument": { "uri": uri },
                "text": text
            }
        });
        write_lsp_message(&mut self.stdin, &msg).map_err(|e| e.to_string())
    }

    pub fn shutdown(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        let _ = write_lsp_message(&mut self.stdin, &json!({"jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null}));
        let _ = write_lsp_message(&mut self.stdin, &json!({"jsonrpc": "2.0", "method": "exit", "params": null}));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn poll_events(&self) -> Vec<LspEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Suggest default LSP server binary for a file language name.
pub fn default_lsp_for_language(lang_name: &str) -> Option<(&'static str, &'static [&'static str])> {
    match lang_name {
        "Rust" => Some(("rust-analyzer", &[])),
        "Python" => Some(("pyright-langserver", &["--stdio"])),
        "TypeScript" | "JavaScript" => Some(("typescript-language-server", &["--stdio"])),
        "C" | "C++" => Some(("clangd", &[])),
        _ => None,
    }
}
