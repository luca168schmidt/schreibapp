//! Anpassbare Tastenkürzel.
//!
//! In den Einstellungen stehen nur Abweichungen vom Standard
//! (`Aktion → "Ctrl+Shift+S"`, leerer Text = kein Kürzel). Kopieren,
//! Ausschneiden, Einfügen, Entf und Strg+Tab bleiben fest, weil das System
//! sie selbst liefert.

use egui::{Key, KeyboardShortcut, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Aktionen, die ein Tastenkürzel haben können.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Undo,
    Redo,
    Save,
    SaveAs,
    Open,
    New,
    CloseTab,
    FitWidth,
    Present,
    Focus,
    Sidebar,
    Pen,
    Eraser,
    Lasso,
    Text,
    Laser,
    Ruler,
    Palette,
    ScreenSnip,
}

impl Action {
    pub const ALL: [Self; 19] = [
        Self::Undo,
        Self::Redo,
        Self::Save,
        Self::SaveAs,
        Self::Open,
        Self::New,
        Self::CloseTab,
        Self::FitWidth,
        Self::Present,
        Self::Focus,
        Self::Sidebar,
        Self::Pen,
        Self::Eraser,
        Self::Lasso,
        Self::Text,
        Self::Laser,
        Self::Ruler,
        Self::Palette,
        Self::ScreenSnip,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Undo => "Rückgängig",
            Self::Redo => "Wiederholen",
            Self::Save => "Speichern",
            Self::SaveAs => "Speichern unter",
            Self::Open => "Öffnen",
            Self::New => "Neue Notiz",
            Self::CloseTab => "Tab schließen",
            Self::FitWidth => "Auf Seitenbreite einpassen",
            Self::Present => "Präsentieren an/aus",
            Self::Focus => "Fokusmodus an/aus",
            Self::Sidebar => "Seitenleiste ein/aus",
            Self::Pen => "Stift",
            Self::Eraser => "Radierer",
            Self::Lasso => "Lasso",
            Self::Text => "Text",
            Self::Laser => "Laserpointer",
            Self::Ruler => "Lineal ein/aus",
            Self::Palette => "Befehlspalette",
            Self::ScreenSnip => "Bildschirmausschnitt",
        }
    }

    /// Standardbelegung.
    #[must_use]
    pub fn default_binding(self) -> Option<Binding> {
        let cmd = |key| Some(Binding::new(Modifiers::COMMAND, key));
        let plain = |key| Some(Binding::new(Modifiers::NONE, key));
        match self {
            Self::Undo => cmd(Key::Z),
            Self::Redo => cmd(Key::Y),
            Self::Save => cmd(Key::S),
            Self::SaveAs => Some(Binding::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::S)),
            Self::Open => cmd(Key::O),
            Self::New => cmd(Key::N),
            Self::CloseTab => cmd(Key::W),
            Self::FitWidth => cmd(Key::Num0),
            Self::Present => plain(Key::F5),
            Self::Focus => plain(Key::F11),
            Self::Sidebar => cmd(Key::B),
            Self::Pen => plain(Key::P),
            Self::Eraser => plain(Key::E),
            Self::Lasso => plain(Key::L),
            Self::Text => plain(Key::T),
            Self::Laser => None,
            Self::Ruler => plain(Key::R),
            Self::Palette => cmd(Key::K),
            // Strg+Umschalt+S ist „Speichern unter“; A wie Ausschnitt.
            Self::ScreenSnip => Some(Binding::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::A)),
        }
    }
}

/// Eine Tastenkombination (Strg/Umschalt/Alt + Taste).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Binding {
    #[must_use]
    pub fn new(m: Modifiers, key: Key) -> Self {
        Self {
            ctrl: m.ctrl || m.command,
            shift: m.shift,
            alt: m.alt,
            key,
        }
    }

    #[must_use]
    pub fn modifiers(self) -> Modifiers {
        let mut m = Modifiers::NONE;
        if self.ctrl {
            m |= Modifiers::COMMAND;
        }
        if self.shift {
            m |= Modifiers::SHIFT;
        }
        if self.alt {
            m |= Modifiers::ALT;
        }
        m
    }

    #[must_use]
    pub fn shortcut(self) -> KeyboardShortcut {
        KeyboardShortcut::new(self.modifiers(), self.key)
    }

    /// Zahl der Zusatztasten (längere Kombinationen werden zuerst geprüft).
    #[must_use]
    pub fn weight(self) -> u8 {
        u8::from(self.ctrl) + u8::from(self.shift) + u8::from(self.alt)
    }

    /// Speicherform, z. B. `Ctrl+Shift+S`.
    #[must_use]
    pub fn encode(self) -> String {
        let mut s = String::new();
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(self.key.name());
        s
    }

    #[must_use]
    pub fn decode(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        // „Ctrl++“ → letzte Taste ist das Plus.
        if text.ends_with("++") {
            parts.truncate(parts.len().saturating_sub(2));
            parts.push("+");
        }
        let key = Key::from_name(parts.pop()?)?;
        let mut b = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key,
        };
        for p in parts {
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "strg" | "cmd" => b.ctrl = true,
                "shift" | "umschalt" => b.shift = true,
                "alt" => b.alt = true,
                _ => return None,
            }
        }
        Some(b)
    }

    /// Anzeige auf Deutsch, z. B. `Strg+Umschalt+S`.
    #[must_use]
    pub fn label(self) -> String {
        let mut s = String::new();
        for (on, name) in [
            (self.ctrl, "Strg+"),
            (self.shift, "Umschalt+"),
            (self.alt, "Alt+"),
        ] {
            if on {
                s.push_str(name);
            }
        }
        s.push_str(key_label(self.key));
        s
    }
}

fn key_label(k: Key) -> &'static str {
    match k {
        Key::Space => "Leertaste",
        Key::Enter => "Eingabe",
        Key::Backspace => "Rücktaste",
        Key::Delete => "Entf",
        Key::Escape => "Esc",
        Key::ArrowLeft => "←",
        Key::ArrowRight => "→",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        Key::PageUp => "Bild↑",
        Key::PageDown => "Bild↓",
        Key::Insert => "Einfg",
        Key::Home => "Pos1",
        Key::End => "Ende",
        other => other.symbol_or_name(),
    }
}

/// Belegung aus den gespeicherten Abweichungen.
#[must_use]
pub fn binding(overrides: &BTreeMap<Action, String>, action: Action) -> Option<Binding> {
    match overrides.get(&action) {
        Some(text) if text.is_empty() => None,
        Some(text) => Binding::decode(text).or_else(|| action.default_binding()),
        None => action.default_binding(),
    }
}

/// Setzt ein Kürzel (`None` = entfernen). Ist es schon an eine andere Aktion
/// vergeben, verliert diese es; sie wird zurückgegeben.
pub fn assign(
    overrides: &mut BTreeMap<Action, String>,
    action: Action,
    new: Option<Binding>,
) -> Option<Action> {
    let mut displaced = None;
    if let Some(b) = new {
        for other in Action::ALL {
            if other != action && binding(overrides, other) == Some(b) {
                set(overrides, other, None);
                displaced = Some(other);
            }
        }
    }
    set(overrides, action, new);
    displaced
}

fn set(overrides: &mut BTreeMap<Action, String>, action: Action, b: Option<Binding>) {
    if b == action.default_binding() {
        overrides.remove(&action);
    } else {
        overrides.insert(action, b.map(Binding::encode).unwrap_or_default());
    }
}

/// Alle aktuellen Belegungen, längste Kombinationen zuerst.
#[must_use]
pub fn resolved(overrides: &BTreeMap<Action, String>) -> Vec<(Action, Binding)> {
    let mut v: Vec<(Action, Binding)> = Action::ALL
        .iter()
        .filter_map(|&a| binding(overrides, a).map(|b| (a, b)))
        .collect();
    v.sort_by_key(|(_, b)| std::cmp::Reverse(b.weight()));
    v
}

/// Liest die Abweichungen tolerant: unbekannte Aktionen (z. B. aus einer
/// neueren Version) werden übersprungen, statt alle Einstellungen zu verwerfen.
///
/// # Errors
/// Nur wenn der Eintrag gar keine Zuordnung von Text zu Text ist.
pub fn de_overrides<'de, D>(d: D) -> Result<BTreeMap<Action, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: BTreeMap<String, String> = BTreeMap::deserialize(d)?;
    Ok(raw
        .into_iter()
        .filter_map(|(k, v)| {
            let a: Action = serde_json::from_value(serde_json::Value::String(k)).ok()?;
            Some((a, v))
        })
        .collect())
}

/// Ist die Taste als Kürzel brauchbar? (Reine Zusatztasten, Esc und
/// Tab bleiben dem System vorbehalten.)
#[must_use]
pub fn assignable(key: Key) -> bool {
    !matches!(key, Key::Escape | Key::Tab)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrip() {
        for a in Action::ALL {
            if let Some(b) = a.default_binding() {
                assert_eq!(Binding::decode(&b.encode()), Some(b), "{a:?}");
            }
        }
        let b = Binding::decode("Ctrl+Shift+S");
        assert_eq!(
            b,
            Some(Binding::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::S))
        );
        assert_eq!(b.map(Binding::label).as_deref(), Some("Strg+Umschalt+S"));
        assert_eq!(Binding::decode("Ctrl+Hyper+S"), None);
        assert_eq!(Binding::decode(""), None);
    }

    #[test]
    fn defaults_are_unique() {
        let all = resolved(&BTreeMap::new());
        for (i, (_, a)) in all.iter().enumerate() {
            for (_, b) in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn assign_moves_conflicting_binding() {
        let mut o = BTreeMap::new();
        let ctrl_s = Binding::new(Modifiers::COMMAND, Key::S);
        // Strg+S auf „Öffnen“ legen: „Speichern“ verliert es.
        assert_eq!(
            assign(&mut o, Action::Open, Some(ctrl_s)),
            Some(Action::Save)
        );
        assert_eq!(binding(&o, Action::Open), Some(ctrl_s));
        assert_eq!(binding(&o, Action::Save), None);
        // Zurück auf Standard: Eintrag verschwindet.
        assign(&mut o, Action::Save, Action::Save.default_binding());
        assign(&mut o, Action::Open, Action::Open.default_binding());
        assert!(o.is_empty());
        // Entfernen wird als leerer Text gespeichert.
        assign(&mut o, Action::Pen, None);
        assert_eq!(o.get(&Action::Pen).map(String::as_str), Some(""));
        assert_eq!(binding(&o, Action::Pen), None);
    }

    #[test]
    fn unknown_actions_are_skipped() {
        #[derive(Deserialize)]
        struct W {
            #[serde(deserialize_with = "de_overrides")]
            m: BTreeMap<Action, String>,
        }
        let w: Result<W, _> =
            serde_json::from_str(r#"{"m":{"save":"Ctrl+Alt+S","zaubern":"Ctrl+Q"}}"#);
        let m = w.map(|w| w.m).unwrap_or_default();
        assert_eq!(m.len(), 1);
        assert_eq!(m.get(&Action::Save).map(String::as_str), Some("Ctrl+Alt+S"));
    }

    #[test]
    fn longer_combinations_first() {
        let r = resolved(&BTreeMap::new());
        let pos = |a| r.iter().position(|(x, _)| *x == a);
        assert!(pos(Action::SaveAs) < pos(Action::Save));
    }
}
