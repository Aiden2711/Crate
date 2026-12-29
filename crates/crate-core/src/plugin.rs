use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Serializable plugin manifest — designed so both compiled-in Rust plugins
/// and future out-of-process JSON-RPC / WASM plugins share one contract.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled_by_default: bool,
    pub commands: Vec<PluginCommandDef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginCommandDef {
    pub id: String,
    pub title: String,
    pub shortcut: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticSeverity {
    Hint,
    Information,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub source: String,
    pub line: usize,
    pub col: usize,
    pub end_col: usize,
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub code: Option<String>,
}

/// Lifecycle & command interface implemented by built-in and external plugin adapters.
pub trait KatePlugin: Send {
    fn manifest(&self) -> &PluginManifest;
    fn on_enable(&mut self) {}
    fn on_disable(&mut self) {}
    fn on_command(&mut self, _command_id: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn diagnostics(&self, _doc_url: &str) -> &[Diagnostic] {
        &[]
    }
}

/// Central plugin manager controlling enable/disable state and command dispatch.
#[derive(Default)]
pub struct PluginRegistry {
    plugins: BTreeMap<String, (bool, Box<dyn KatePlugin>)>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, mut plugin: Box<dyn KatePlugin>) {
        let m = plugin.manifest().clone();
        if m.enabled_by_default {
            plugin.on_enable();
        }
        self.plugins.insert(m.id, (m.enabled_by_default, plugin));
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        let Some((state, plugin)) = self.plugins.get_mut(id) else {
            return false;
        };
        if *state != enabled {
            *state = enabled;
            if enabled {
                plugin.on_enable();
            } else {
                plugin.on_disable();
            }
        }
        true
    }

    pub fn is_enabled(&self, id: &str) -> bool {
        self.plugins.get(id).is_some_and(|(e, _)| *e)
    }

    pub fn manifests(&self) -> Vec<(bool, PluginManifest)> {
        self.plugins
            .values()
            .map(|(enabled, p)| (*enabled, p.manifest().clone()))
            .collect()
    }

    pub fn run_command(&mut self, plugin_id: &str, command_id: &str) -> Result<Option<String>, String> {
        let (enabled, plugin) = self
            .plugins
            .get_mut(plugin_id)
            .ok_or_else(|| format!("Unknown plugin: {plugin_id}"))?;
        if !*enabled {
            return Err(format!("Plugin disabled: {plugin_id}"));
        }
        plugin.on_command(command_id)
    }

    pub fn all_diagnostics(&self, doc_url: &str) -> Vec<Diagnostic> {
        let mut out = Vec::new();
        for (enabled, plugin) in self.plugins.values() {
            if *enabled {
                out.extend_from_slice(plugin.diagnostics(doc_url));
            }
        }
        out.sort_by_key(|d| (d.line, std::cmp::Reverse(d.severity)));
        out
    }
}
