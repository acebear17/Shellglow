// SPDX-License-Identifier: GPL-3.0-only
//! Budget results for the regression gate (ADR 0004 #1): `{metric: value}` in
//! `target/budgets/<name>.json`, every metric lower-is-better. `SHELLGLOW_BUDGET_DIR` and
//! `SHELLGLOW_BUDGET_NAME` (the CI target) choose the file. Only release builds write: the gate is for them.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Notes one result. Test binaries run one after another, and the budgets inside one take turns.
pub fn record(metric: &str, value: f64) {
    if cfg!(debug_assertions) || !value.is_finite() {
        return;
    }
    let dir = std::env::var_os("SHELLGLOW_BUDGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/budgets"));
    let name = std::env::var("SHELLGLOW_BUDGET_NAME").unwrap_or_else(|_| std::env::consts::OS.to_string());
    let file = dir.join(format!("{name}.json"));
    let mut all: BTreeMap<String, f64> =
        std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    all.insert(metric.to_string(), value);
    let written = std::fs::create_dir_all(&dir)
        .map_err(|e| e.to_string())
        .and_then(|()| serde_json::to_vec_pretty(&all).map_err(|e| e.to_string()))
        .and_then(|bytes| std::fs::write(&file, bytes).map_err(|e| e.to_string()));
    if let Err(e) = written {
        println!("BUDGET {metric}: not written to {}: {e}", file.display());
    }
}
