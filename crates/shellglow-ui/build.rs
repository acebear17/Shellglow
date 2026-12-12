// SPDX-License-Identifier: GPL-3.0-only
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=../../i18n");
    windows_icon()?;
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
