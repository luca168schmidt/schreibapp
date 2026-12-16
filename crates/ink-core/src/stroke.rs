//! Striche als Vektordaten.

use crate::color::Rgba;
use crate::geom::{Point, Rect};
use crate::id::ItemId;
use crate::line_style::{LineDash, LineEnds};
use serde::{Deserialize, Serialize};

/// Art des Stifts. Bestimmt, wie Breite und Deckkraft aus dem Druck entstehen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PenKind {
    /// Füller: stark druckabhängige Breite.
    #[default]
    Fountain,
    /// Kugelschreiber: nahezu konstante Breite.
    Ballpoint,
    /// Bleistift: leicht körnig, druckabhängige Deckkraft.
    Pencil,
    /// Textmarker: breit, transparent, liegt unter der Schrift.
    Highlighter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrokeStyle {
    pub pen: PenKind,
    pub color: Rgba,
    /// Nennbreite in Punkt bei vollem Druck.
    pub width: f32,
    /// 0 = Druck ignorieren, 1 = Breite vollständig druckabhängig.
    pub pressure_sensitivity: f32,
    /// Strichart (fehlt in älteren Dateien = durchgezogen).
    #[serde(default, skip_serializing_if = "LineDash::is_solid")]
    pub dash: LineDash,
    /// Linienenden (fehlt in älteren Dateien = keine).
    #[serde(default, skip_serializing_if = "LineEnds::is_none")]
    pub ends: LineEnds,
    /// Füllung geschlossener Formen (fehlt in älteren Dateien = keine).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<crate::fill::ShapeFill>,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            pen: PenKind::Fountain,
            color: Rgba::rgb(0x1B, 0x2A, 0x49),
            width: 2.0,
            pressure_sensitivity: 0.7,
            dash: LineDash::Solid,
            ends: LineEnds::None,
            fill: None,
        }
    }
}

impl PenKind {
    pub const ALL: [Self; 4] = [
        Self::Fountain,
        Self::Ballpoint,
        Self::Pencil,
        Self::Highlighter,
    ];

    /// Deutscher Anzeigename.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fountain => "Füller",
            Self::Ballpoint => "Kugelschreiber",
            Self::Pencil => "Bleistift",
            Self::Highlighter => "Textmarker",
        }
    }
}

impl StrokeStyle {
    /// Sinnvolle Grundeinstellung je Stifttyp.
    #[must_use]
    pub fn default_for(pen: PenKind) -> Self {
        match pen {
            PenKind::Fountain => Self {
                pen,
                color: Rgba::rgb(0x1B, 0x2A, 0x49),
                width: 2.2,
                pressure_sensitivity: 0.8,
                ..Self::default()
            },
            PenKind::Ballpoint => Self {
                pen,
                color: Rgba::rgb(0x12, 0x3E, 0x9C),
                width: 1.4,
                pressure_sensitivity: 0.2,
                ..Self::default()
            },
            PenKind::Pencil => Self {
                pen,
                color: Rgba::rgb(0x3A, 0x3A, 0x3A),
                width: 1.6,
                pressure_sensitivity: 0.4,
                ..Self::default()
            },
            PenKind::Highlighter => Self {
                pen,
                color: Rgba::with_alpha(0xFF, 0xE0, 0x1A, 0x80),
                width: 12.0,
                pressure_sensitivity: 0.0,
                ..Self::default()
            },
        }
    }

    /// Mindestbreite als Anteil der Nennbreite, damit auch leichte Striche sichtbar bleiben.
    const MIN_WIDTH_FACTOR: f32 = 0.15;

    /// Breite in Punkt für einen Druckwert in `0..=1`.
    #[must_use]
    pub fn width_at(&self, pressure: f32) -> f32 {
        let p = pressure.clamp(0.0, 1.0);
        let s = self.pressure_sensitivity.clamp(0.0, 1.0);
        let factor = (1.0 - s) + s * p;
        self.width.max(0.0) * factor.max(Self::MIN_WIDTH_FACTOR)
    }
}

/// Ein abgetasteter Punkt des Strichs in Seitenkoordinaten.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
    /// Normierter Druck `0..=1`.
    pub pressure: f32,
    /// Neigung in Grad (−90..=90), 0 wenn unbekannt.
    pub tilt_x: i8,
    pub tilt_y: i8,
    /// Millisekunden seit Strichbeginn.
    pub t_ms: u32,
}

impl StrokePoint {
    #[must_use]
    pub const fn new(x: f32, y: f32, pressure: f32) -> Self {
        Self {
            x,
            y,
            pressure,
            tilt_x: 0,
            tilt_y: 0,
            t_ms: 0,
        }
    }

    #[must_use]
    pub const fn pos(&self) -> Point {
        Point::new(self.x, self.y)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub id: ItemId,
    pub style: StrokeStyle,
    pub points: Vec<StrokePoint>,
    /// Gruppe und Link (ältere Dateien: leer; ältere Programme ignorieren das Feld).
    #[serde(default, skip_serializing_if = "crate::document::ItemExtra::is_empty")]
    pub extra: crate::document::ItemExtra,
    /// Stützpunkte einer Kurve (Spline), über die sie nachträglich angepasst
    /// werden kann; `points` ist die abgetastete Kurve. Fehlt bei gewöhnlichen
    /// Strichen und in älteren Dateien.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curve: Option<Vec<Point>>,
}

impl Stroke {
    #[must_use]
    pub fn new(style: StrokeStyle) -> Self {
        Self {
            id: ItemId::new(),
            style,
            points: Vec::new(),
            extra: crate::document::ItemExtra::default(),
            curve: None,
        }
    }

    /// Fügt einen Punkt hinzu. Punkte, die (fast) auf dem letzten liegen,
    /// werden verworfen, aktualisieren aber dessen Druck auf das Maximum.
    /// Gibt zurück, ob ein neuer Punkt angelegt wurde.
    pub fn push(&mut self, p: StrokePoint, min_distance: f32) -> bool {
        if !p.x.is_finite() || !p.y.is_finite() {
            return false;
        }
        if let Some(last) = self.points.last_mut()
            && last.pos().distance(p.pos()) < min_distance
        {
            last.pressure = last.pressure.max(p.pressure);
            return false;
        }
        self.points.push(p);
        true
    }

    /// Umgebendes Rechteck inklusive Strichbreite.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        let mut r = Rect::EMPTY;
        let mut max_half = 0.0_f32;
        for p in &self.points {
            r.include_point(p.pos());
            max_half = max_half.max(self.style.width_at(p.pressure) * 0.5);
        }
        r.expand(max_half + crate::line_style::decor_margin(&self.style))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_respects_sensitivity() {
        let mut s = StrokeStyle {
            width: 4.0,
            pressure_sensitivity: 0.0,
            ..Default::default()
        };
        assert!((s.width_at(0.1) - 4.0).abs() < 1e-6);
        s.pressure_sensitivity = 1.0;
        assert!((s.width_at(1.0) - 4.0).abs() < 1e-6);
        assert!((s.width_at(0.5) - 2.0).abs() < 1e-6);
        // Mindestbreite greift bei sehr leichtem Druck.
        assert!((s.width_at(0.0) - 4.0 * StrokeStyle::MIN_WIDTH_FACTOR).abs() < 1e-6);
        // Werte außerhalb 0..1 werden geklemmt.
        assert!((s.width_at(5.0) - 4.0).abs() < 1e-6);
    }

    #[test]
    fn push_drops_duplicates_and_nan() {
        let mut st = Stroke::new(StrokeStyle::default());
        assert!(st.push(StrokePoint::new(0.0, 0.0, 0.2), 0.1));
        assert!(!st.push(StrokePoint::new(0.01, 0.0, 0.9), 0.1));
        assert!((st.points[0].pressure - 0.9).abs() < 1e-6);
        assert!(!st.push(StrokePoint::new(f32::NAN, 0.0, 0.5), 0.1));
        assert!(st.push(StrokePoint::new(1.0, 0.0, 0.5), 0.1));
        assert_eq!(st.points.len(), 2);
    }

    #[test]
    fn bounds_include_width() {
        let mut st = Stroke::new(StrokeStyle {
            width: 2.0,
            pressure_sensitivity: 0.0,
            ..Default::default()
        });
        st.push(StrokePoint::new(10.0, 10.0, 1.0), 0.0);
        st.push(StrokePoint::new(20.0, 10.0, 1.0), 0.0);
        let b = st.bounds();
        assert_eq!(b.min, Point::new(9.0, 9.0));
        assert_eq!(b.max, Point::new(21.0, 11.0));
    }
}
