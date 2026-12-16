//! Messen auf der Seite: Maßstab (Kalibrierung) und Länge, Fläche, Winkel.
//!
//! Seitenkoordinaten sind Punkt (1/72 Zoll). Ohne Kalibrierung wird in
//! Zentimetern auf dem Papier gemessen.

use crate::document::Document;
use crate::geom::Point;
use crate::history::{Change, Transaction};
use serde::{Deserialize, Serialize};

/// Millimeter je Punkt.
pub const MM_PER_PT: f64 = 25.4 / 72.0;

/// Maßstab einer Seite: wie viele `unit` eine Strecke von einem Punkt in
/// Wirklichkeit misst.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeasureScale {
    /// Einheiten je Punkt.
    pub per_pt: f64,
    /// Name der Einheit (z. B. „m“).
    pub unit: String,
    /// Maßstabszahl, falls als „1 : n“ eingegeben (nur zur Anzeige).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
}

/// Bekannte Längeneinheiten (Name, Millimeter je Einheit).
pub const UNITS: [(&str, f64); 4] = [
    ("mm", 1.0),
    ("cm", 10.0),
    ("m", 1000.0),
    ("km", 1_000_000.0),
];

fn mm_per_unit(unit: &str) -> Option<f64> {
    UNITS.iter().find(|(u, _)| *u == unit).map(|(_, f)| *f)
}

impl Default for MeasureScale {
    /// Zentimeter auf dem Papier.
    fn default() -> Self {
        Self {
            per_pt: MM_PER_PT / 10.0,
            unit: "cm".to_owned(),
            ratio: None,
        }
    }
}

impl MeasureScale {
    /// Maßstab 1 : `n`, Ergebnis in `unit` (eine der [`UNITS`]).
    #[must_use]
    pub fn from_ratio(n: f64, unit: &str) -> Option<Self> {
        let f = mm_per_unit(unit)?;
        (n.is_finite() && n > 0.0).then(|| Self {
            per_pt: MM_PER_PT * n / f,
            unit: unit.to_owned(),
            ratio: Some(n),
        })
    }

    /// Eine Strecke von `len_pt` Punkt misst in Wirklichkeit `value` `unit`
    /// (beliebige Einheit, z. B. „px“ oder „m“).
    #[must_use]
    pub fn from_reference(len_pt: f64, value: f64, unit: &str) -> Option<Self> {
        let unit = unit.trim();
        (len_pt.is_finite()
            && len_pt > f64::EPSILON
            && value.is_finite()
            && value > 0.0
            && !unit.is_empty())
        .then(|| Self {
            per_pt: value / len_pt,
            unit: unit.to_owned(),
            ratio: None,
        })
    }

    /// Kurzbeschreibung, z. B. „1 : 100 (m)“ oder „1 cm = 2,5 m“.
    #[must_use]
    pub fn describe(&self) -> String {
        if let Some(n) = self.ratio {
            return format!("1 : {} ({})", number(n), self.unit);
        }
        let per_cm = self.per_pt * 10.0 / MM_PER_PT;
        format!("1 cm = {} {}", number(per_cm), self.unit)
    }

    #[must_use]
    pub fn length(&self, pt: f64) -> f64 {
        pt * self.per_pt
    }

    #[must_use]
    pub fn area(&self, pt2: f64) -> f64 {
        pt2 * self.per_pt * self.per_pt
    }

    /// Länge mit Einheit, z. B. „12,5 cm“.
    #[must_use]
    pub fn format_length(&self, pt: f64) -> String {
        format!("{} {}", number(self.length(pt)), self.unit)
    }

    /// Fläche mit Einheit, z. B. „3,2 m²“.
    #[must_use]
    pub fn format_area(&self, pt2: f64) -> String {
        format!("{} {}²", number(self.area(pt2)), self.unit)
    }
}

/// Zahl mit drei gültigen Stellen (mindestens ganze Zahl), Komma als Trenner.
#[must_use]
pub fn number(x: f64) -> String {
    if !x.is_finite() {
        return "–".to_owned();
    }
    let a = x.abs();
    let decimals = if a >= 100.0 || a == 0.0 {
        0
    } else if a >= 10.0 {
        1
    } else if a >= 1.0 {
        2
    } else {
        3
    };
    let s = format!("{x:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    };
    let s = s.replace('.', ",");
    if s == "-0" { "0".to_owned() } else { s }
}

/// Setzt den Maßstab der Seite `index`. `None`, wenn unverändert.
#[must_use]
pub fn set_scale(doc: &Document, index: usize, scale: Option<MeasureScale>) -> Option<Transaction> {
    let p = doc.pages.get(index)?;
    (p.scale != scale).then(|| {
        Transaction::new(vec![Change::SetPageScale {
            page: p.id,
            old: p.scale.clone(),
            new: scale,
        }])
    })
}

/// Länge eines Linienzugs in Punkt.
#[must_use]
pub fn polyline_length(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|w| f64::from(w[0].distance(w[1])))
        .sum()
}

/// Fläche eines (geschlossen gedachten) Vielecks in Punkt².
#[must_use]
pub fn polygon_area(points: &[Point]) -> f64 {
    if points.len() < 3 {
        return 0.0;
    }
    let mut s = 0.0f64;
    for (i, a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        s += f64::from(a.x) * f64::from(b.y) - f64::from(b.x) * f64::from(a.y);
    }
    (s * 0.5).abs()
}

/// Schwerpunkt der Eckpunkte (für die Beschriftung einer Fläche).
#[must_use]
pub fn centroid(points: &[Point]) -> Point {
    if points.is_empty() {
        return Point::ZERO;
    }
    let n = points.len() as f32;
    let s = points.iter().fold(Point::ZERO, |acc, p| acc + *p);
    s * (1.0 / n)
}

/// Winkel am Scheitel `vertex` zwischen den Schenkeln zu `a` und `b`, in Grad (0 … 180).
#[must_use]
pub fn angle_deg(a: Point, vertex: Point, b: Point) -> Option<f64> {
    let (ux, uy) = (f64::from(a.x - vertex.x), f64::from(a.y - vertex.y));
    let (vx, vy) = (f64::from(b.x - vertex.x), f64::from(b.y - vertex.y));
    let (lu, lv) = (ux.hypot(uy), vx.hypot(vy));
    if lu < 1e-9 || lv < 1e-9 {
        return None;
    }
    let cross = ux * vy - uy * vx;
    let dot = ux * vx + uy * vy;
    Some(cross.abs().atan2(dot).to_degrees())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt_per_cm() -> f32 {
        72.0 / 2.54
    }

    #[test]
    fn default_measures_paper_centimetres() {
        let s = MeasureScale::default();
        let l = polyline_length(&[Point::new(0.0, 0.0), Point::new(3.0 * pt_per_cm(), 0.0)]);
        assert!((s.length(l) - 3.0).abs() < 1e-5);
        assert_eq!(s.format_length(l), "3 cm");
        assert_eq!(s.describe(), "1 cm = 1 cm");
    }

    #[test]
    fn ratio_and_reference_scales() {
        // 1:100 in m: 1 cm Papier = 1 m.
        let s = MeasureScale::from_ratio(100.0, "m").unwrap();
        assert!((s.length(f64::from(pt_per_cm())) - 1.0).abs() < 1e-6);
        assert_eq!(s.describe(), "1 : 100 (m)");
        assert!(MeasureScale::from_ratio(0.0, "m").is_none());
        assert!(MeasureScale::from_ratio(10.0, "Meile").is_none());
        // Referenz: 50 pt sind 200 px.
        let r = MeasureScale::from_reference(50.0, 200.0, " px ").unwrap();
        assert_eq!(r.unit, "px");
        assert!((r.length(25.0) - 100.0).abs() < 1e-9);
        assert_eq!(r.format_area(1.0), "16 px²");
        assert!(MeasureScale::from_reference(0.0, 1.0, "m").is_none());
        assert!(MeasureScale::from_reference(10.0, 1.0, "  ").is_none());
    }

    #[test]
    fn area_and_angle() {
        let sq = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        assert!((polygon_area(&sq) - 100.0).abs() < 1e-9);
        // Umlaufsinn egal.
        let rev: Vec<Point> = sq.iter().rev().copied().collect();
        assert!((polygon_area(&rev) - 100.0).abs() < 1e-9);
        assert_eq!(polygon_area(&sq[..2]), 0.0);
        assert_eq!(centroid(&sq), Point::new(5.0, 5.0));
        let a = angle_deg(Point::new(10.0, 0.0), Point::ZERO, Point::new(0.0, 10.0)).unwrap();
        assert!((a - 90.0).abs() < 1e-9);
        let a = angle_deg(Point::new(10.0, 0.0), Point::ZERO, Point::new(-10.0, 0.1)).unwrap();
        assert!(a > 179.0 && a <= 180.0);
        assert!(angle_deg(Point::ZERO, Point::ZERO, Point::new(1.0, 0.0)).is_none());
    }

    #[test]
    fn scale_change_is_undoable() {
        let mut doc = Document::new("x");
        let mut h = crate::history::History::default();
        let s = MeasureScale::from_ratio(50.0, "m");
        let tx = set_scale(&doc, 0, s.clone()).unwrap();
        assert!(h.execute(&mut doc, tx).is_ok());
        assert_eq!(doc.pages[0].scale, s);
        assert!(set_scale(&doc, 0, s).is_none());
        assert!(matches!(h.undo(&mut doc), Some(Ok(_))));
        assert_eq!(doc.pages[0].scale, None);
        assert!(set_scale(&doc, 5, None).is_none());
    }

    #[test]
    fn numbers_use_comma_and_significant_digits() {
        assert_eq!(number(12.345), "12,3");
        assert_eq!(number(1.5), "1,5");
        assert_eq!(number(0.1234), "0,123");
        assert_eq!(number(250.4), "250");
        assert_eq!(number(-0.0001), "0");
        assert_eq!(number(f64::NAN), "–");
    }
}
