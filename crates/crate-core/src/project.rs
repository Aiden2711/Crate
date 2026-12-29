use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Kate `.kateproject` schema (merged with optional sibling `.kateproject.local`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct KateProject {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub files: Vec<ProjectFileSource>,
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    #[serde(default)]
    pub build: Option<Value>,
    #[serde(default)]
    pub ctags: Option<Value>,
    /// Preserves all unknown addon keys (formatting, dap, deployment, git, ...) for round-trip.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ProjectFileSource {
    /// Kate `.kateproject` accepts both `true`/`false` and `1`/`0` (see upstream `kate-master/.kateproject`).
    #[serde(default, deserialize_with = "deserialize_opt_bool_or_int")]
    pub git: Option<bool>,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub filters: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_opt_bool_or_int")]
    pub recursive: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_opt_bool_or_int")]
    pub hidden: Option<bool>,
    #[serde(default)]
    pub list: Vec<String>,
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

fn deserialize_opt_bool_or_int<'de, D>(deserializer: D) -> Result<Option<bool>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val: Option<Value> = Option::deserialize(deserializer)?;
    match val {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(b)),
        Some(Value::Number(n)) => Ok(n.as_i64().map(|i| i != 0)),
        Some(other) => Err(serde::de::Error::custom(format!("expected bool or int, got {other}"))),
    }
}

impl KateProject {
    /// Load `.kateproject` from `project_file`, merging `.kateproject.local` if present.
    pub fn load_with_local(project_file: &Path) -> std::io::Result<Self> {
        let base_str = fs::read_to_string(project_file)?;
        let mut base: Value = serde_json::from_str(&base_str)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        let fname = project_file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(".kateproject");
        let local_path = project_file.with_file_name(format!("{fname}.local"));
        if local_path.exists() {
            if let Ok(local_str) = fs::read_to_string(&local_path) {
                if let Ok(local_val) = serde_json::from_str::<Value>(&local_str) {
                    json_merge(&mut base, local_val);
                }
            }
        }
        serde_json::from_value(base)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }

    /// Walk up parent directories looking for `.kateproject`.
    pub fn find_upward(start: &Path) -> Option<PathBuf> {
        let mut cur = if start.is_file() {
            start.parent()?
        } else {
            start
        };
        loop {
            let candidate = cur.join(".kateproject");
            if candidate.is_file() {
                return Some(candidate);
            }
            cur = cur.parent()?;
        }
    }

    pub fn display_name(&self, project_file: &Path) -> String {
        self.name.clone().unwrap_or_else(|| {
            project_file
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .unwrap_or("Project")
                .to_owned()
        })
    }
}

/// Deep JSON object merge matching Kate's `apps/lib/json_utils.h` (`json::merge`):
/// objects merge recursively; arrays and scalars in `overlay` override `base`.
pub fn json_merge(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                match b.get_mut(&k) {
                    Some(existing) => json_merge(existing, v),
                    None => {
                        b.insert(k, v);
                    }
                }
            }
        }
        (b, o) => *b = o,
    }
}
