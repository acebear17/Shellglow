// SPDX-License-Identifier: GPL-3.0-only
//! Keeps a company's accent colour readable (WCAG contrast).

type Rgb = [u8; 3];

/// The WCAG contrast ratio (1 to 21) of two colours written as `#RRGGBB` or `#RGB`, or `None`
/// when one of them is not a colour.
#[must_use]
pub fn contrast_ratio(a: &str, b: &str) -> Option<f64> {
    Some(ratio(parse(a)?, parse(b)?))
}

/// The accent as `#rrggbb`, made lighter or darker just enough to reach a contrast of `min`
/// against the background. When no shade does, or the accent is not a colour, it is black or
/// white, whichever stands out more. When the background is not a colour, the accent is
/// returned unchanged.
#[must_use]
pub fn fix_accent(accent: &str, background: &str, min: f64) -> String {
    const STEPS: u16 = 400;

    let Some(background) = parse(background) else { return accent.to_owned() };
    if let Some(accent) = parse(accent) {
        if ratio(accent, background) >= min {
            return text(accent);
        }
        let (hue, saturation, start) = to_hsl(accent);
        for step in 1..=STEPS {
            let change = f64::from(step) / f64::from(STEPS);
            for lightness in [start + change, start - change] {
                let shade = from_hsl(hue, saturation, lightness.clamp(0.0, 1.0));
                if ratio(shade, background) >= min {
                    return text(shade);
                }
            }
        }
    }
    let (black, white) = ([0; 3], [255; 3]);
    text(if ratio(black, background) > ratio(white, background) { black } else { white })
}

fn parse(text: &str) -> Option<Rgb> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let digits: String = match hex.len() {
        3 => hex.chars().flat_map(|digit| [digit, digit]).collect(),
        6 => hex.to_owned(),
        _ => return None,
    };
    let [_, red, green, blue] = u32::from_str_radix(&digits, 16).ok()?.to_be_bytes();
    Some([red, green, blue])
}

fn text([red, green, blue]: Rgb) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

fn luminance(colour: Rgb) -> f64 {
    let [red, green, blue] = colour.map(|channel| {
        let channel = f64::from(channel) / 255.0;
        if channel <= 0.040_45 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn ratio(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Hue (0 to 6), saturation and lightness (0 to 1).
fn to_hsl(colour: Rgb) -> (f64, f64, f64) {
    let [red, green, blue] = colour.map(|channel| f64::from(channel) / 255.0);
    let (max, min) = (red.max(green).max(blue), red.min(green).min(blue));
    let (lightness, spread) = (f64::midpoint(max, min), max - min);
    if spread == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let hue = if max == red {
        ((green - blue) / spread).rem_euclid(6.0)
    } else if max == green {
        (blue - red) / spread + 2.0
    } else {
        (red - green) / spread + 4.0
    };
    (hue, spread / (1.0 - (2.0 * lightness - 1.0).abs()), lightness)
}

fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> Rgb {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let second = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
    let parts = match hue {
        h if h < 1.0 => [chroma, second, 0.0],
        h if h < 2.0 => [second, chroma, 0.0],
        h if h < 3.0 => [0.0, chroma, second],
        h if h < 4.0 => [0.0, second, chroma],
        h if h < 5.0 => [second, 0.0, chroma],
        _ => [chroma, 0.0, second],
    };
    // `as` saturates, so the result always fits.
    parts.map(|part| ((part + lightness - chroma / 2.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_ratios() {
        assert!((contrast_ratio("#000000", "#ffffff").unwrap() - 21.0).abs() < 0.001);
        assert!((contrast_ratio("#FFF", "#777777").unwrap() - 4.478).abs() < 0.01);
        assert!((contrast_ratio("#123456", "#123456").unwrap() - 1.0).abs() < f64::EPSILON);
        for bad in ["", "123456", "#12345", "#gggggg", "#é1234"] {
            assert!(contrast_ratio(bad, "#000000").is_none(), "{bad}");
        }
    }

    #[test]
    fn a_good_accent_is_kept() {
        assert_eq!(fix_accent("#FFCC00", "#101010", 4.5), "#ffcc00");
    }

    #[test]
    fn a_weak_accent_is_fixed() {
        for accent in ["#000080", "#ff0000", "#777777", "#ffff00", "#00ff88", "#101010", "#ffffff"] {
            for background in ["#101010", "#ffffff", "#1e1e2e", "#808080", "#f0f0f0"] {
                let fixed = fix_accent(accent, background, 4.5);
                assert!(contrast_ratio(&fixed, background).unwrap() >= 4.5, "{accent} {background} {fixed}");
            }
        }
    }

    #[test]
    fn a_fixed_accent_keeps_its_hue() {
        let fixed = parse(&fix_accent("#000080", "#101010", 4.5)).unwrap();
        assert!((to_hsl(fixed).0 - 4.0).abs() < 0.1, "still blue");
    }

    #[test]
    fn impossible_and_invalid_input_stays_readable() {
        assert_eq!(fix_accent("#ff0000", "#777777", 20.0), "#000000");
        assert_eq!(fix_accent("not a colour", "#101010", 4.5), "#ffffff");
        assert_eq!(fix_accent("#ff0000", "nothing", 4.5), "#ff0000");
    }
}
