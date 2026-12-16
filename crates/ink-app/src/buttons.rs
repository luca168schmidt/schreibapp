//! Frei belegbare Stift- und Maustasten.
//!
//! Die Seitentaste des Stifts und die Maustasten Mitte, Rechts, Zurück (X1)
//! und Vor (X2) lassen sich mit einem Werkzeug, einer Farbe oder einer Aktion
//! aus der Kürzelliste ([`Action`]) belegen.
//!
//! - **Seitentaste:** gilt wie bisher nur für den Strich, der mit gedrückter
//!   Taste aufgesetzt wird (Werkzeug, Farbe). Eine Aktion läuft beim
//!   Aufsetzen einmal; der Strich selbst schreibt dann nicht.
//! - **Maustasten:** wirken beim Drücken über der Schreibfläche und wechseln
//!   dauerhaft (wie ein Klick in der Werkzeugleiste).
//!
//! Die Radierer-Rückseite des Stifts bleibt fest der Radierer.
//!
//! Ältere Einstellungsdateien kennen nur `barrel_button`; deren Wert wird
//! einmalig übernommen ([`migrate`]).

use crate::settings::BarrelButton;
use crate::shortcuts::Action;
use ink_core::Rgba;
use serde::{Deserialize, Serialize};

/// Stand der Tastenbelegung. 0 = Datei aus der Zeit vor der freien Belegung.
pub const BUTTONS_REV: u32 = 1;

/// Was eine Taste bewirkt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonBinding {
    /// Taste wird ignoriert.
    #[default]
    Off,
    Lasso,
    Eraser,
    Highlighter,
    /// Schreiben in dieser Farbe (Farbton des aktiven Stifts).
    Color(Rgba),
    /// Eine Aktion aus der Kürzelliste.
    Action(Action),
}

/// Art einer Belegung (für die Auswahl in den Einstellungen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingKind {
    Off,
    Lasso,
    Eraser,
    Highlighter,
    Color,
    Action,
}

impl BindingKind {
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Lasso,
        Self::Eraser,
        Self::Highlighter,
        Self::Color,
        Self::Action,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Aus",
            Self::Lasso => "Lasso",
            Self::Eraser => "Radierer",
            Self::Highlighter => "Textmarker",
            Self::Color => "Farbe",
            Self::Action => "Aktion",
        }
    }
}

impl ButtonBinding {
    #[must_use]
    pub const fn kind(self) -> BindingKind {
        match self {
            Self::Off => BindingKind::Off,
            Self::Lasso => BindingKind::Lasso,
            Self::Eraser => BindingKind::Eraser,
            Self::Highlighter => BindingKind::Highlighter,
            Self::Color(_) => BindingKind::Color,
            Self::Action(_) => BindingKind::Action,
        }
    }

    /// Belegung einer anderen Art; Farbe/Aktion behalten ihren Wert, wenn
    /// die Art gleich bleibt, sonst gilt `color` bzw. die erste Aktion.
    #[must_use]
    pub fn with_kind(self, kind: BindingKind, color: Rgba) -> Self {
        if self.kind() == kind {
            return self;
        }
        match kind {
            BindingKind::Off => Self::Off,
            BindingKind::Lasso => Self::Lasso,
            BindingKind::Eraser => Self::Eraser,
            BindingKind::Highlighter => Self::Highlighter,
            BindingKind::Color => Self::Color(color),
            BindingKind::Action => Self::Action(Action::Undo),
        }
    }
}

impl From<BarrelButton> for ButtonBinding {
    fn from(b: BarrelButton) -> Self {
        match b {
            BarrelButton::Lasso => Self::Lasso,
            BarrelButton::Eraser => Self::Eraser,
            BarrelButton::Highlighter => Self::Highlighter,
            BarrelButton::Off => Self::Off,
        }
    }
}

/// Eine belegbare Taste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Seitentaste des Stifts.
    Barrel,
    MouseMiddle,
    MouseRight,
    /// Daumentaste „Zurück“ (X1).
    MouseBack,
    /// Daumentaste „Vor“ (X2).
    MouseForward,
}

impl Button {
    pub const ALL: [Self; 5] = [
        Self::Barrel,
        Self::MouseMiddle,
        Self::MouseRight,
        Self::MouseBack,
        Self::MouseForward,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Barrel => "Seitentaste (Stift)",
            Self::MouseMiddle => "Mittlere Maustaste",
            Self::MouseRight => "Rechte Maustaste",
            Self::MouseBack => "Maustaste Zurück (X1)",
            Self::MouseForward => "Maustaste Vor (X2)",
        }
    }

    /// Maustaste zu einer egui-Taste (die linke ist nie belegbar).
    #[must_use]
    pub const fn from_pointer(b: egui::PointerButton) -> Option<Self> {
        match b {
            egui::PointerButton::Primary => None,
            egui::PointerButton::Middle => Some(Self::MouseMiddle),
            egui::PointerButton::Secondary => Some(Self::MouseRight),
            egui::PointerButton::Extra1 => Some(Self::MouseBack),
            egui::PointerButton::Extra2 => Some(Self::MouseForward),
        }
    }
}

/// Belegung aller Tasten. Standard: Seitentaste = Lasso, Maustasten aus
/// (verhält sich also wie vor der freien Belegung).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ButtonBindings {
    pub barrel: ButtonBinding,
    pub mouse_middle: ButtonBinding,
    pub mouse_right: ButtonBinding,
    pub mouse_back: ButtonBinding,
    pub mouse_forward: ButtonBinding,
}

impl Default for ButtonBindings {
    fn default() -> Self {
        Self {
            barrel: ButtonBinding::Lasso,
            mouse_middle: ButtonBinding::Off,
            mouse_right: ButtonBinding::Off,
            mouse_back: ButtonBinding::Off,
            mouse_forward: ButtonBinding::Off,
        }
    }
}

impl ButtonBindings {
    #[must_use]
    pub const fn get(&self, b: Button) -> ButtonBinding {
        match b {
            Button::Barrel => self.barrel,
            Button::MouseMiddle => self.mouse_middle,
            Button::MouseRight => self.mouse_right,
            Button::MouseBack => self.mouse_back,
            Button::MouseForward => self.mouse_forward,
        }
    }

    pub fn get_mut(&mut self, b: Button) -> &mut ButtonBinding {
        match b {
            Button::Barrel => &mut self.barrel,
            Button::MouseMiddle => &mut self.mouse_middle,
            Button::MouseRight => &mut self.mouse_right,
            Button::MouseBack => &mut self.mouse_back,
            Button::MouseForward => &mut self.mouse_forward,
        }
    }
}

/// Hebt ältere Einstellungen an: die alte Seitentasten-Wahl wird übernommen.
/// Gibt den neuen Stand zurück.
pub fn migrate(rev: u32, old_barrel: BarrelButton, buttons: &mut ButtonBindings) -> u32 {
    if rev < 1 {
        buttons.barrel = old_barrel.into();
    }
    rev.max(BUTTONS_REV)
}

/// Was ein Maustasten-Druck über der Schreibfläche auslöst.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEffect {
    None,
    /// Werkzeug wechseln (Lasso/Radierer über ihre Aktionen).
    Run(Action),
    /// Textmarker als Stift wählen.
    Highlighter,
    /// Farbe des aktiven Stifts setzen und zum Stift wechseln.
    Color(Rgba),
}

#[must_use]
pub const fn mouse_effect(binding: ButtonBinding) -> MouseEffect {
    match binding {
        ButtonBinding::Off => MouseEffect::None,
        ButtonBinding::Lasso => MouseEffect::Run(Action::Lasso),
        ButtonBinding::Eraser => MouseEffect::Run(Action::Eraser),
        ButtonBinding::Highlighter => MouseEffect::Highlighter,
        ButtonBinding::Color(c) => MouseEffect::Color(c),
        ButtonBinding::Action(a) => MouseEffect::Run(a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_behaves_like_before() {
        let b = ButtonBindings::default();
        assert_eq!(b.barrel, ButtonBinding::Lasso);
        for m in [
            Button::MouseMiddle,
            Button::MouseRight,
            Button::MouseBack,
            Button::MouseForward,
        ] {
            assert_eq!(b.get(m), ButtonBinding::Off);
            assert_eq!(mouse_effect(b.get(m)), MouseEffect::None);
        }
    }

    #[test]
    fn migration_takes_old_barrel_value_once() {
        for old in BarrelButton::ALL {
            let mut b = ButtonBindings::default();
            let rev = migrate(0, old, &mut b);
            assert_eq!(rev, BUTTONS_REV);
            assert_eq!(b.barrel, ButtonBinding::from(old));
        }
        // Danach bleibt die eigene Wahl, auch wenn das alte Feld anders steht.
        let mut b = ButtonBindings {
            barrel: ButtonBinding::Action(Action::Undo),
            ..ButtonBindings::default()
        };
        assert_eq!(
            migrate(BUTTONS_REV, BarrelButton::Eraser, &mut b),
            BUTTONS_REV
        );
        assert_eq!(b.barrel, ButtonBinding::Action(Action::Undo));
    }

    #[test]
    fn serde_roundtrip_and_unknown_fields() {
        let b = ButtonBindings {
            barrel: ButtonBinding::Color(Rgba::rgb(1, 2, 3)),
            mouse_middle: ButtonBinding::Action(Action::Undo),
            mouse_right: ButtonBinding::Eraser,
            mouse_back: ButtonBinding::Highlighter,
            mouse_forward: ButtonBinding::Off,
        };
        let json = serde_json::to_string(&b).unwrap();
        let again: ButtonBindings = serde_json::from_str(&json).unwrap();
        assert_eq!(again, b);
        // Fehlende Felder = Standard.
        let part: ButtonBindings = serde_json::from_str(r#"{"mouse_right":"lasso"}"#).unwrap();
        assert_eq!(part.mouse_right, ButtonBinding::Lasso);
        assert_eq!(part.barrel, ButtonBinding::Lasso);
    }

    #[test]
    fn mouse_effects() {
        assert_eq!(
            mouse_effect(ButtonBinding::Lasso),
            MouseEffect::Run(Action::Lasso)
        );
        assert_eq!(
            mouse_effect(ButtonBinding::Eraser),
            MouseEffect::Run(Action::Eraser)
        );
        assert_eq!(
            mouse_effect(ButtonBinding::Highlighter),
            MouseEffect::Highlighter
        );
        let c = Rgba::rgb(9, 8, 7);
        assert_eq!(mouse_effect(ButtonBinding::Color(c)), MouseEffect::Color(c));
        assert_eq!(
            mouse_effect(ButtonBinding::Action(Action::Redo)),
            MouseEffect::Run(Action::Redo)
        );
    }

    #[test]
    fn kind_switch_keeps_values() {
        let c = Rgba::rgb(10, 20, 30);
        let b = ButtonBinding::Action(Action::Save);
        assert_eq!(b.with_kind(BindingKind::Action, c), b);
        assert_eq!(b.with_kind(BindingKind::Color, c), ButtonBinding::Color(c));
        assert_eq!(
            ButtonBinding::Off.with_kind(BindingKind::Action, c),
            ButtonBinding::Action(Action::Undo)
        );
        for k in BindingKind::ALL {
            assert_eq!(ButtonBinding::Off.with_kind(k, c).kind(), k);
        }
    }

    #[test]
    fn pointer_buttons() {
        assert_eq!(Button::from_pointer(egui::PointerButton::Primary), None);
        assert_eq!(
            Button::from_pointer(egui::PointerButton::Extra2),
            Some(Button::MouseForward)
        );
    }
}
