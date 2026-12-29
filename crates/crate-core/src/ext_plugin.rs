use crate::plugin::{KatePlugin, PluginManifest};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

const MAX_PLUGIN_LINE_BYTES: usize = 1024 * 1024;

/// On-disk plugin descriptor (`<plugins_dir>/<name>.json`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExternalPluginDescriptor {
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// Out-of-process JSON-lines plugin implementing the same `KatePlugin` trait as built-ins.
/// Protocol (one JSON object per line on stdin/stdout):
/// - `{"method":"manifest"}` -> `{"ok":true,"result":{PluginManifest}}`
/// - `{"method":"command","id":"..."}` -> `{"ok":true,"result":"..."|null}` or `{"ok":false,"error":"..."}`
pub struct ExternalPlugin {
    manifest: PluginManifest,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    child: Child,
}

impl ExternalPlugin {
    pub fn spawn(executable: &str, args: &[String]) -> Result<Self, String> {
        let mut child = crate::command(executable)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("spawn plugin {executable}: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("plugin stdin missing")?;
        let mut stdout = BufReader::new(child.stdout.take().ok_or("plugin stdout missing")?);

        let val = rpc_exchange(&mut stdin, &mut stdout, &json!({"method": "manifest"}))
            .inspect_err(|_| {
                let _ = child.kill();
                let _ = child.wait();
            })?;
        let manifest: PluginManifest = serde_json::from_value(val).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            format!("invalid plugin manifest: {e}")
        })?;
        Ok(Self {
            manifest,
            stdin,
            stdout,
            child,
        })
    }
}

impl KatePlugin for ExternalPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    fn on_command(&mut self, command_id: &str) -> Result<Option<String>, String> {
        let res = rpc_exchange(
            &mut self.stdin,
            &mut self.stdout,
            &json!({"method": "command", "id": command_id}),
        )?;
        match res {
            Value::Null => Ok(None),
            Value::String(s) => Ok(Some(s)),
            other => Ok(Some(other.to_string())),
        }
    }
}

impl Drop for ExternalPlugin {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Exchange one JSON-lines RPC request/response with strict size validation.
pub fn rpc_exchange(
    writer: &mut impl Write,
    reader: &mut impl BufRead,
    request: &Value,
) -> Result<Value, String> {
    let encoded = serde_json::to_string(request).map_err(|e| e.to_string())?;
    writeln!(writer, "{encoded}").map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())?;

    let mut line = String::new();
    let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("plugin closed stdout unexpectedly".into());
    }
    if line.len() > MAX_PLUGIN_LINE_BYTES {
        return Err("plugin response exceeded 1 MB cap".into());
    }
    let resp: Value = serde_json::from_str(line.trim()).map_err(|e| format!("bad plugin JSON: {e}"))?;
    if resp.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(resp
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("plugin returned error")
            .to_owned())
    }
}

/// Load `*.json` plugin descriptors from `dir` (returns loaded plugins + per-file errors).
pub fn load_plugins_from_dir(dir: &Path) -> (Vec<ExternalPlugin>, Vec<String>) {
    let mut loaded = Vec::new();
    let mut errors = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (loaded, errors);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let desc: ExternalPluginDescriptor = match serde_json::from_str(&raw) {
            Ok(d) => d,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        match ExternalPlugin::spawn(&desc.executable, &desc.args) {
            Ok(p) => loaded.push(p),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    (loaded, errors)
}
