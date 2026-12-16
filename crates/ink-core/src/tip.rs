//! Spitzenform des Stifts.
//!
//! Eine schräge Kalligrafie-Spitze macht Striche je nach Richtung breit oder
//! schmal. Die Wirkung wird beim Schreiben in den Druck der Punkte eingerechnet,
//! damit das Dateiformat unverändert bleibt und jede ältere Version den Strich
//! genauso zeichnet.

use crate::stroke::{StrokePoint, StrokeStyle};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipShape {
    /// Runde Spitze: Breite hängt nur vom Druck ab.
    #[default]
    Round,
    /// Schräge Spitze (45°): breit quer zur Kante, schmal entlang der Kante.
    Chisel,
}

impl TipShape {
    pub const ALL: [Self; 2] = [Self::Round, Self::Chisel];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Round => "Rund",
            Self::Chisel => "Schräg (Kalligrafie)",
        }
    }
}

/// Schmalster Anteil der Breite entlang der Spitzenkante.
const CHISEL_MIN: f32 = 0.25;
/// Winkel der Spitzenkante: von links unten nach rechts oben (y zeigt nach unten).
const CHISEL_ANGLE: f32 = -std::f32::consts::FRAC_PI_4;
/// Wie stark ein neuer Richtungswert den bisherigen ersetzt (gegen Zittern).
const DIRECTION_BLEND: f32 = 0.5;

/// Breitenfaktor einer schrägen Spitze für eine Bewegungsrichtung.
#[must_use]
pub fn chisel_factor(dx: f32, dy: f32) -> f32 {
    if dx.hypot(dy) < 1e-6 {
        return 1.0;
    }
    let rel = dy.atan2(dx) - CHISEL_ANGLE;
    CHISEL_MIN + (1.0 - CHISEL_MIN) * rel.sin().abs()
}

/// Rechnet die Spitzenform während des Schreibens in die Punkte ein.
#[derive(Debug, Clone)]
pub struct TipBaker {
    tip: TipShape,
    sensitivity: f32,
    factor: Option<f32>,
}

impl TipBaker {
    #[must_use]
    pub fn new(tip: TipShape, style: &StrokeStyle) -> Self {
        Self {
            tip,
            sensitivity: style.pressure_sensitivity.clamp(0.0, 1.0),
            factor: None,
        }
    }

    /// Stil, mit dem der Strich gespeichert wird. Bei schräger Spitze steckt die
    /// ganze Breitenänderung im Druck, daher volle Druckabhängigkeit.
    #[must_use]
    pub fn stored_style(&self, style: &StrokeStyle) -> StrokeStyle {
        let mut s = style.clone();
        if self.tip == TipShape::Chisel {
            s.pressure_sensitivity = 1.0;
        }
        s
    }

    /// Passt `p` an, bevor er an `points` angehängt wird. Der erste Punkt
    /// bekommt nachträglich den Faktor des zweiten, sobald die Richtung bekannt ist.
    pub fn bake(&mut self, points: &mut [StrokePoint], mut p: StrokePoint) -> StrokePoint {
        if self.tip == TipShape::Round {
            return p;
        }
        let s = self.sensitivity;
        let effective = (1.0 - s) + s * p.pressure.clamp(0.0, 1.0);
        let Some(last) = points.last() else {
            p.pressure = effective;
            return p;
        };
        let f = chisel_factor(p.x - last.x, p.y - last.y);
        let f = match self.factor {
            Some(old) => old + (f - old) * DIRECTION_BLEND,
            None => {
                // Bisher nur ein Punkt ohne Richtung: rückwirkend anpassen.
                if let [first] = points {
                    first.pressure *= f;
                }
                f
            }
        };
        self.factor = Some(f);
        p.pressure = effective * f;
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chisel_is_wide_across_and_thin_along_the_edge() {
        // Entlang der Kante (nach rechts oben) schmal, quer dazu breit.
        let along = chisel_factor(1.0, -1.0);
        let across = chisel_factor(1.0, 1.0);
        assert!((along - CHISEL_MIN).abs() < 1e-4);
        assert!((across - 1.0).abs() < 1e-4);
        assert!((chisel_factor(0.0, 0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn round_tip_leaves_points_alone() {
        let style = StrokeStyle::default();
        let mut b = TipBaker::new(TipShape::Round, &style);
        let mut pts = vec![StrokePoint::new(0.0, 0.0, 0.4)];
        let p = b.bake(&mut pts, StrokePoint::new(5.0, 5.0, 0.4));
        assert!((p.pressure - 0.4).abs() < 1e-6);
        assert_eq!(b.stored_style(&style), style);
    }

    #[test]
    fn chisel_bakes_width_into_pressure() {
        let style = StrokeStyle {
            pressure_sensitivity: 0.0,
            ..Default::default()
        };
        let mut b = TipBaker::new(TipShape::Chisel, &style);
        let stored = b.stored_style(&style);
        assert!((stored.pressure_sensitivity - 1.0).abs() < 1e-6);
        let mut pts = Vec::new();
        let first = b.bake(&mut pts, StrokePoint::new(0.0, 0.0, 0.3));
        pts.push(first);
        // Quer zur Kante: volle Breite, auch für den ersten Punkt.
        let second = b.bake(&mut pts, StrokePoint::new(10.0, 10.0, 0.3));
        pts.push(second);
        assert!((stored.width_at(pts[0].pressure) - style.width).abs() < 1e-4);
        assert!((stored.width_at(pts[1].pressure) - style.width).abs() < 1e-4);
        // Entlang der Kante wird der Strich deutlich schmaler.
        let mut last = pts[1];
        for _ in 0..8 {
            let next = StrokePoint::new(last.x + 10.0, last.y - 10.0, 0.3);
            last = b.bake(&mut pts, next);
            pts.push(last);
        }
        assert!(stored.width_at(last.pressure) < style.width * 0.35);
    }
}
