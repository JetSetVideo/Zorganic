//! Color system: 60-30-10 rule with three themes and custom backgrounds.
//!
//! * primary   (60%) — canvas / window base
//! * secondary (30%) — structural chrome: toolbar, status bar, panels
//! * tertiary  (10%) — accent: caret, active controls, highlights

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Rgb {
        Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Opaque pixel in the framebuffer's native 0xAARRGGBB layout.
    pub fn argb(self) -> u32 {
        0xFF00_0000 | (self.0 as u32) << 16 | (self.1 as u32) << 8 | self.2 as u32
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }

    pub fn parse_hex(s: &str) -> Option<Rgb> {
        let t = s.trim();
        let h = t.strip_prefix('#').unwrap_or(t);
        if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(h, 16).ok().map(Rgb::hex)
    }

    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round().clamp(0.0, 255.0) as u8;
        Rgb(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2))
    }

    /// WCAG relative luminance.
    pub fn luminance(self) -> f32 {
        let lin = |c: u8| {
            let c = c as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(self.0) + 0.7152 * lin(self.1) + 0.0722 * lin(self.2)
    }

    pub fn unit(self) -> (f64, f64, f64) {
        (self.0 as f64 / 255.0, self.1 as f64 / 255.0, self.2 as f64 / 255.0)
    }
}

/// WCAG contrast ratio (1.0 ..= 21.0).
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (a.luminance(), b.luminance());
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    Dark,
    Light,
    Mono,
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub primary: Rgb,
    pub surface: Rgb,
    pub secondary: Rgb,
    pub on_secondary: Rgb,
    pub tertiary: Rgb,
    pub active_bg: Rgb,
    pub active_fg: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub border: Rgb,
    pub caret: Rgb,
    pub danger: Rgb,
}

/// Background presets offered in the UI. Index 0 follows the theme.
pub const BG_PRESETS: [(&str, Option<Rgb>); 8] = [
    ("Theme", None),
    ("Midnight", Some(Rgb::hex(0x0B1020))),
    ("Graphite", Some(Rgb::hex(0x232428))),
    ("Paper", Some(Rgb::hex(0xFAF7F0))),
    ("Sepia", Some(Rgb::hex(0xF1E4C8))),
    ("Forest", Some(Rgb::hex(0x10291F))),
    ("Plum", Some(Rgb::hex(0x2A1631))),
    ("Ocean", Some(Rgb::hex(0x0C2A3B))),
];

impl Theme {
    pub const ALL: [Theme; 3] = [Theme::Dark, Theme::Light, Theme::Mono];

    pub fn name(self) -> &'static str {
        match self {
            Theme::Dark => "Dark",
            Theme::Light => "Light",
            Theme::Mono => "Mono",
        }
    }

    pub fn parse(s: &str) -> Option<Theme> {
        Theme::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(s.trim()))
    }

    pub fn next(self) -> Theme {
        match self {
            Theme::Dark => Theme::Light,
            Theme::Light => Theme::Mono,
            Theme::Mono => Theme::Dark,
        }
    }

    pub fn palette(self, background: Option<Rgb>) -> Palette {
        // (primary, surface, secondary, on_secondary, tertiary, on_tertiary, text, muted)
        let (primary, surface, secondary, on_secondary, tertiary, on_tertiary, text, muted) = match self {
            Theme::Dark => (0x111318, 0x171A20, 0x1E222A, 0xDCE0E7, 0x5EEAD4, 0x08201C, 0xE7E9EE, 0x8B93A1),
            Theme::Light => (0xF3F2EE, 0xFFFFFF, 0xE3E1DB, 0x23262C, 0x2F5BEA, 0xFFFFFF, 0x1B1D22, 0x6A707C),
            Theme::Mono => (0xFFFFFF, 0xFFFFFF, 0x000000, 0xFFFFFF, 0x000000, 0xFFFFFF, 0x000000, 0x555555),
        };
        let mut p = Palette {
            primary: Rgb::hex(primary),
            surface: Rgb::hex(surface),
            secondary: Rgb::hex(secondary),
            on_secondary: Rgb::hex(on_secondary),
            tertiary: Rgb::hex(tertiary),
            active_bg: Rgb::hex(tertiary),
            active_fg: Rgb::hex(on_tertiary),
            text: Rgb::hex(text),
            muted: Rgb::hex(muted),
            border: Rgb::hex(0),
            caret: Rgb::hex(tertiary),
            danger: Rgb::hex(0xE5484D),
        };
        if let Some(bg) = background {
            p.primary = bg;
            p.text = if bg.luminance() > 0.35 { Rgb::hex(0x16181D) } else { Rgb::hex(0xECEEF2) };
            p.surface = bg.mix(p.text, 0.035);
            p.muted = bg.mix(p.text, 0.55);
        }
        // Accent must stay visible against both the chrome and the canvas.
        if contrast(p.tertiary, p.secondary) < 2.0 {
            p.active_bg = p.on_secondary;
            p.active_fg = p.secondary;
        }
        if contrast(p.caret, p.surface) < 2.5 {
            p.caret = p.text;
        }
        p.border = p.surface.mix(p.text, 0.14);
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip() {
        let c = Rgb::parse_hex("#0B1020").unwrap();
        assert_eq!(c, Rgb(0x0B, 0x10, 0x20));
        assert_eq!(c.to_hex(), "#0B1020");
        assert_eq!(Rgb::parse_hex("zzzzzz"), None);
        assert_eq!(Rgb::parse_hex("#12345"), None);
        assert_eq!(c.argb(), 0xFF0B1020);
    }

    #[test]
    fn every_theme_and_preset_keeps_text_readable() {
        for t in Theme::ALL {
            for (_, bg) in BG_PRESETS {
                let p = t.palette(bg);
                assert!(contrast(p.text, p.surface) >= 7.0, "{t:?}/{bg:?} text contrast");
                assert!(contrast(p.on_secondary, p.secondary) >= 7.0, "{t:?} chrome contrast");
                assert!(contrast(p.active_fg, p.active_bg) >= 4.5, "{t:?} active contrast");
                assert!(contrast(p.active_bg, p.secondary) >= 2.0, "{t:?} active visible on chrome");
                assert!(contrast(p.caret, p.surface) >= 2.5, "{t:?}/{bg:?} caret visible");
            }
        }
    }

    #[test]
    fn theme_cycle_visits_all() {
        let mut t = Theme::Dark;
        for _ in 0..3 {
            t = t.next();
        }
        assert_eq!(t, Theme::Dark);
        assert_eq!(Theme::parse("mono"), Some(Theme::Mono));
    }
}
