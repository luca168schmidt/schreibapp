//! Radierer: punktuell (Strich wird geteilt) oder ganzer Strich.
//!
//! Der Radierer ist eine Kreisscheibe in Seitenkoordinaten. Beim
//! punktuellen Radieren wird die Mittellinie des Strichs gegen einen Kreis
//! geschnitten, dessen Radius um die halbe Strichbreite vergrößert ist. So
//! verschwindet genau der Teil, den der Radierer sichtbar berührt. Die
//! Schnittkanten werden interpoliert (Position, Druck), alle anderen Punkte
//! bleiben unverändert.

use crate::geom::{Point, Rect};
use crate::id::ItemId;
use crate::stroke::{Stroke, StrokePoint};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EraserMode {
    /// Nur den berührten Teil löschen, Strich wird geteilt (Standard).
    #[default]
    Partial,
    /// Jeden berührten Strich vollständig löschen.
    WholeStroke,
}

impl EraserMode {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Partial => "Punktuell",
            Self::WholeStroke => "Ganzer Strich",
        }
    }
}

/// Ergebnis des Radierens an einem Strich.
#[derive(Debug, Clone, PartialEq)]
pub enum EraseResult {
    /// Strich wurde nicht berührt.
    Untouched,
    /// Strich wird durch diese Teilstriche ersetzt (leer = vollständig gelöscht).
    Replaced(Vec<Stroke>),
}

/// Teilstücke, die kürzer sind, gelten als Rest an der Schnittkante und entfallen.
const MIN_PIECE_LENGTH: f32 = 0.05;

fn lerp(a: &StrokePoint, b: &StrokePoint, t: f32) -> StrokePoint {
    StrokePoint {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        pressure: a.pressure + (b.pressure - a.pressure) * t,
        tilt_x: if t < 0.5 { a.tilt_x } else { b.tilt_x },
        tilt_y: if t < 0.5 { a.tilt_y } else { b.tilt_y },
        t_ms: if t < 0.5 { a.t_ms } else { b.t_ms },
    }
}

/// Abstand eines Punkts zur Strecke a–b.
#[must_use]
pub fn distance_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let ab = b - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 <= f32::EPSILON {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Parameterintervall `[t0, t1] ⊆ [0, 1]` der Strecke a–b innerhalb des Kreises (c, r).
fn segment_inside_circle(a: Point, b: Point, c: Point, r: f32) -> Option<(f32, f32)> {
    let d = b - a;
    let f = a - c;
    let qa = d.x * d.x + d.y * d.y;
    let qb = 2.0 * (f.x * d.x + f.y * d.y);
    let qc = f.x * f.x + f.y * f.y - r * r;
    if qa <= f32::EPSILON {
        return (qc <= 0.0).then_some((0.0, 1.0));
    }
    let disc = qb * qb - 4.0 * qa * qc;
    if disc < 0.0 {
        return None;
    }
    let s = disc.sqrt();
    let t0 = ((-qb - s) / (2.0 * qa)).max(0.0);
    let t1 = ((-qb + s) / (2.0 * qa)).min(1.0);
    (t0 < t1).then_some((t0, t1))
}

fn piece_length(points: &[StrokePoint]) -> f32 {
    points
        .windows(2)
        .map(|w| w[0].pos().distance(w[1].pos()))
        .sum()
}

/// Berührt der Radierer (c, r) den Strich sichtbar?
#[must_use]
pub fn touches(stroke: &Stroke, c: Point, r: f32) -> bool {
    let bounds = stroke.bounds();
    if !bounds.intersects(&Rect::new(
        Point::new(c.x - r, c.y - r),
        Point::new(c.x + r, c.y + r),
    )) {
        return false;
    }
    let pts = &stroke.points;
    let half = |p: &StrokePoint| stroke.style.width_at(p.pressure) * 0.5;
    match pts.len() {
        0 => false,
        1 => pts[0].pos().distance(c) <= r + half(&pts[0]),
        _ => pts.windows(2).any(|w| {
            let reach = r + half(&w[0]).max(half(&w[1]));
            distance_to_segment(c, w[0].pos(), w[1].pos()) <= reach
        }),
    }
}

/// Radiert mit einer Kreisscheibe (c, r) am Strich.
#[must_use]
pub fn erase(stroke: &Stroke, c: Point, r: f32, mode: EraserMode) -> EraseResult {
    if !touches(stroke, c, r) {
        return EraseResult::Untouched;
    }
    match mode {
        EraserMode::WholeStroke => EraseResult::Replaced(Vec::new()),
        EraserMode::Partial => EraseResult::Replaced(split(stroke, c, r)),
    }
}

/// Entfernt den Teil des Strichs innerhalb des Kreises und liefert die verbleibenden Teilstriche.
fn split(stroke: &Stroke, c: Point, r: f32) -> Vec<Stroke> {
    let pts = &stroke.points;
    if pts.len() < 2 {
        // Ein Punkt (Tupfer) wird bei Berührung ganz entfernt.
        return Vec::new();
    }
    let half = |p: &StrokePoint| stroke.style.width_at(p.pressure) * 0.5;
    let mut pieces: Vec<Vec<StrokePoint>> = Vec::new();
    let mut current: Vec<StrokePoint> = Vec::new();
    let inside_start = pts[0].pos().distance(c) <= r + half(&pts[0]);
    if !inside_start {
        current.push(pts[0]);
    }
    for w in pts.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let reach = r + half(a).max(half(b));
        match segment_inside_circle(a.pos(), b.pos(), c, reach) {
            None => {
                if current.is_empty() {
                    current.push(*a);
                }
                current.push(*b);
            }
            Some((t0, t1)) => {
                if t0 > 0.0 {
                    if current.is_empty() {
                        current.push(*a);
                    }
                    current.push(lerp(a, b, t0));
                }
                if !current.is_empty() {
                    pieces.push(std::mem::take(&mut current));
                }
                if t1 < 1.0 {
                    current.push(lerp(a, b, t1));
                    current.push(*b);
                }
            }
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
        .into_iter()
        .filter(|p| p.len() >= 2 && piece_length(p) >= MIN_PIECE_LENGTH)
        .map(|points| {
            let mut points = points;
            points.dedup_by(|a, b| a.pos().distance(b.pos()) < 1e-6);
            Stroke {
                id: ItemId::new(),
                style: stroke.style.clone(),
                points,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::StrokeStyle;

    /// Waagerechter Strich von x=0 bis x=100 bei y=0, Breite 2 (halbe Breite 1).
    fn line() -> Stroke {
        let mut s = Stroke::new(StrokeStyle {
            width: 2.0,
            pressure_sensitivity: 0.0,
            ..Default::default()
        });
        for i in 0..=10 {
            let mut p = StrokePoint::new(i as f32 * 10.0, 0.0, 0.5);
            p.tilt_x = 20;
            s.push(p, 0.0);
        }
        s
    }

    fn pieces(r: EraseResult) -> Vec<Stroke> {
        match r {
            EraseResult::Replaced(p) => p,
            EraseResult::Untouched => panic!("Strich sollte berührt sein"),
        }
    }

    #[test]
    fn erasing_the_middle_splits_into_two() {
        let s = line();
        let parts = pieces(erase(&s, Point::new(50.0, 0.0), 4.0, EraserMode::Partial));
        assert_eq!(parts.len(), 2);
        // Schnittkanten liegen bei 50 ± (4 + 1).
        let left_end = parts[0].points.last().unwrap();
        let right_start = parts[1].points.first().unwrap();
        assert!((left_end.x - 45.0).abs() < 1e-3, "{}", left_end.x);
        assert!((right_start.x - 55.0).abs() < 1e-3, "{}", right_start.x);
        // Rest unverändert: Anfang, Ende, Stil, Neigung, neue IDs.
        assert_eq!(parts[0].points[0], s.points[0]);
        assert_eq!(parts[1].points.last(), s.points.last());
        assert!(parts.iter().all(|p| p.style == s.style && p.id != s.id));
        assert!(parts.iter().flat_map(|p| &p.points).all(|p| p.tilt_x == 20));
        // Kein verbleibender Punkt liegt im Radierbereich.
        for p in parts.iter().flat_map(|p| &p.points) {
            assert!(p.pos().distance(Point::new(50.0, 0.0)) >= 5.0 - 1e-3);
        }
    }

    #[test]
    fn erasing_an_end_leaves_one_piece() {
        let parts = pieces(erase(
            &line(),
            Point::new(0.0, 0.0),
            4.0,
            EraserMode::Partial,
        ));
        assert_eq!(parts.len(), 1);
        assert!((parts[0].points[0].x - 5.0).abs() < 1e-3);
        assert!((parts[0].points.last().unwrap().x - 100.0).abs() < 1e-6);
    }

    #[test]
    fn covering_everything_removes_the_stroke() {
        let parts = pieces(erase(
            &line(),
            Point::new(50.0, 0.0),
            80.0,
            EraserMode::Partial,
        ));
        assert!(parts.is_empty());
    }

    #[test]
    fn untouched_when_far_away() {
        assert_eq!(
            erase(&line(), Point::new(50.0, 20.0), 4.0, EraserMode::Partial),
            EraseResult::Untouched
        );
        // Berührung zählt inklusive Strichbreite: Abstand 5 = Radius 4 + halbe Breite 1.
        assert_ne!(
            erase(&line(), Point::new(50.0, 4.9), 4.0, EraserMode::Partial),
            EraseResult::Untouched
        );
    }

    #[test]
    fn whole_stroke_mode_removes_everything_on_touch() {
        assert_eq!(
            erase(&line(), Point::new(50.0, 0.0), 1.0, EraserMode::WholeStroke),
            EraseResult::Replaced(Vec::new())
        );
    }

    #[test]
    fn two_cuts_give_three_pieces() {
        let s = line();
        let first = pieces(erase(&s, Point::new(30.0, 0.0), 3.0, EraserMode::Partial));
        let mut all = Vec::new();
        for p in &first {
            match erase(p, Point::new(70.0, 0.0), 3.0, EraserMode::Partial) {
                EraseResult::Untouched => all.push(p.clone()),
                EraseResult::Replaced(mut v) => all.append(&mut v),
            }
        }
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn single_dot_is_removed() {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(5.0, 5.0, 1.0), 0.0);
        assert_eq!(
            erase(&s, Point::new(5.0, 6.0), 2.0, EraserMode::Partial),
            EraseResult::Replaced(Vec::new())
        );
    }

    #[test]
    fn segment_distance() {
        let d = distance_to_segment(
            Point::new(5.0, 3.0),
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
        );
        assert!((d - 3.0).abs() < 1e-6);
        let d = distance_to_segment(
            Point::new(-4.0, 3.0),
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
        );
        assert!((d - 5.0).abs() < 1e-6);
    }
}
