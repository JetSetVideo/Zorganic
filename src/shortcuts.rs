//! Rebindable ⌘-shortcuts with keyboard-layout presets.
//!
//! Bindings are stored as the *character* the key produces on the user's
//! layout (`charactersIgnoringModifiers`), so whatever the user presses when
//! rebinding is exactly what will match later — AZERTY, QWERTZ, anything.
//! The French preset avoids keys that need ⌥/⇧ on a Mac AZERTY keyboard
//! ([ ] { } need ⌥⇧) and uses the unshifted digit row (& é " ' ( § è).

use crate::app::{Action, View};
use crate::json::Json;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Qwerty,
    Azerty,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Qwerty => "QWERTY",
            Layout::Azerty => "AZERTY (Français)",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Layout::Qwerty => "qwerty",
            Layout::Azerty => "azerty",
        }
    }

    /// From a TIS input-source id such as `com.apple.keylayout.French`.
    pub fn detect(source_id: &str) -> Layout {
        let s = source_id.to_ascii_lowercase();
        if ["french", "azerty", "belgian", "fr-"].iter().any(|k| s.contains(k)) { Layout::Azerty } else { Layout::Qwerty }
    }
}

pub struct Bindable {
    pub id: &'static str,
    pub label: &'static str,
    pub action: Action,
    pub qwerty: &'static str,
    pub azerty: &'static str,
    /// Always-accepted alternate (digit row etc.), layout independent.
    pub alt: &'static str,
}

pub const BINDABLE: [Bindable; 20] = [
    Bindable { id: "search", label: "Focus search", action: Action::FocusSearch, qwerty: "f", azerty: "f", alt: "" },
    Bindable { id: "up", label: "Parent folder", action: Action::NavUp, qwerty: "u", azerty: "u", alt: "" },
    Bindable { id: "view_globe", label: "View: Globe", action: Action::SetView(View::Globe), qwerty: "1", azerty: "&", alt: "1" },
    Bindable { id: "view_rings", label: "View: Circles", action: Action::SetView(View::Rings), qwerty: "2", azerty: "é", alt: "2" },
    Bindable { id: "view_carousel", label: "View: Carousel", action: Action::SetView(View::Carousel), qwerty: "3", azerty: "\"", alt: "3" },
    Bindable { id: "view_list", label: "View: 2.5D list", action: Action::SetView(View::List), qwerty: "4", azerty: "'", alt: "4" },
    Bindable { id: "view_grid", label: "View: Grid", action: Action::SetView(View::Grid), qwerty: "5", azerty: "(", alt: "5" },
    Bindable { id: "view_sets", label: "View: Sets ∩ ∪", action: Action::SetView(View::Sets), qwerty: "6", azerty: "§", alt: "6" },
    Bindable { id: "view_notes", label: "View: Notes", action: Action::SetView(View::Notes), qwerty: "7", azerty: "è", alt: "7" },
    Bindable { id: "agents", label: "Agents panel", action: Action::TogglePanel(Panel::Agents), qwerty: "g", azerty: "g", alt: "" },
    Bindable { id: "settings", label: "Settings", action: Action::TogglePanel(Panel::Settings), qwerty: ",", azerty: ",", alt: "" },
    Bindable { id: "font_up", label: "Text bigger", action: Action::FontUp, qwerty: "=", azerty: "=", alt: "+" },
    Bindable { id: "font_down", label: "Text smaller", action: Action::FontDown, qwerty: "-", azerty: "-", alt: "" },
    Bindable { id: "line_up", label: "Line spacing +", action: Action::LineUp, qwerty: "]", azerty: ":", alt: "" },
    Bindable { id: "line_down", label: "Line spacing −", action: Action::LineDown, qwerty: "[", azerty: ";", alt: "" },
    Bindable { id: "font", label: "Next typeface", action: Action::CycleFont, qwerty: "j", azerty: "j", alt: "" },
    Bindable { id: "background", label: "Next background", action: Action::CycleBackground, qwerty: "b", azerty: "b", alt: "" },
    Bindable { id: "theme", label: "Next theme", action: Action::CycleTheme, qwerty: "t", azerty: "t", alt: "" },
    Bindable { id: "hud", label: "Performance HUD", action: Action::ToggleHud, qwerty: "i", azerty: "i", alt: "" },
    Bindable { id: "reset", label: "Reset typography", action: Action::ResetTypography, qwerty: "0", azerty: "à", alt: "0" },
];

use crate::app::Panel;

#[derive(Clone, Debug, PartialEq)]
pub struct Shortcuts {
    pub layout: Layout,
    /// Parallel to [`BINDABLE`]; empty string = unbound.
    pub keys: Vec<String>,
}

impl Shortcuts {
    pub fn defaults(layout: Layout) -> Shortcuts {
        Shortcuts {
            layout,
            keys: BINDABLE.iter().map(|b| if layout == Layout::Azerty { b.azerty } else { b.qwerty }.to_string()).collect(),
        }
    }

    pub fn lookup(&self, key: &str) -> Option<Action> {
        let k = key.to_lowercase();
        if k.is_empty() {
            return None;
        }
        BINDABLE
            .iter()
            .zip(&self.keys)
            .find(|(_, bound)| bound.to_lowercase() == k)
            .or_else(|| BINDABLE.iter().zip(&self.keys).find(|(b, _)| b.alt == k))
            .map(|(b, _)| b.action)
    }

    /// Bind slot `i` to `key`; any other slot using that key is unbound.
    pub fn bind(&mut self, i: usize, key: &str) {
        let k = key.to_lowercase();
        for other in self.keys.iter_mut() {
            if other.to_lowercase() == k {
                other.clear();
            }
        }
        if let Some(slot) = self.keys.get_mut(i) {
            *slot = k;
        }
    }

    /// Allocation-free variant of [`Shortcuts::display`].
    pub fn display_into(&self, i: usize, out: &mut impl std::fmt::Write) {
        let _ = match self.keys.get(i).map(String::as_str) {
            Some("") | None => out.write_str("—"),
            Some(k) if k.chars().all(|c| c.is_ascii_alphabetic()) => {
                let _ = out.write_str("⌘");
                k.chars().try_for_each(|c| out.write_char(c.to_ascii_uppercase()))
            }
            Some(k) => write!(out, "⌘{k}"),
        };
    }

    /// "⌘J", "⌘&", "—" for unbound.
    pub fn display(&self, i: usize) -> String {
        match self.keys.get(i).map(String::as_str) {
            Some("") | None => "—".into(),
            // Letters as engraved on the keycap; symbols / accents as typed.
            Some(k) if k.chars().all(|c| c.is_ascii_alphabetic()) => format!("⌘{}", k.to_uppercase()),
            Some(k) => format!("⌘{k}"),
        }
    }

    pub fn to_json(&self) -> Json {
        Json::obj(vec![
            ("layout", Json::str(self.layout.id())),
            ("keys", Json::Obj(BINDABLE.iter().zip(&self.keys).map(|(b, k)| (b.id.to_string(), Json::str(k))).collect())),
        ])
    }

    pub fn from_json(j: &Json) -> Option<Shortcuts> {
        let layout = if j.get("layout")?.as_str()? == "azerty" { Layout::Azerty } else { Layout::Qwerty };
        let mut s = Shortcuts::defaults(layout);
        if let Some(keys) = j.get("keys") {
            for (i, b) in BINDABLE.iter().enumerate() {
                if let Some(k) = keys.get(b.id).and_then(Json::as_str) {
                    s.keys[i] = k.chars().take(4).collect();
                }
            }
        }
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn azerty_preset_uses_unshifted_keys() {
        let s = Shortcuts::defaults(Layout::Azerty);
        assert_eq!(s.lookup("&"), Some(Action::SetView(View::Globe)));
        assert_eq!(s.lookup("é"), Some(Action::SetView(View::Rings)));
        assert_eq!(s.lookup(":"), Some(Action::LineUp));
        assert_eq!(s.lookup("à"), Some(Action::ResetTypography));
        assert_eq!(s.lookup("1"), Some(Action::SetView(View::Globe)), "digit fallback");
        assert_eq!(s.lookup("F"), Some(Action::FocusSearch), "case-insensitive");
        for k in &s.keys {
            assert!(!k.contains(['[', ']', '{', '}']), "no ⌥⇧ keys on AZERTY: {k}");
        }
    }

    #[test]
    fn rebinding_steals_and_roundtrips() {
        let mut s = Shortcuts::defaults(Layout::Qwerty);
        let theme = BINDABLE.iter().position(|b| b.id == "theme").unwrap();
        s.bind(theme, "J");
        assert_eq!(s.lookup("j"), Some(Action::CycleTheme));
        let font = BINDABLE.iter().position(|b| b.id == "font").unwrap();
        assert_eq!(s.display(font), "—", "previous owner of J unbound");
        assert_eq!(s.display(theme), "⌘J");
        let mut buf = crate::stackstr::StackStr::<16>::new();
        s.display_into(theme, &mut buf);
        assert_eq!(buf.as_str(), "⌘J");
        let back = Shortcuts::from_json(&crate::json::parse(&s.to_json().to_pretty()).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(Layout::detect("com.apple.keylayout.French-PC"), Layout::Azerty);
        assert_eq!(Layout::detect("com.apple.keylayout.US"), Layout::Qwerty);
    }
}
