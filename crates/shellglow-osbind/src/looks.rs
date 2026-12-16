// SPDX-License-Identifier: GPL-3.0-only
//! What the person asked of the whole system for how programs look: less motion, and nothing see-through.

/// What the system is set to. False is also what is said when it can't be read or has no such setting: the
/// person's choice in Shellglow then decides alone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SystemLooks {
    /// Windows: "Animation effects" is off. Linux: the desktop asks for reduced motion, or has its animations off.
    pub less_motion: bool,
    /// Windows: "Transparency effects" is off. Linux desktops have no such setting that programs can read.
    pub less_transparency: bool,
}

/// Ask the system. On Linux this starts a program and waits for it, at most a few seconds: never call it on the
/// thread that draws.
#[must_use]
pub fn system_looks() -> SystemLooks {
    #[cfg(windows)]
    {
        crate::windows::looks::read()
    }
    #[cfg(target_os = "linux")]
    {
        crate::linux::desktop_settings(&NAMESPACES).map(|said| from_portal(&said)).unwrap_or_default()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        SystemLooks::default()
    }
}

/// The groups of the desktop portal's settings that say anything about motion: the common one, GNOME's (which
/// the GTK portal gives on other desktops too) and KDE Plasma's.
#[cfg(target_os = "linux")]
const NAMESPACES: [&str; 3] =
    ["org.freedesktop.appearance", "org.gnome.desktop.interface", "org.kde.kdeglobals.KDE"];

/// Read `busctl`'s answer to the portal's `ReadAll`: each setting as its name in quotes, its type and its value.
/// One that asks for less is enough; an unknown or missing one asks for nothing.
#[cfg(any(target_os = "linux", test))]
fn from_portal(said: &str) -> SystemLooks {
    let words: Vec<&str> = said.split_whitespace().collect();
    let value = |name: &str| {
        words.windows(3).find_map(|w| match w {
            [key, _, value] if key.trim_matches('"') == name && key.starts_with('"') => {
                Some(value.trim_matches('"'))
            }
            _ => None,
        })
    };
    let still =
        value("AnimationDurationFactor").and_then(|f| f.parse::<f64>().ok()).is_some_and(|f| f <= 0.0);
    SystemLooks {
        less_motion: value("reduced-motion") == Some("1")
            || value("enable-animations") == Some("false")
            || still,
        less_transparency: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(said: &str) -> bool {
        from_portal(said).less_motion
    }

    #[test]
    fn each_desktop_s_way_of_asking_for_less_motion_is_read() {
        assert!(motion(r#"a{sa{sv}} 1 "org.freedesktop.appearance" 2 "contrast" u 0 "reduced-motion" u 1"#));
        assert!(motion(
            r#"a{sa{sv}} 1 "org.gnome.desktop.interface" 2 "font-name" s "Sans 11" "enable-animations" b false"#
        ));
        assert!(motion(r#"a{sa{sv}} 1 "org.kde.kdeglobals.KDE" 1 "AnimationDurationFactor" s "0""#));
    }

    #[test]
    fn a_desktop_that_asks_for_nothing_or_says_nothing_changes_nothing() {
        for said in [
            "",
            "a{sa{sv}} 0",
            "nonsense",
            r#"a{sa{sv}} 1 "org.freedesktop.appearance" 1 "reduced-motion" u 0"#,
            r#"a{sa{sv}} 1 "org.gnome.desktop.interface" 1 "enable-animations" b true"#,
            r#"a{sa{sv}} 1 "org.kde.kdeglobals.KDE" 1 "AnimationDurationFactor" s "0.5""#,
            r#"a{sa{sv}} 1 "org.kde.kdeglobals.KDE" 1 "AnimationDurationFactor" s """#,
            r#"a{sa{sv}} 1 "org.freedesktop.appearance" 1 "reduced-motion""#,
        ] {
            assert_eq!(from_portal(said), SystemLooks::default(), "{said}");
        }
    }

    /// Whatever this computer is set to, asking gives an answer and doesn't fail.
    #[test]
    fn the_system_can_be_asked() {
        assert_eq!(system_looks(), system_looks());
    }
}
