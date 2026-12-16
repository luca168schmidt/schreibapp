//! Seitentaste (Barrel-Button) des Stifts.
//!
//! Wird der Stift mit gedrückter Seitentaste aufgesetzt, gilt für genau
//! diesen einen Strich ein anderes Werkzeug (Standard: Lasso). Das gewählte
//! Werkzeug in den Einstellungen bleibt dabei unverändert; nach dem Absetzen
//! gilt automatisch wieder das vorige. Nur das Aufsetzen zählt: Drücken oder
//! Loslassen der Taste mitten im Strich ändert nichts.
//!
//! Die Radierer-Rückseite des Stifts hat immer Vorrang.

use crate::settings::{BarrelButton, Tool};
use ink_core::PenKind;

/// Werkzeug, das die Seitentaste für einen Strich vorgibt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BarrelTool {
    Lasso,
    Eraser,
    Highlighter,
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
        setting: BarrelButton,
    ) -> Option<BarrelTool> {
        let tool = if eraser || !barrel {
            None
        } else {
            match setting {
                BarrelButton::Lasso => Some(BarrelTool::Lasso),
                BarrelButton::Eraser => Some(BarrelTool::Eraser),
                BarrelButton::Highlighter => Some(BarrelTool::Highlighter),
                BarrelButton::Off => None,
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
            Some(BarrelTool::Highlighter) => Tool::Pen,
            None => chosen,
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

#[cfg(test)]
mod tests {
    use super::*;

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
                b.down(7, false, true, BarrelButton::Lasso),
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
                assert_eq!(b.down(1, false, false, setting), None);
                assert_eq!(b.tool(chosen), chosen);
                assert_eq!(b.pen(PenKind::Fountain), PenKind::Fountain);
                b.up(1);
                // Mit Seitentaste: je nach Einstellung.
                assert_eq!(b.down(1, false, true, setting), with_barrel);
                let want_tool = match with_barrel {
                    Some(BarrelTool::Lasso) => Tool::Lasso,
                    Some(BarrelTool::Eraser) => Tool::Eraser,
                    Some(BarrelTool::Highlighter) => Tool::Pen,
                    None => chosen,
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
    fn eraser_end_wins_over_barrel() {
        for setting in BarrelButton::ALL {
            let mut b = BarrelSwitch::default();
            assert_eq!(b.down(3, true, true, setting), None, "{setting:?}");
            assert_eq!(b.tool(Tool::Pen), Tool::Pen);
            assert_eq!(b.pen(PenKind::Pencil), PenKind::Pencil);
        }
    }

    #[test]
    fn only_the_down_counts() {
        let mut b = BarrelSwitch::default();
        // Ohne Taste aufgesetzt, Taste erst im Strich gedrückt: kein Umschalten.
        assert_eq!(b.down(2, false, false, BarrelButton::Lasso), None);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
        // Mit Taste aufgesetzt: gilt bis zum Absetzen, auch wenn sie losgelassen wird.
        assert_eq!(
            b.down(2, false, true, BarrelButton::Lasso),
            Some(BarrelTool::Lasso)
        );
        // Absetzen eines anderen Zeigers beendet den Strich nicht.
        b.up(9);
        assert_eq!(b.tool(Tool::Pen), Tool::Lasso);
        b.up(2);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
        // Ein neuer Strich ohne Taste setzt zurück, auch ohne vorheriges Up.
        b.down(4, false, true, BarrelButton::Eraser);
        assert_eq!(b.down(4, false, false, BarrelButton::Eraser), None);
        assert_eq!(b.tool(Tool::Pen), Tool::Pen);
    }
}
