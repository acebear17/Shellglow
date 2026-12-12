// SPDX-License-Identifier: GPL-3.0-only
//! Compiles the demo's window, which takes the editor's parts from the crate that has them. An application that
//! embeds the editor does the same: two library paths.
use std::collections::HashMap;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let libraries = HashMap::from([
        ("shellglow".to_string(), here.join("../shellglow-ui/ui")),
        ("shellglow-editor".to_string(), here.join("../shellglow-editor-ui/ui")),
    ]);
    // Reading a window nests deeply: more than Windows gives a program's first thread.
    let work = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        let config = slint_build::CompilerConfiguration::new()
            .with_style("fluent".into())
            .with_library_paths(libraries);
        slint_build::compile_with_config("ui/demo.slint", config).map_err(|e| e.to_string())
    })?;
    match work.join() {
        Ok(r) => Ok(r?),
        Err(_) => Err("the window could not be compiled".into()),
    }
}
