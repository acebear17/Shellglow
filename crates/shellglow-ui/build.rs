// SPDX-License-Identifier: GPL-3.0-only
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../i18n");
    // The window is big, and reading it nests deeply: more than Windows gives a program's first thread.
    let work = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(|| {
        // The window's tests look controls up by name, which needs this in test builds.
        let debug = std::env::var("PROFILE").is_ok_and(|p| p == "debug");
        let config = slint_build::CompilerConfiguration::new()
            .with_style("fluent".into())
            .with_debug_info(debug)
            .with_bundled_translations("../../i18n");
        slint_build::compile_with_config("ui/app.slint", config).map_err(|e| e.to_string())
    })?;
    match work.join() {
        Ok(r) => Ok(r?),
        Err(_) => Err("the window could not be compiled".into()),
    }
}
