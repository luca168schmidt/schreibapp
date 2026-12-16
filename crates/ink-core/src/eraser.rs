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

/// Welche Striche der Radierer erfasst (selektiver Radierer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EraserFilter {
    /// Alle Striche.
    #[default]
    All,
    /// Nur Schrift (Füller, Kugelschreiber, Bleistift) – Textmarker bleibt.
    Ink,
    /// Nur Textmarker – Schrift bleibt.
    Highlighter,
}

impl EraserFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Ink, Self::Highlighter];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "Alles",
            Self::Ink => "Nur Schrift",
            Self::Highlighter => "Nur Textmarker",
        }
    }

    /// Wird dieser Strich radiert?
    #[must_use]
    pub fn accepts(self, stroke: &Stroke) -> bool {
        let hl = stroke.style.pen == crate::stroke::PenKind::Highlighter;
        match self {
            Self::All => true,
            Self::Ink => !hl,
            Self::Highlighter => hl,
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

/// Kapsel: alle Punkte mit Abstand ≤ `r` zur Strecke `p`–`q`.
/// Ein Radierer-Ereignis überstreicht genau diese Fläche (Kreis von `p` nach `q`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capsule {
    pub p: Point,
    pub q: Point,
    pub r: f32,
}

impl Capsule {
    /// Kreisscheibe als entartete Kapsel.
    #[must_use]
    pub const fn circle(c: Point, r: f32) -> Self {
        Self { p: c, q: c, r }
    }

    #[must_use]
    pub const fn new(p: Point, q: Point, r: f32) -> Self {
        Self { p, q, r }
    }

    /// Umgebendes Rechteck.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        Rect::new(
            Point::new(self.p.x.min(self.q.x), self.p.y.min(self.q.y)),
            Point::new(self.p.x.max(self.q.x), self.p.y.max(self.q.y)),
        )
        .expand(self.r)
    }

    fn is_circle(&self) -> bool {
        self.p.distance(self.q) <= f32::EPSILON
    }

    /// Abstand der Strecke a–b zur Mittellinie der Kapsel.
    #[must_use]
    pub fn segment_distance(&self, a: Point, b: Point) -> f32 {
        if self.is_circle() {
            return distance_to_segment(self.p, a, b);
        }
        segment_segment_distance(a, b, self.p, self.q)
    }

    /// Parameterintervall `[t0, t1] ⊆ [0, 1]` der Strecke a–b innerhalb der
    /// Kapsel, deren Radius um `extra` vergrößert ist.
    ///
    /// Die Kapsel ist konvex, ihr Schnitt mit der Strecke also ein einziges
    /// Intervall: die Vereinigung der Intervalle der beiden Endkreise und des
    /// Rechtecks dazwischen.
    fn segment_inside(&self, a: Point, b: Point, extra: f32) -> Option<(f32, f32)> {
        let r = self.r + extra;
        let mut acc: Option<(f32, f32)> = segment_inside_circle(a, b, self.p, r);
        if !self.is_circle() {
            for iv in [
                segment_inside_circle(a, b, self.q, r),
                segment_inside_strip(a, b, self.p, self.q, r),
            ]
            .into_iter()
            .flatten()
            {
                acc = Some(match acc {
                    None => iv,
                    Some((s, e)) => (s.min(iv.0), e.max(iv.1)),
                });
            }
        }
        acc
    }
}

/// Kürzester Abstand zweier Strecken a–b und c–d.
#[must_use]
pub fn segment_segment_distance(a: Point, b: Point, c: Point, d: Point) -> f32 {
    let cross = |u: Point, v: Point| u.x * v.y - u.y * v.x;
    let (r, s) = (b - a, d - c);
    let denom = cross(r, s);
    if denom.abs() > f32::EPSILON {
        let t = cross(c - a, s) / denom;
        let u = cross(c - a, r) / denom;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
            return 0.0;
        }
    }
    distance_to_segment(a, c, d)
        .min(distance_to_segment(b, c, d))
        .min(distance_to_segment(c, a, b))
        .min(distance_to_segment(d, a, b))
}

/// Teil der Strecke a–b im Rechteck um p–q (Länge |pq|, halbe Breite r).
fn segment_inside_strip(a: Point, b: Point, p: Point, q: Point, r: f32) -> Option<(f32, f32)> {
    let len = p.distance(q);
    let u = (q - p) * (1.0 / len);
    let n = Point::new(-u.y, u.x);
    let dot = |v: Point, w: Point| v.x * w.x + v.y * w.y;
    let d = b - a;
    let mut t0 = 0.0_f32;
    let mut t1 = 1.0_f32;
    // lo ≤ s0 + t·ds ≤ hi für Längs- und Querrichtung.
    for (s0, ds, lo, hi) in [
        (dot(a - p, u), dot(d, u), 0.0, len),
        (dot(a - p, n), dot(d, n), -r, r),
    ] {
        if ds.abs() <= f32::EPSILON {
            if s0 < lo || s0 > hi {
                return None;
            }
            continue;
        }
        let (ta, tb) = ((lo - s0) / ds, (hi - s0) / ds);
        let (ta, tb) = if ta <= tb { (ta, tb) } else { (tb, ta) };
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 >= t1 {
            return None;
        }
    }
    Some((t0, t1))
}

/// Berührt der Radierer (c, r) den Strich sichtbar?
#[must_use]
pub fn touches(stroke: &Stroke, c: Point, r: f32) -> bool {
    touches_capsule(stroke, &stroke.bounds(), Capsule::circle(c, r))
}

/// Berührt die Kapsel den Strich sichtbar? `bounds` ist das (zwischengespeicherte)
/// Rechteck des Strichs inklusive Strichbreite: Erst wird es grob geprüft, dann genau.
#[must_use]
pub fn touches_capsule(stroke: &Stroke, bounds: &Rect, cap: Capsule) -> bool {
    if !bounds.intersects(&cap.bounds()) {
        return false;
    }
    let pts = &stroke.points;
    let half = |p: &StrokePoint| stroke.style.width_at(p.pressure) * 0.5;
    match pts.len() {
        0 => false,
        1 => cap.segment_distance(pts[0].pos(), pts[0].pos()) <= cap.r + half(&pts[0]),
        _ => pts.windows(2).any(|w| {
            let reach = cap.r + half(&w[0]).max(half(&w[1]));
            cap.segment_distance(w[0].pos(), w[1].pos()) <= reach
        }),
    }
}

/// Radiert mit einer Kreisscheibe (c, r) am Strich.
#[must_use]
pub fn erase(stroke: &Stroke, c: Point, r: f32, mode: EraserMode) -> EraseResult {
    erase_capsule(stroke, &stroke.bounds(), Capsule::circle(c, r), mode)
}

/// Radiert mit der Kapsel am Strich (`bounds` wie bei [`touches_capsule`]).
#[must_use]
pub fn erase_capsule(
    stroke: &Stroke,
    bounds: &Rect,
    cap: Capsule,
    mode: EraserMode,
) -> EraseResult {
    if !touches_capsule(stroke, bounds, cap) {
        return EraseResult::Untouched;
    }
    match mode {
        EraserMode::WholeStroke => EraseResult::Replaced(Vec::new()),
        EraserMode::Partial => EraseResult::Replaced(split(stroke, cap)),
    }
}

/// Entfernt den Teil des Strichs innerhalb der Kapsel und liefert die verbleibenden Teilstriche.
fn split(stroke: &Stroke, cap: Capsule) -> Vec<Stroke> {
    let pts = &stroke.points;
    if pts.len() < 2 {
        // Ein Punkt (Tupfer) wird bei Berührung ganz entfernt.
        return Vec::new();
    }
    let half = |p: &StrokePoint| stroke.style.width_at(p.pressure) * 0.5;
    let mut pieces: Vec<Vec<StrokePoint>> = Vec::new();
    let mut current: Vec<StrokePoint> = Vec::new();
    let p0 = pts[0].pos();
    let inside_start = cap.segment_distance(p0, p0) <= cap.r + half(&pts[0]);
    if !inside_start {
        current.push(pts[0]);
    }
    for w in pts.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let extra = half(a).max(half(b));
        match cap.segment_inside(a.pos(), b.pos(), extra) {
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
                extra: stroke.extra.clone(),
                // Teilstücke sind gewöhnliche Striche (Stützpunkte passen nicht mehr).
                curve: None,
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

    #[test]
    fn capsule_cuts_like_the_swept_circle() {
        // Kapsel quer über die Linie von (50,-20) nach (50,20): wie ein Kreis bei (50,0).
        let s = line();
        let cap = Capsule::new(Point::new(50.0, -20.0), Point::new(50.0, 20.0), 4.0);
        let parts = pieces(erase_capsule(&s, &s.bounds(), cap, EraserMode::Partial));
        assert_eq!(parts.len(), 2);
        assert!((parts[0].points.last().unwrap().x - 45.0).abs() < 1e-3);
        assert!((parts[1].points[0].x - 55.0).abs() < 1e-3);
        // Kapsel längs der Linie entfernt den ganzen überstrichenen Bereich.
        let cap = Capsule::new(Point::new(20.0, 0.5), Point::new(60.0, 0.5), 2.0);
        let parts = pieces(erase_capsule(&s, &s.bounds(), cap, EraserMode::Partial));
        assert_eq!(parts.len(), 2);
        assert!((parts[0].points.last().unwrap().x - 17.0).abs() < 0.05);
        assert!((parts[1].points[0].x - 63.0).abs() < 0.05);
        for p in parts.iter().flat_map(|p| &p.points) {
            assert!(p.pos().x <= 17.05 || p.pos().x >= 62.95);
        }
    }

    #[test]
    fn circle_capsule_matches_disc_eraser() {
        let s = line();
        for c in [
            Point::new(50.0, 0.0),
            Point::new(0.0, 2.0),
            Point::new(33.0, -4.5),
        ] {
            let a = erase(&s, c, 4.0, EraserMode::Partial);
            let b = erase_capsule(
                &s,
                &s.bounds(),
                Capsule::circle(c, 4.0),
                EraserMode::Partial,
            );
            let pts = |r: &EraseResult| match r {
                EraseResult::Untouched => None,
                EraseResult::Replaced(v) => {
                    Some(v.iter().map(|s| s.points.clone()).collect::<Vec<_>>())
                }
            };
            assert_eq!(pts(&a), pts(&b));
        }
    }

    #[test]
    fn capsule_misses_far_strokes_and_parallel_lines() {
        let s = line();
        let cap = Capsule::new(Point::new(0.0, 10.0), Point::new(100.0, 10.0), 4.0);
        assert_eq!(
            erase_capsule(&s, &s.bounds(), cap, EraserMode::Partial),
            EraseResult::Untouched
        );
        assert!(
            (segment_segment_distance(
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(5.0, -3.0),
                Point::new(5.0, 3.0)
            ))
            .abs()
                < 1e-6
        );
        assert!(
            (segment_segment_distance(
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(13.0, 4.0),
                Point::new(20.0, 4.0)
            ) - 5.0)
                .abs()
                < 1e-5
        );
    }
}
