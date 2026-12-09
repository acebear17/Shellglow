// SPDX-License-Identifier: GPL-3.0-only
//! Terminal colour schemes.

use serde::{Deserialize, Serialize};

pub type Rgb = (u8, u8, u8);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermTheme {
    pub name: String,
    pub dark: bool,
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Rgb,
    pub ansi: [Rgb; 16],
}

const fn h(x: u32) -> Rgb {
    ((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

/// Name, dark, [text, background, cursor, selection], the 16 colours.
type Row = (&'static str, bool, [u32; 4], [u32; 16]);

#[rustfmt::skip]
const THEMES: &[Row] = &[
    ("Yard Night", true, [0xd9d4c7, 0x15171c, 0xf0a94b, 0x3a3426],
     [0x22252c, 0xe5645a, 0x8fb573, 0xe8b45a, 0x6d9fd6, 0xb98bd0, 0x62b5ad, 0xcfc9bb,
      0x6b7080, 0xf58a80, 0xaad08c, 0xf6cb7d, 0x8fbaeb, 0xd2a8e6, 0x83d0c8, 0xf5f0e4]),
    ("Yard Day", false, [0x2c2a26, 0xfaf7f0, 0xb4620a, 0xf1dfc0],
     [0x2c2a26, 0xb3372c, 0x4a7a2c, 0x8f6100, 0x2a62a8, 0x7c4595, 0x1f7a72, 0x6d685e,
      0x7d776b, 0xc9483c, 0x55892f, 0xa06e05, 0x3871bb, 0x8f54aa, 0x288a81, 0x2c2a26]),
    ("High Contrast", true, [0xffffff, 0x000000, 0xffd75f, 0x4d4d00],
     [0x000000, 0xff6b6b, 0x5fff5f, 0xffff5f, 0x6bb3ff, 0xff8cff, 0x5fffff, 0xffffff,
      0x9e9e9e, 0xff9e9e, 0x9eff9e, 0xffff9e, 0x9eccff, 0xffbdff, 0x9effff, 0xffffff]),
    ("Nord", true, [0xd8dee9, 0x2e3440, 0xd8dee9, 0x434c5e],
     [0x3b4252, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x88c0d0, 0xe5e9f0,
      0x4c566a, 0xbf616a, 0xa3be8c, 0xebcb8b, 0x81a1c1, 0xb48ead, 0x8fbcbb, 0xeceff4]),
    ("Gruvbox Dark", true, [0xebdbb2, 0x282828, 0xebdbb2, 0x504945],
     [0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984,
      0x928374, 0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2]),
    ("Gruvbox Light", false, [0x3c3836, 0xfbf1c7, 0x3c3836, 0xd5c4a1],
     [0xfbf1c7, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0x7c6f64,
      0x928374, 0x9d0006, 0x79740e, 0xb57614, 0x076678, 0x8f3f71, 0x427b58, 0x3c3836]),
    ("Solarized Dark", true, [0x93a1a1, 0x002b36, 0x93a1a1, 0x073642],
     [0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
      0x586e75, 0xcb4b16, 0x859900, 0xb58900, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3]),
    ("Solarized Light", false, [0x586e75, 0xfdf6e3, 0x586e75, 0xeee8d5],
     [0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5,
      0x586e75, 0xcb4b16, 0x657b83, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0x002b36]),
    ("Dracula", true, [0xf8f8f2, 0x282a36, 0xf8f8f2, 0x44475a],
     [0x21222c, 0xff5555, 0x50fa7b, 0xf1fa8c, 0xbd93f9, 0xff79c6, 0x8be9fd, 0xf8f8f2,
      0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff]),
    ("Monokai", true, [0xf8f8f2, 0x272822, 0xf8f8f0, 0x49483e],
     [0x272822, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf8f8f2,
      0x75715e, 0xf92672, 0xa6e22e, 0xf4bf75, 0x66d9ef, 0xae81ff, 0xa1efe4, 0xf9f8f5]),
    ("Tokyo Night", true, [0xc0caf5, 0x1a1b26, 0xc0caf5, 0x33467c],
     [0x15161e, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xa9b1d6,
      0x414868, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5]),
    ("Catppuccin Mocha", true, [0xcdd6f4, 0x1e1e2e, 0xf5e0dc, 0x45475a],
     [0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xbac2de,
      0x585b70, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xf5c2e7, 0x94e2d5, 0xa6adc8]),
    ("Catppuccin Latte", false, [0x4c4f69, 0xeff1f5, 0xdc8a78, 0xccd0da],
     [0x5c5f77, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0xacb0be,
      0x6c6f85, 0xd20f39, 0x40a02b, 0xdf8e1d, 0x1e66f5, 0xea76cb, 0x179299, 0x4c4f69]),
    ("Everforest", true, [0xd3c6aa, 0x2d353b, 0xd3c6aa, 0x475258],
     [0x475258, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa,
      0x859289, 0xe67e80, 0xa7c080, 0xdbbc7f, 0x7fbbb3, 0xd699b6, 0x83c092, 0xd3c6aa]),
    ("Rose Pine", true, [0xe0def4, 0x191724, 0x524f67, 0x403d52],
     [0x26233a, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4,
      0x6e6a86, 0xeb6f92, 0x31748f, 0xf6c177, 0x9ccfd8, 0xc4a7e7, 0xebbcba, 0xe0def4]),
    ("Kanagawa Wave", true, [0xdcd7ba, 0x1f1f28, 0xc8c093, 0x2d4f67],
     [0x16161d, 0xc34043, 0x76946a, 0xc0a36e, 0x7e9cd8, 0x957fb8, 0x6a9589, 0xc8c093,
      0x727169, 0xe82424, 0x98bb6c, 0xe6c384, 0x7fb4ca, 0x938aa9, 0x7aa89f, 0xdcd7ba]),
    ("Ayu Dark", true, [0xb3b1ad, 0x0a0e14, 0xe6b450, 0x253340],
     [0x01060e, 0xea6c73, 0x91b362, 0xf9af4f, 0x53bdfa, 0xfae994, 0x90e1c6, 0xc7c7c7,
      0x686868, 0xf07178, 0xc2d94c, 0xffb454, 0x59c2ff, 0xffee99, 0x95e6cb, 0xffffff]),
    ("Ayu Light", false, [0x575f66, 0xfafafa, 0xff9940, 0xd1e4f4],
     [0x000000, 0xf07171, 0x6c9b00, 0xc78000, 0x399ee6, 0xa37acc, 0x3a9e7e, 0x828c99,
      0x686868, 0xf07171, 0x86b300, 0xf2ae49, 0x399ee6, 0xa37acc, 0x4cbf99, 0x575f66]),
    ("Night Owl", true, [0xd6deeb, 0x011627, 0x80a4c2, 0x1d3b53],
     [0x011627, 0xef5350, 0x22da6e, 0xaddb67, 0x82aaff, 0xc792ea, 0x21c7a8, 0xffffff,
      0x575656, 0xef5350, 0x22da6e, 0xffeb95, 0x82aaff, 0xc792ea, 0x7fdbca, 0xffffff]),
    ("One Dark", true, [0xabb2bf, 0x282c34, 0x528bff, 0x3e4451],
     [0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xabb2bf,
      0x5c6370, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xffffff]),
];

impl TermTheme {
    /// The colour of a 256-palette index (256: text, 257: background, 258: cursor).
    pub fn color(&self, i: usize) -> Rgb {
        match i {
            0..=15 => self.ansi.get(i).copied().unwrap_or(self.foreground),
            16..=231 => {
                let n = i - 16;
                let l = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
                (l(n / 36), l(n / 6 % 6), l(n % 6))
            }
            232..=255 => {
                let v = (8 + (i - 232) * 10) as u8;
                (v, v, v)
            }
            257 => self.background,
            258 => self.cursor,
            _ => self.foreground,
        }
    }
    pub fn from_json(text: &str) -> crate::Result<Self> {
        let t: Self = serde_json::from_str(text)?;
        if t.name.trim().is_empty() {
            return Err(crate::Error::Invalid("the theme has no name".into()));
        }
        Ok(t)
    }
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Every built-in theme.
pub fn built_in() -> Vec<TermTheme> {
    THEMES
        .iter()
        .map(|(name, dark, [fg, bg, cursor, selection], a)| TermTheme {
            name: (*name).into(),
            dark: *dark,
            foreground: h(*fg),
            background: h(*bg),
            cursor: h(*cursor),
            selection: h(*selection),
            ansi: a.map(h),
        })
        .collect()
}

pub fn default_theme() -> TermTheme {
    by_name("Yard Night")
}

/// A built-in theme by name, or the first one when there is none.
pub fn by_name(name: &str) -> TermTheme {
    let all = built_in();
    all.iter().find(|t| t.name.eq_ignore_ascii_case(name)).or(all.first()).cloned().unwrap_or(TermTheme {
        name: String::new(),
        dark: true,
        foreground: (255, 255, 255),
        background: (0, 0, 0),
        cursor: (255, 255, 255),
        selection: (80, 80, 80),
        ansi: [(128, 128, 128); 16],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn themes_have_unique_names_and_readable_text() {
        let t = built_in();
        assert!(t.len() >= 20);
        let names: std::collections::HashSet<_> = t.iter().map(|x| &x.name).collect();
        assert_eq!(names.len(), t.len());
        for x in &t {
            let c = super::super::render::contrast(x.foreground, x.background);
            assert!(c >= 4.1, "{} has contrast {c}", x.name);
        }
    }
    #[test]
    fn palette_and_json() {
        let t = default_theme();
        assert_eq!(t.color(16), (0, 0, 0));
        assert_eq!(t.color(231), (255, 255, 255));
        assert_eq!(t.color(244), (128, 128, 128));
        assert_eq!(TermTheme::from_json(&t.to_json()).unwrap(), t);
        assert!(TermTheme::from_json("{}").is_err());
    }
}
