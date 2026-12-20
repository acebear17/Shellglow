// SPDX-License-Identifier: GPL-3.0-only
//! The fonts a terminal can use: the ones that come with Shellglow, and the fixed-width ones this computer has.

use std::path::PathBuf;

/// A font that comes with Shellglow, built into the program.
#[derive(Debug, PartialEq, Eq)]
pub struct Bundled {
    pub name: &'static str,
    pub regular: &'static [u8],
    pub bold: &'static [u8],
}

/// The fonts that come with Shellglow; the first is the default. Each one's licence is beside it in
/// `assets/fonts/`.
pub static BUNDLED: &[Bundled] = &[
    Bundled {
        name: "JetBrains Mono",
        regular: include_bytes!("../../../../assets/fonts/JetBrainsMono-Regular.ttf"),
        bold: include_bytes!("../../../../assets/fonts/JetBrainsMono-Bold.ttf"),
    },
    Bundled {
        name: "Cascadia Mono",
        regular: include_bytes!("../../../../assets/fonts/CascadiaMono-Regular.ttf"),
        bold: include_bytes!("../../../../assets/fonts/CascadiaMono-Bold.ttf"),
    },
    Bundled {
        name: "Fira Code",
        regular: include_bytes!("../../../../assets/fonts/FiraCode-Regular.ttf"),
        bold: include_bytes!("../../../../assets/fonts/FiraCode-Bold.ttf"),
    },
    Bundled {
        name: "Hack",
        regular: include_bytes!("../../../../assets/fonts/Hack-Regular.ttf"),
        bold: include_bytes!("../../../../assets/fonts/Hack-Bold.ttf"),
    },
    Bundled {
        name: "Source Code Pro",
        regular: include_bytes!("../../../../assets/fonts/SourceCodePro-Regular.ttf"),
        bold: include_bytes!("../../../../assets/fonts/SourceCodePro-Bold.ttf"),
    },
];

/// The font terminals use unless another is picked.
pub fn default() -> &'static Bundled {
    #[allow(clippy::indexing_slicing)] // BUNDLED is a fixed list that is never empty.
    &BUNDLED[0]
}

/// Where a font comes from.
#[derive(Debug, PartialEq, Eq)]
pub enum Font {
    Bundled(&'static Bundled),
    /// A font file on this computer.
    File(PathBuf),
}

/// Fonts that may be on this computer: name, then where its file may be.
const KNOWN: &[(&str, &[&str])] = &[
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
    ("Ubuntu Mono", &["UbuntuMono-R.ttf", "truetype/ubuntu/UbuntuMono-R.ttf"]),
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

/// The font with this name, whatever its case: a bundled one, else one on this computer. A font that isn't here
/// gives the default.
pub fn find(name: &str) -> Font {
    match BUNDLED.iter().find(|b| b.name.eq_ignore_ascii_case(name)) {
        Some(b) => Font::Bundled(b),
        None => locate(name, &|p| p.is_file()).map_or(Font::Bundled(default()), Font::File),
    }
}

/// Every font that can be picked: the bundled ones first, the default leading.
pub fn names() -> Vec<String> {
    let mut v: Vec<String> = BUNDLED.iter().map(|b| b.name.to_string()).collect();
    v.extend(
        KNOWN.iter().filter(|(n, _)| locate(n, &|p| p.is_file()).is_some()).map(|(n, _)| (*n).to_string()),
    );
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::render::Renderer;
    use crate::terminal::theme::default_theme;

    #[test]
    fn the_bundled_fonts_are_always_there_with_the_default_first() {
        let n = names();
        assert_eq!(
            n.get(..5).unwrap(),
            ["JetBrains Mono", "Cascadia Mono", "Fira Code", "Hack", "Source Code Pro"]
        );
        assert_eq!(default().name, "JetBrains Mono");
        assert_eq!(find("No Such Font"), Font::Bundled(default()));
    }
    #[test]
    fn a_bundled_font_is_used_even_when_the_same_font_is_installed() {
        assert_eq!(find("fira code"), Font::Bundled(BUNDLED.get(2).unwrap()));
        assert_eq!(find("HACK"), Font::Bundled(BUNDLED.get(3).unwrap()));
        assert!(KNOWN.iter().all(|(n, _)| BUNDLED.iter().all(|b| !b.name.eq_ignore_ascii_case(n))));
    }
    #[test]
    fn a_font_is_found_by_name_whatever_its_case() {
        assert!(locate("consolas", &|_| true).unwrap().ends_with("consola.ttf"));
        assert_eq!(locate("consolas", &|_| false), None);
    }
    #[test]
    fn every_bundled_font_has_its_own_bold_and_draws() {
        for b in BUNDLED {
            assert_ne!(b.regular, b.bold, "{}", b.name);
            assert!(
                Renderer::with_font(15.0, 1.0, default_theme(), &Font::Bundled(b)).is_some(),
                "{}",
                b.name
            );
        }
    }
    #[test]
    fn every_listed_font_can_draw() {
        for n in names() {
            assert!(Renderer::with_font(15.0, 1.0, default_theme(), &find(&n)).is_some(), "{n}");
        }
    }
}
