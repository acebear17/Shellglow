// SPDX-License-Identifier: GPL-3.0-only
//! The fonts a terminal can use: the bundled one, and the fixed-width ones this computer has.

use std::path::PathBuf;

/// The font that comes with Shellglow.
pub const BUNDLED: &str = "JetBrains Mono";

/// Name, then where its file may be.
const KNOWN: &[(&str, &[&str])] = &[
    (
        "Cascadia Mono",
        &["CascadiaMono.ttf", "cascadia-code/CascadiaMono.ttf", "truetype/cascadia-code/CascadiaMono.ttf"],
    ),
    (
        "Cascadia Code",
        &["CascadiaCode.ttf", "cascadia-code/CascadiaCode.ttf", "truetype/cascadia-code/CascadiaCode.ttf"],
    ),
    ("Consolas", &["consola.ttf"]),
    ("Courier New", &["cour.ttf", "truetype/msttcorefonts/cour.ttf", "Supplemental/Courier New.ttf"]),
    ("Lucida Console", &["lucon.ttf"]),
    (
        "DejaVu Sans Mono",
        &[
            "DejaVuSansMono.ttf",
            "truetype/dejavu/DejaVuSansMono.ttf",
            "TTF/DejaVuSansMono.ttf",
            "dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
        ],
    ),
    (
        "Liberation Mono",
        &[
            "truetype/liberation/LiberationMono-Regular.ttf",
            "liberation/LiberationMono-Regular.ttf",
            "liberation-mono-fonts/LiberationMono-Regular.ttf",
        ],
    ),
    (
        "Fira Code",
        &["FiraCode-Regular.ttf", "truetype/firacode/FiraCode-Regular.ttf", "TTF/FiraCode-Regular.ttf"],
    ),
    ("Ubuntu Mono", &["UbuntuMono-R.ttf", "truetype/ubuntu/UbuntuMono-R.ttf"]),
    ("Hack", &["Hack-Regular.ttf", "truetype/hack/Hack-Regular.ttf", "TTF/Hack-Regular.ttf"]),
    ("Source Code Pro", &["SourceCodePro-Regular.ttf", "TTF/SourceCodePro-Regular.ttf"]),
    ("MesloLGS NF", &["MesloLGS NF Regular.ttf", "MesloLGSNerdFont-Regular.ttf"]),
];

fn folders() -> Vec<PathBuf> {
    if cfg!(windows) {
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:/Windows".into());
        let mut v = vec![PathBuf::from(root).join("Fonts")];
        // Fonts a person installed for themselves.
        if let Some(d) = dirs::data_local_dir() {
            v.push(d.join("Microsoft/Windows/Fonts"));
        }
        v
    } else if cfg!(target_os = "macos") {
        let mut v = vec![PathBuf::from("/System/Library/Fonts"), PathBuf::from("/Library/Fonts")];
        // Fonts a person installed for themselves.
        if let Some(d) = dirs::home_dir() {
            v.push(d.join("Library/Fonts"));
        }
        v
    } else {
        let mut v = vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")];
        if shellglow_osbind::host::sandboxed() {
            // In a Flatpak: where it shows the computer's fonts, and the person's own under their real name, not
            // the app's data folder.
            v.extend(["/run/host/fonts", "/run/host/local-fonts", "/run/host/user-fonts"].map(PathBuf::from));
            let data = shellglow_osbind::host::host_var("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute());
            if let Some(d) = data.or_else(|| dirs::home_dir().map(|h| h.join(".local/share"))) {
                v.push(d.join("fonts"));
            }
        } else if let Some(d) = dirs::data_dir() {
            v.push(d.join("fonts"));
        }
        v
    }
}

fn locate(name: &str, exists: &dyn Fn(&std::path::Path) -> bool) -> Option<PathBuf> {
    let (_, files) = KNOWN.iter().find(|(n, _)| n.eq_ignore_ascii_case(name))?;
    let dirs = folders();
    files.iter().flat_map(|f| dirs.iter().map(move |d| d.join(f))).find(|p| exists(p))
}

/// The font's file. `None` means the bundled font: for its own name, and for any font that isn't here.
pub fn file(name: &str) -> Option<PathBuf> {
    locate(name, &|p| p.is_file())
}

/// Every font that can be picked; the bundled one comes first.
pub fn names() -> Vec<String> {
    let mut v = vec![BUNDLED.to_string()];
    v.extend(KNOWN.iter().filter(|(n, _)| file(n).is_some()).map(|(n, _)| (*n).to_string()));
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_bundled_font_is_always_there() {
        assert_eq!(names().first().unwrap(), BUNDLED);
        assert_eq!(file(BUNDLED), None);
        assert_eq!(file("No Such Font"), None);
    }
    #[test]
    fn a_font_is_found_by_name_whatever_its_case() {
        assert!(locate("consolas", &|_| true).unwrap().ends_with("consola.ttf"));
        assert_eq!(locate("consolas", &|_| false), None);
    }
    #[test]
    fn every_listed_font_can_draw() {
        for n in names() {
            let f = file(&n);
            let r = super::super::render::Renderer::new(
                15.0,
                1.0,
                super::super::theme::default_theme(),
                f.as_deref(),
            );
            assert!(r.is_some(), "{n}");
        }
    }
}
