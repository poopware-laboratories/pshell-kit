// SPDX-License-Identifier: AGPL-3.0-or-later
//! An app's settings: one JSON file. Keys it doesn't know stay as they are.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

pub struct Settings {
    pub file: PathBuf,
    pub all: Map<String, Value>,
}

impl Settings {
    /// What is saved in `file`, over `defaults`.
    pub fn load(file: &Path, defaults: Map<String, Value>) -> Settings {
        let mut all = defaults;
        if let Some(Value::Object(saved)) = std::fs::read(file)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
        {
            all.extend(saved);
        }
        Settings {
            file: file.into(),
            all,
        }
    }
    fn get(&self, k: &str) -> &Value {
        self.all.get(k).unwrap_or(&Value::Null)
    }
    pub fn save(&self, keys: &[&str]) -> std::io::Result<()> {
        let mut now: Map<String, Value> = match std::fs::read(&self.file) {
            // Never replace a file we can't read with a nearly empty one.
            Ok(d) => serde_json::from_slice(&d)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(e) => return Err(e),
        };
        for k in keys {
            now.insert((*k).into(), self.all[*k].clone());
        }
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.file.with_extension("json.new");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&now)?)?;
        std::fs::rename(tmp, &self.file)
    }

    /// The folder everything is kept in.
    pub fn dir(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new("."))
    }

    pub fn on(&self, k: &str) -> bool {
        self.get(k).as_bool().unwrap_or(false)
    }
    pub fn int(&self, k: &str, lo: i64, hi: i64) -> i32 {
        self.get(k)
            .as_f64()
            .unwrap_or(lo as f64)
            .clamp(lo as f64, hi as f64) as i32
    }
    pub fn num(&self, k: &str) -> f32 {
        self.get(k).as_f64().unwrap_or(0.0) as f32
    }
    pub fn str(&self, k: &str) -> &str {
        self.get(k).as_str().unwrap_or("")
    }
    pub fn list(&self, k: &str) -> Vec<String> {
        strings(self.get(k))
    }
    pub fn seed(&self) -> u32 {
        u32::from_str_radix(self.str("seed").trim_start_matches('#'), 16).unwrap_or(0x4285f4)
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(String::from))
        .collect()
}
