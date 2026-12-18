// SPDX-License-Identifier: GPL-3.0-only
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let translations = translations()?;
    windows_icon()?;
    // The editor's parts come from the crate that has them, and take the theme and the controls from here
    // (docs/editor/embedding.md): two library paths.
    let here = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let libraries = std::collections::HashMap::from([
        ("shellglow".to_string(), here.join("ui")),
        ("shellglow-editor".to_string(), here.join("../shellglow-editor-ui/ui")),
    ]);
    // The window is big, and reading it nests deeply: more than Windows gives a program's first thread.
    let work = std::thread::Builder::new().stack_size(64 * 1024 * 1024).spawn(move || {
        // The window's tests look controls up by name, which needs this in test builds.
        let debug = std::env::var("PROFILE").is_ok_and(|p| p == "debug");
        let config = slint_build::CompilerConfiguration::new()
            .with_style("fluent".into())
            .with_debug_info(debug)
            .with_library_paths(libraries)
            .with_bundled_translations(translations);
        slint_build::compile_with_config("ui/app.slint", config).map_err(|e| e.to_string())
    })?;
    match work.join() {
        Ok(r) => Ok(r?),
        Err(_) => Err("the window could not be compiled".into()),
    }
}

/// The translations the window is built with. The app's own are in `i18n/`; the editor's parts keep theirs
/// beside their own code (docs/editor/embedding.md). Slint takes one file for each language, so the two are put
/// together in the build's own folder, one language at a time. A language the editor's parts don't have yet
/// shows them in English.
///
/// Slint has Cargo watch the folder it is given, and Cargo takes whatever is newer than this script's start
/// for a change: files written here would have the whole window compiled again by every later command, though
/// nothing changed. So what is written gets the time of the newest file it was made from.
fn translations() -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    const OWN: &str = "../../i18n";
    const EDITOR: &str = "../shellglow-editor-ui/i18n";
    println!("cargo:rerun-if-changed={OWN}");
    println!("cargo:rerun-if-changed={EDITOR}");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?).join("i18n");
    // From nothing each time: a language that is no longer in `i18n/` is in no build made after it went.
    match std::fs::remove_dir_all(&out) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    let mut newest = std::time::SystemTime::UNIX_EPOCH;
    let mut read = |path: &std::path::Path| -> std::io::Result<String> {
        newest = newest.max(std::fs::metadata(path)?.modified()?);
        std::fs::read_to_string(path)
    };
    for entry in std::fs::read_dir(OWN)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let language = entry.file_name();
        let own = read(&entry.path().join("LC_MESSAGES/shellglow-ui.po"))?;
        let editor = std::path::Path::new(EDITOR).join(&language).join("LC_MESSAGES/shellglow-editor-ui.po");
        // Only a language the editor's parts don't have is done without: a file that is there and can't be
        // read (it isn't valid text any more) stops the build, with its name.
        let editor = match read(&editor) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("{}: {e}", editor.display()).into()),
        };
        let to = out.join(&language).join("LC_MESSAGES");
        std::fs::create_dir_all(&to)?;
        std::fs::write(to.join("shellglow-ui.po"), joined(&own, &editor))?;
    }
    if let Err(e) = dated(&out, newest) {
        // Not an error: the build is right, only the next one does more than it needs to.
        println!(
            "cargo:warning=translations keep the time they were written ({e}): the next build compiles the window again"
        );
    }
    Ok(out)
}

/// Gives a folder, and all that is in it, one time of last change.
fn dated(path: &std::path::Path, time: std::time::SystemTime) -> std::io::Result<()> {
    if path.is_dir() {
        for entry in std::fs::read_dir(path)? {
            dated(&entry?.path(), time)?;
        }
    }
    let mut how = std::fs::OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // The right to change a file's times (FILE_WRITE_ATTRIBUTES), and the flag without which Windows
        // opens no folder (FILE_FLAG_BACKUP_SEMANTICS).
        how.access_mode(0x0100).custom_flags(0x0200_0000);
    }
    #[cfg(not(windows))]
    how.read(true);
    how.open(path)?.set_modified(time)
}

/// The entries of one translation file, followed by those of another that the first doesn't have: where
/// both have the same words in the same context, the first file's translation is the one kept.
fn joined(own: &str, more: &str) -> String {
    let own = own.replace("\r\n", "\n");
    let had: std::collections::HashSet<String> = own.split("\n\n").filter_map(entry_key).collect();
    let mut all = own.trim_end().to_string();
    for entry in more.replace("\r\n", "\n").split("\n\n") {
        if entry_key(entry).is_some_and(|key| !had.contains(&key)) {
            all.push_str("\n\n");
            all.push_str(entry.trim_end());
        }
    }
    all.push('\n');
    all
}

/// What tells an entry from every other: its context and its words, however they are wrapped. The header,
/// which has no words, has none.
fn entry_key(entry: &str) -> Option<String> {
    let quoted = |text: &str| {
        text.trim().strip_prefix('"').and_then(|t| t.strip_suffix('"')).unwrap_or("").to_string()
    };
    let (mut context, mut words) = (String::new(), String::new());
    // 1 while the context is being read, 2 while the words are.
    let mut at = 0;
    for line in entry.lines() {
        if let Some(rest) = line.strip_prefix("msgctxt ") {
            context = quoted(rest);
            at = 1;
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            words = quoted(rest);
            at = 2;
        } else if line.starts_with('"') {
            match at {
                1 => context.push_str(&quoted(line)),
                2 => words.push_str(&quoted(line)),
                _ => {}
            }
        } else {
            at = 0;
        }
    }
    (!words.is_empty()).then(|| format!("{context}\u{4}{words}"))
}

/// Puts the logo inside shellglow.exe, where Explorer, shortcuts, the taskbar and Add or Remove Programs
/// look for it. `ui/icons/logo.ico` is `logo.svg` drawn at each size Windows asks for (16 to 256 pixels).
/// It goes in as a compiled resource file (.res), which the MSVC linker takes as it is, so no resource
/// compiler is needed.
fn windows_icon() -> Result<(), Box<dyn std::error::Error>> {
    const ICO: &str = "ui/icons/logo.ico";
    println!("cargo:rerun-if-changed={ICO}");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if os != "windows" || env != "msvc" {
        return Ok(());
    }
    let res = icon_resources(&std::fs::read(ICO)?)?;
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?).join("shellglow-icon.res");
    std::fs::write(&out, res)?;
    println!("cargo:rustc-link-arg-bin=shellglow={}", out.display());
    Ok(())
}

/// Turns an .ico file into a .res file: one RT_ICON per picture, and an RT_GROUP_ICON (id 1) listing them.
/// Windows takes the first group as the program's own icon.
fn icon_resources(ico: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const SHORT: &str = "ui/icons/logo.ico is cut short";
    let bytes = |at: usize, len: usize| ico.get(at..at + len).ok_or(SHORT);
    let u16_at = |at: usize| -> Result<u16, &str> {
        Ok(u16::from_le_bytes(bytes(at, 2)?.try_into().map_err(|_| SHORT)?))
    };
    let u32_at = |at: usize| -> Result<u32, &str> {
        Ok(u32::from_le_bytes(bytes(at, 4)?.try_into().map_err(|_| SHORT)?))
    };
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return Err("ui/icons/logo.ico is not an icon file".into());
    }
    let count = u16_at(4)?;
    let mut res = Vec::new();
    // A .res file starts with an empty entry, which marks it as 32-bit.
    resource(&mut res, 0, 0, 0, &[]);
    let mut group = Vec::new();
    for word in [0, 1, count] {
        group.extend_from_slice(&u16::to_le_bytes(word));
    }
    for n in 0..count {
        let entry = 6 + 16 * usize::from(n);
        let size = usize::try_from(u32_at(entry + 8)?)?;
        let start = usize::try_from(u32_at(entry + 12)?)?;
        let id = n + 1;
        resource(&mut res, RT_ICON, id, 0x1010, bytes(start, size)?);
        // The group's entry is the file's first 12 bytes, then the picture's id in place of its offset.
        group.extend_from_slice(bytes(entry, 12)?);
        group.extend_from_slice(&id.to_le_bytes());
    }
    resource(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    Ok(res)
}

/// Appends one entry, named by numbers, to a .res file.
fn resource(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
    res.extend_from_slice(&size.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes()); // this header's own size
    for word in [0xFFFF, kind, 0xFFFF, name] {
        res.extend_from_slice(&u16::to_le_bytes(word));
    }
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes()); // neutral language
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}
