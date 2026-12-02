use slint::{Brush, Color};

/// Palette proposée dans le sélecteur de couleur (lisible sur le fond sombre de l'app).
pub const PALETTE: &[&str] = &[
    "#2a2a2f", "#5b4bb7", "#7c3aed", "#db2777", "#e5484d", "#f97316",
    "#f59e0b", "#eab308", "#22c55e", "#10b981", "#14b8a6", "#06b6d4",
    "#0ea5e9", "#3a7be0", "#6366f1", "#64748b",
];

/// Couleur RGBA (0..255) lue depuis `#rrggbb` ou `#rrggbbaa`.
pub fn hex_to_rgba(hex: &str) -> Option<(u8, u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if !(h.len() == 6 || h.len() == 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let a = if h.len() == 8 { p(6)? } else { 255 };
    Some((p(0)?, p(2)?, p(4)?, a))
}

pub fn parse_hex(hex: &str) -> Option<Brush> {
    let (r, g, b, a) = hex_to_rgba(hex)?;
    Some(Brush::from(Color::from_argb_u8(a, r, g, b)))
}

pub fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

/// `#rrggbb` si opaque, `#rrggbbaa` sinon.
pub fn rgba_to_hex(r: u8, g: u8, b: u8, a: u8) -> String {
    if a == 255 {
        rgb_to_hex(r, g, b)
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", r, g, b, a)
    }
}

pub fn hex_to_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    hex_to_rgba(hex).map(|(r, g, b, _)| (r, g, b))
}

pub fn brush_from_rgb(r: u8, g: u8, b: u8) -> Brush {
    Brush::from(Color::from_rgb_u8(r, g, b))
}

pub fn brush_from_hex_or_default(hex: Option<&str>, default: (u8, u8, u8)) -> Brush {
    hex.and_then(parse_hex)
        .unwrap_or_else(|| Brush::from(Color::from_rgb_u8(default.0, default.1, default.2)))
}

/// HSV (teinte 0..360, saturation et valeur 0..1) → RGB.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0) / 60.0;
    let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let to = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (to(r), to(g), to(b))
}

/// RGB → HSV (teinte 0..360, saturation et valeur 0..1).
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_hex_green() {
        assert!(parse_hex("#2ecc71").is_some());
    }

    #[test]
    fn hex_with_alpha() {
        assert_eq!(hex_to_rgba("#ff000080"), Some((255, 0, 0, 128)));
        assert_eq!(hex_to_rgba("#00ff00"), Some((0, 255, 0, 255)));
        assert_eq!(hex_to_rgba("#zzz"), None);
        assert_eq!(rgba_to_hex(255, 0, 0, 128), "#ff000080");
        assert_eq!(rgba_to_hex(255, 0, 0, 255), "#ff0000");
    }

    #[test]
    fn hsv_round_trip() {
        for hex in PALETTE {
            let (r, g, b) = hex_to_rgb(hex).unwrap();
            let (h, s, v) = rgb_to_hsv(r, g, b);
            assert_eq!(hsv_to_rgb(h, s, v), (r, g, b), "{hex}");
        }
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), (255, 0, 0));
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), (0, 255, 0));
    }
}
