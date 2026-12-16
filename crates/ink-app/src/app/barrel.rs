//! Seitentaste (Barrel-Button) des Stifts.
//!
//! Wird der Stift mit gedrückter Seitentaste aufgesetzt, gilt für genau
//! diesen einen Strich ein anderes Werkzeug (Standard: Lasso). Das gewählte
//! Werkzeug in den Einstellungen bleibt dabei unverändert; nach dem Absetzen
//! gilt automatisch wieder das vorige. Nur das Aufsetzen zählt: Drücken oder
//! Loslassen der Taste mitten im Strich ändert nichts.
//!
//! Die Radierer-Rückseite des Stifts hat immer Vorrang.
//!
//! Belegung siehe [`crate::buttons`]: außer Werkzeugen auch eine Farbe (nur
//! dieser Strich) oder eine Aktion (läuft beim Aufsetzen einmal, der Strich
//! schreibt dann nicht).
//!
//! Eine per Seitentaste entstandene Auswahl bleibt nach dem Loslassen
//! bestehen, obwohl wieder das vorige Werkzeug gilt ([`floating_down`]):
//! Aufsetzen auf ihr verschiebt sie, Aufsetzen daneben hebt sie auf und das
//! Werkzeug arbeitet im selben Aufsetzen normal (der Strich wird nicht
//! verschluckt).

use crate::buttons::ButtonBinding;
use crate::settings::Tool;
use crate::shortcuts::Action;
use ink_core::{PenKind, Rgba};

/// Werkzeug, das die Seitentaste für einen Strich vorgibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarrelTool {
    Lasso,
    Eraser,
    Highlighter,
    /// Aktiver Stift in dieser Farbe.
    Color(Rgba),
    /// Aktion beim Aufsetzen; der Strich selbst schreibt nicht.
    Action(Action),
}

/// Merkt sich, ob der laufende Strich per Seitentaste umgeschaltet wurde.
#[derive(Debug, Default)]
pub(crate) struct BarrelSwitch {
    /// Zeiger-ID des Strichs und das Werkzeug dafür.
    stroke: Option<(u32, BarrelTool)>,
}

impl BarrelSwitch {
    /// Stift setzt auf. Gibt das Werkzeug für diesen Strich zurück, falls die
    /// Seitentaste es vorgibt; `None` = normales Werkzeug bzw. Rückseite.
    pub(crate) fn down(
        &mut self,
        pointer_id: u32,
        eraser: bool,
        barrel: bool,
        setting: ButtonBinding,
    ) -> Option<BarrelTool> {
        let tool = if eraser || !barrel {
            None
        } else {
            match setting {
                ButtonBinding::Lasso => Some(BarrelTool::Lasso),
                ButtonBinding::Eraser => Some(BarrelTool::Eraser),
                ButtonBinding::Highlighter => Some(BarrelTool::Highlighter),
                ButtonBinding::Color(c) => Some(BarrelTool::Color(c)),
                ButtonBinding::Action(a) => Some(BarrelTool::Action(a)),
                ButtonBinding::Off => None,
            }
        };
        self.stroke = tool.map(|t| (pointer_id, t));
        tool
    }

    /// Stift hebt ab (oder der Strich wurde abgebrochen).
    pub(crate) fn up(&mut self, pointer_id: u32) {
        if self.stroke.is_some_and(|(id, _)| id == pointer_id) {
            self.stroke = None;
        }
    }

    /// Stift schwebt (kein Kontakt). Ein Seitentasten-Strich kann dann nicht
    /// mehr laufen – auch wenn das Absetzen verloren ging (Fenster verlassen,
    /// Fokuswechsel), gilt sofort wieder das vorige Werkzeug.
    pub(crate) fn hover(&mut self) {
        self.stroke = None;
    }

    /// Werkzeug des laufenden Strichs, falls die Seitentaste es vorgibt.
    pub(crate) fn current(&self) -> Option<BarrelTool> {
        self.stroke.map(|(_, t)| t)
    }

    /// Wirksames Werkzeug: während eines Seitentasten-Strichs das der Taste,
    /// sonst das gewählte.
    pub(crate) fn tool(&self, chosen: Tool) -> Tool {
        match self.current() {
            Some(BarrelTool::Lasso) => Tool::Lasso,
            Some(BarrelTool::Eraser) => Tool::Eraser,
            Some(BarrelTool::Highlighter | BarrelTool::Color(_)) => Tool::Pen,
            Some(BarrelTool::Action(_)) | None => chosen,
        }
    }

    /// Farbe des laufenden Strichs, falls die Seitentaste sie vorgibt.
    pub(crate) fn color(&self) -> Option<Rgba> {
        match self.current() {
            Some(BarrelTool::Color(c)) => Some(c),
            _ => None,
        }
    }

    /// Stifttyp des laufenden Strichs: Textmarker per Seitentaste, sonst der gewählte.
    pub(crate) fn pen(&self, chosen: PenKind) -> PenKind {
        if self.current() == Some(BarrelTool::Highlighter) {
            PenKind::Highlighter
        } else {
            chosen
        }
    }
}

/// Wo ein Kontakt relativ zu einer bestehenden Auswahl aufsetzt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectionHit {
    /// Es gibt keine Auswahl.
    NoSelection,
    /// Neben der Auswahl.
    Outside,
    /// Auf dem Auswahlrahmen oder einem Anfasser.
    Inside,
}

/// Was ein Aufsetzen mit der Auswahl macht, wenn nicht das Lasso das gewählte
/// Werkzeug ist (die Auswahl stammt dann z. B. von der Seitentaste).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FloatingDown {
    /// Nichts zu tun (keine Auswahl, oder das Lasso kümmert sich selbst).
    Ignore,
    /// Auswahl ziehen (verschieben, skalieren, drehen); kein Strich.
    Drag,
    /// Auswahl aufheben und im **selben** Aufsetzen mit dem Werkzeug
    /// weitermachen – der erste Strich wird nicht verschluckt.
    ClearAndContinue,
}

/// Entscheidung für Stift (Spitze/Rückseite) und Maus. `may_drag`: dieser
/// Kontakt darf die Auswahl ziehen (nicht mit der Radierer-Rückseite).
/// Finger laufen über `touch.rs` (sie schreiben nie).
pub(crate) fn floating_down(chosen: Tool, hit: SelectionHit, may_drag: bool) -> FloatingDown {
    match hit {
        SelectionHit::NoSelection => FloatingDown::Ignore,
        _ if chosen == Tool::Lasso => FloatingDown::Ignore,
        SelectionHit::Inside if may_drag => FloatingDown::Drag,
        SelectionHit::Inside | SelectionHit::Outside => FloatingDown::ClearAndContinue,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::BarrelButton;

    const TOOLS: [Tool; 5] = [
        Tool::Pen,
        Tool::Eraser,
        Tool::Lasso,
        Tool::Text,
        Tool::Laser,
    ];

    #[test]
    fn lasso_per_seitentaste() {
        for chosen in TOOLS {
            let mut b = BarrelSwitch::default();
            assert_eq!(
                b.down(7, false, true, BarrelButton::Lasso.into()),
                Some(BarrelTool::Lasso)
            );
            assert_eq!(b.tool(chosen), Tool::Lasso);
            // Weitere Punkte desselben Strichs ändern nichts.
            assert_eq!(b.tool(chosen), Tool::Lasso);
            b.up(7);
            assert_eq!(
                b.tool(chosen),
                chosen,
                "nach dem Absetzen wieder {chosen:?}"
            );
            assert_eq!(b.current(), None);
        }
    }

    #[test]
    fn every_setting_with_and_without_barrel() {
        let expected = [
            (BarrelButton::Lasso, Some(BarrelTool::Lasso)),
            (BarrelButton::Eraser, Some(BarrelTool::Eraser)),
            (BarrelButton::Highlighter, Some(BarrelTool::Highlighter)),
            (BarrelButton::Off, None),
        ];
        for (setting, with_barrel) in expected {
            for chosen in TOOLS {
                let mut b = BarrelSwitch::default();
                // Ohne Seitentaste: immer das gewählte Werkzeug.
                assert_eq!(b.down(1, false, false, setting.into()), None);
                assert_eq!(b.tool(chosen), chosen);
                assert_eq!(b.pen(PenKind::Fountain), PenKind::Fountain);
                b.up(1);
                // Mit Seitentaste: je nach Einstellung.
                assert_eq!(b.down(1, false, true, setting.into()), with_barrel);
                let want_tool = match with_barrel {
                    Some(BarrelTool::Lasso) => Tool::Lasso,
                    Some(BarrelTool::Eraser) => Tool::Eraser,
                    Some(BarrelTool::Highlighter | BarrelTool::Color(_)) => Tool::Pen,
                    Some(BarrelTool::Action(_)) | None => chosen,
                };
                assert_eq!(b.tool(chosen), want_tool, "{setting:?} bei {chosen:?}");
                let want_pen = if setting == BarrelButton::Highlighter {
                    PenKind::Highlighter
                } else {
                    PenKind::Fountain
                };
                assert_eq!(b.pen(PenKind::Fountain), want_pen);
                b.up(1);
                assert_eq!(b.tool(chosen), chosen);
                assert_eq!(b.pen(PenKind::Fountain), PenKind::Fountain);
            }
        }
    }

    #[test]
    fn color_and_action_per_stroke() {
        let red = Rgba::rgb(200, 0, 0);
        let mut b = BarrelSwitch::default();
        assert_eq!(
            b.down(1, false, true, ButtonBinding::Color(red)),
            Some(BarrelTool::Color(red))
        );
        assert_eq!(b.tool(Tool::Lasso), Tool::Pen);
        assert_eq!(b.color(), Some(red));
        assert_eq!(b.pen(PenKind::Pencil), PenKind::Pencil);
        b.up(1);
        assert_eq!(b.color(), None);
        assert_eq!(b.tool(Tool::Lasso), Tool::Lasso);
        // Aktion: Werkzeug bleibt, keine Farbe; Radierer-Rückseite gewinnt.
        let act = ButtonBinding::Action(Action::Undo);
        assert_eq!(
            b.down(2, false, true, act),
            Some(BarrelTool::Action(Action::Undo))
        );
        assert_eq!(b.tool(Tool::Text), Tool::Text);
        assert_eq!(b.color(), None);
        assert_eq!(b.down(3, true, true, act), None);
        assert_eq!(b.down(4, false, false, act), None);
    }

    #[test]
    fn eraser_end_wins_over_barrel() {
        for setting in BarrelButton::ALL {
            let mut b = BarrelSwitch::default();
            assert_eq!(b.down(3, true, true, setting.into()), None, "{setting:?}");
            assert_eq!(b.tool(Tool::Pen), Tool::Pen);
            assert_eq!(b.pen(PenKind::Pencil), PenKind::Pencil);
        }
    }

    #[test]
    fn only_the_down_counts() {
        let mut b = BarrelSwitch::default();
        // Ohne Taste aufgesetzt, Taste erst im Strich gedrückt: kein Umschalten.
        assert_eq!(b.down(2, false, false, BarrelButton::Lasso.into()), None);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
        // Mit Taste aufgesetzt: gilt bis zum Absetzen, auch wenn sie losgelassen wird.
        assert_eq!(
            b.down(2, false, true, BarrelButton::Lasso.into()),
            Some(BarrelTool::Lasso)
        );
        // Absetzen eines anderen Zeigers beendet den Strich nicht.
        b.up(9);
        assert_eq!(b.tool(Tool::Pen), Tool::Lasso);
        b.up(2);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
        // Ein neuer Strich ohne Taste setzt zurück, auch ohne vorheriges Up.
        b.down(4, false, true, BarrelButton::Eraser.into());
        assert_eq!(b.down(4, false, false, BarrelButton::Eraser.into()), None);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
    }

    #[test]
    fn hover_returns_to_previous_tool_even_without_up() {
        let mut b = BarrelSwitch::default();
        b.down(5, false, true, BarrelButton::Lasso.into());
        assert_eq!(b.tool(Tool::Pen), Tool::Lasso);
        // Absetzen ging verloren, der Stift schwebt wieder.
        b.hover();
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
    }

    #[test]
    fn floating_selection_decisions() {
        use FloatingDown::{ClearAndContinue, Drag, Ignore};
        use SelectionHit::{Inside, NoSelection, Outside};
        for chosen in [Tool::Pen, Tool::Eraser, Tool::Text, Tool::Laser] {
            assert_eq!(floating_down(chosen, NoSelection, true), Ignore);
            assert_eq!(floating_down(chosen, Inside, true), Drag, "{chosen:?}");
            assert_eq!(floating_down(chosen, Outside, true), ClearAndContinue);
            // Radierer-Rückseite zieht nie: Auswahl weg, radieren.
            assert_eq!(floating_down(chosen, Inside, false), ClearAndContinue);
            assert_eq!(floating_down(chosen, Outside, false), ClearAndContinue);
        }
        // Mit dem Lasso als Werkzeug entscheidet das Lasso selbst.
        for hit in [NoSelection, Outside, Inside] {
            assert_eq!(floating_down(Tool::Lasso, hit, true), Ignore);
        }
    }

    /// Ablauf wie in `handle_native_pen`: Seitentaste → Lasso, Loslassen →
    /// Stift, Aufsetzen außerhalb → Auswahl weg und Strich im selben Down,
    /// innerhalb → Verschieben. Gilt genauso für die Maus (ohne Seitentaste).
    #[test]
    fn lasso_by_barrel_then_back_to_pen() {
        #[derive(Debug, PartialEq)]
        enum Did {
            Lasso,
            MoveSelection,
            Stroke,
        }
        // Ein Aufsetzen: liefert, was passiert, und ob die Auswahl danach noch besteht.
        let down = |b: &mut BarrelSwitch, barrel: bool, selected: bool, inside: bool| {
            let chosen = Tool::Pen;
            if b.down(1, false, barrel, BarrelButton::Lasso.into())
                .is_some()
            {
                // Lasso: auf der Auswahl ziehen, sonst neues Lasso.
                return if selected && inside {
                    (Did::MoveSelection, true)
                } else {
                    (Did::Lasso, true)
                };
            }
            let hit = match (selected, inside) {
                (false, _) => SelectionHit::NoSelection,
                (true, true) => SelectionHit::Inside,
                (true, false) => SelectionHit::Outside,
            };
            match floating_down(b.tool(chosen), hit, true) {
                FloatingDown::Drag => (Did::MoveSelection, true),
                FloatingDown::ClearAndContinue => (Did::Stroke, false),
                FloatingDown::Ignore => (Did::Stroke, selected),
            }
        };
        let mut b = BarrelSwitch::default();
        // Mit Seitentaste einkreisen.
        assert_eq!(down(&mut b, true, false, false), (Did::Lasso, true));
        assert_eq!(b.tool(Tool::Pen), Tool::Lasso);
        b.up(1);
        // Taste losgelassen: sofort wieder Stift, Auswahl bleibt.
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
        // Auf der Auswahl aufsetzen: verschieben, Auswahl bleibt.
        assert_eq!(down(&mut b, false, true, true), (Did::MoveSelection, true));
        b.up(1);
        // Daneben aufsetzen: Auswahl weg, Strich beginnt im selben Down.
        assert_eq!(down(&mut b, false, true, false), (Did::Stroke, false));
        b.up(1);
        // Danach normal weiterschreiben.
        assert_eq!(down(&mut b, false, false, false), (Did::Stroke, false));
        // Taste gedrückt auf der Auswahl: auch dann verschieben.
        assert_eq!(down(&mut b, true, true, true), (Did::MoveSelection, true));
    }
}
