//! Durchstreichen-Löschen: Erkennung einer Kritzel-Geste.
//!
//! Eine Löschgeste ist schnelles Hin-und-her über Geschriebenem. Erkannt wird
//! sie an ihrer Form:
//!
//! 1. Der Pfad wird vereinfacht (Ramer-Douglas-Peucker), damit Zittern keine
//!    Ecken erzeugt.
//! 2. An scharfen Umkehrpunkten (Richtungswechsel nahe 180°) wird der Pfad in
//!    Abschnitte zerlegt.
//! 3. Eine Geste braucht genug Umkehrungen, nahezu gerade Abschnitte, die
//!    jeweils fast entgegengesetzt zum vorherigen verlaufen (der Stift fährt
//!    über dieselbe Stelle zurück), und eine Mindestgröße.
//!
//! Normale Schrift erfüllt das nicht: Bögen („m“, „n“) sind nicht gerade,
//! Zickzack-Buchstaben („v“, „w“) kehren nicht weit genug um, Schleifen
//! („e“, „l“) haben keine scharfen Umkehrpunkte. Zusätzlich löscht die App
//! nur, wenn die Geste tatsächlich vorhandene Striche überdeckt – sonst bleibt
//! sie als normaler Strich stehen.

use crate::geom::{Point, Rect};
use crate::stroke::Stroke;

/// Parameter, die sich aus der Empfindlichkeit (`0..=1`) ergeben.
#[derive(Debug, Clone, Copy)]
struct Thresholds {
    min_reversals: usize,
    min_turn_deg: f32,
    min_straightness: f32,
    min_antiparallel_ratio: f32,
}

impl Thresholds {
    fn from_sensitivity(s: f32) -> Self {
        let s = s.clamp(0.0, 1.0);
        Self {
            // 0 % → 7 Umkehrungen nötig, 100 % → 3.
            min_reversals: (7.0 - 4.0 * s).round() as usize,
            // 0 % → 160°, 100 % → 140°.
            min_turn_deg: 160.0 - 20.0 * s,
            min_straightness: 0.85 - 0.1 * s,
            min_antiparallel_ratio: 0.8 - 0.15 * s,
        }
    }
}

/// Mindestlänge eines Abschnitts zwischen zwei Umkehrpunkten in Punkt.
const MIN_PASS_LENGTH: f32 = 4.0;

fn rdp(points: &[Point], eps: f32) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut max_d = 0.0;
        let mut idx = a;
        for i in a + 1..b {
            let d = crate::eraser::distance_to_segment(points[i], points[a], points[b]);
            if d > max_d {
                max_d = d;
                idx = i;
            }
        }
        if max_d > eps && idx > a {
            keep[idx] = true;
            stack.push((a, idx));
            stack.push((idx, b));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

fn turn_angle_deg(a: Point, b: Point, c: Point) -> f32 {
    let (Some(u), Some(v)) = ((b - a).normalized(), (c - b).normalized()) else {
        return 0.0;
    };
    let dot = (u.x * v.x + u.y * v.y).clamp(-1.0, 1.0);
    dot.acos().to_degrees()
}

fn path_length(points: &[Point]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Ist der Pfad eine Kritzel-Löschgeste? `sensitivity` in `0..=1`.
#[must_use]
pub fn is_scribble(points: &[Point], sensitivity: f32) -> bool {
    let th = Thresholds::from_sensitivity(sensitivity);
    if points.len() < 6 {
        return false;
    }
    let mut bounds = Rect::EMPTY;
    for p in points {
        bounds.include_point(*p);
    }
    let diag = bounds.width().hypot(bounds.height());
    if diag < MIN_PASS_LENGTH {
        return false;
    }
    // Toleranz an der kürzeren Seite ausrichten: Eine lange Geste über eine
    // ganze Zeile darf ihre Zacken bei der Vereinfachung nicht verlieren.
    let short_side = bounds.width().min(bounds.height()).max(diag * 0.02);
    let simplified = rdp(points, (0.04 * short_side).clamp(0.3, 2.0));

    // In Abschnitte zwischen scharfen Umkehrpunkten zerlegen.
    let mut passes: Vec<&[Point]> = Vec::new();
    let mut start = 0;
    for i in 1..simplified.len().saturating_sub(1) {
        if turn_angle_deg(simplified[i - 1], simplified[i], simplified[i + 1]) >= th.min_turn_deg {
            passes.push(&simplified[start..=i]);
            start = i;
        }
    }
    passes.push(&simplified[start..]);
    let reversals = passes.len() - 1;
    if reversals < th.min_reversals {
        return false;
    }

    // Abschnitte müssen lang genug und nahezu gerade sein.
    let mut dirs = Vec::with_capacity(passes.len());
    for pass in &passes {
        let (Some(first), Some(last)) = (pass.first(), pass.last()) else {
            return false;
        };
        let len = path_length(pass);
        let chord = first.distance(*last);
        if len < MIN_PASS_LENGTH {
            continue;
        }
        if chord / len < th.min_straightness {
            return false;
        }
        if let Some(d) = (*last - *first).normalized() {
            dirs.push(d);
        }
    }
    if dirs.len() < th.min_reversals {
        return false;
    }

    // Aufeinanderfolgende Abschnitte laufen fast entgegengesetzt (Stift fährt zurück).
    let antiparallel = dirs
        .windows(2)
        .filter(|w| w[0].x * w[1].x + w[0].y * w[1].y <= -0.85)
        .count();
    antiparallel as f32 / (dirs.len() - 1) as f32 >= th.min_antiparallel_ratio
}

/// Welche Striche überdeckt die Geste? Ein Strich gilt als überdeckt, wenn
/// mindestens `min_coverage` seiner Länge im (leicht vergrößerten) Bereich der Geste liegt.
///
/// Gewichtet nach Länge, nicht nach Punktzahl (wie beim Lasso): Linien aus
/// Formen, Vorlagen oder vom Lineal haben nur zwei Punkte. Lag ein Endpunkt
/// außerhalb, zählte nur die Hälfte der Punkte – und eine Linie mit dichten
/// Punkten an einem Ende wurde je nach Abtastung über- oder unterschätzt.
#[must_use]
pub fn covered_strokes<'a>(
    gesture: &[Point],
    strokes: impl IntoIterator<Item = &'a Stroke>,
    min_coverage: f32,
) -> Vec<&'a Stroke> {
    let mut area = Rect::EMPTY;
    for p in gesture {
        area.include_point(*p);
    }
    let area = area.expand(1.5);
    strokes
        .into_iter()
        .filter(|s| {
            if s.points.is_empty() || !s.bounds().intersects(&area) {
                return false;
            }
            share_inside(s, &area) >= min_coverage
        })
        .collect()
}

/// Längste Teilstrecke beim Messen des überdeckten Anteils (Punkt).
const COVERAGE_SAMPLE: f32 = 2.0;

/// Anteil der Strichlänge innerhalb von `area` (0…1).
fn share_inside(s: &Stroke, area: &Rect) -> f32 {
    let mut total = 0.0_f32;
    let mut inside = 0.0_f32;
    for w in s.points.windows(2) {
        let (a, b) = (w[0].pos(), w[1].pos());
        let len = a.distance(b);
        if !len.is_finite() || len <= f32::EPSILON {
            continue;
        }
        let n = (len / COVERAGE_SAMPLE).ceil().clamp(1.0, 256.0);
        let piece = len / n;
        for k in 0..n as u32 {
            let t = (k as f32 + 0.5) / n;
            if area.contains(a + (b - a) * t) {
                inside += piece;
            }
            total += piece;
        }
    }
    if total <= f32::EPSILON {
        // Punkt oder Strich ohne Ausdehnung.
        return s
            .points
            .first()
            .map_or(0.0, |p| if area.contains(p.pos()) { 1.0 } else { 0.0 });
    }
    inside / total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{StrokePoint, StrokeStyle};

    const SENS: f32 = 0.5;

    /// Dichtes Abtasten einer Polylinie (wie echte Stiftdaten) mit leichtem Zittern.
    fn sample(corners: &[(f32, f32)], step: f32) -> Vec<Point> {
        let mut out = Vec::new();
        let mut k = 0u32;
        for w in corners.windows(2) {
            let (a, b) = (Point::new(w[0].0, w[0].1), Point::new(w[1].0, w[1].1));
            let n = (a.distance(b) / step).ceil().max(1.0) as usize;
            for i in 0..n {
                k = k.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let jitter = ((k >> 16) % 100) as f32 / 100.0 * 0.3 - 0.15;
                let t = i as f32 / n as f32;
                out.push(Point::new(
                    a.x + (b.x - a.x) * t + jitter,
                    a.y + (b.y - a.y) * t - jitter,
                ));
            }
        }
        if let Some(last) = corners.last() {
            out.push(Point::new(last.0, last.1));
        }
        out
    }

    fn curve(f: impl Fn(f32) -> (f32, f32), steps: usize) -> Vec<Point> {
        (0..=steps)
            .map(|i| f(i as f32 / steps as f32))
            .map(|(x, y)| Point::new(x, y))
            .collect()
    }

    #[test]
    fn vertical_zigzag_over_a_word_is_detected() {
        // Senkrechtes Hin und Her, das langsam nach rechts wandert.
        let corners: Vec<_> = (0..12)
            .map(|i| (i as f32 * 3.0, if i % 2 == 0 { 0.0 } else { 20.0 }))
            .collect();
        assert!(is_scribble(&sample(&corners, 0.7), SENS));
    }

    #[test]
    fn long_scribble_across_a_line_of_text_is_detected() {
        // 60 Zacken über 180 pt Breite, 16 pt hoch (wie quer über eine Textzeile).
        let corners: Vec<_> = (0..60)
            .map(|i| (i as f32 * 3.0, if i % 2 == 0 { 0.0 } else { 16.0 }))
            .collect();
        assert!(is_scribble(&sample(&corners, 0.7), SENS));
    }

    #[test]
    fn horizontal_back_and_forth_is_detected() {
        let corners: Vec<_> = (0..10)
            .map(|i| (if i % 2 == 0 { 0.0 } else { 60.0 }, i as f32 * 1.5))
            .collect();
        assert!(is_scribble(&sample(&corners, 0.7), SENS));
    }

    #[test]
    fn straight_line_and_check_mark_are_not_scribbles() {
        assert!(!is_scribble(
            &sample(&[(0.0, 0.0), (100.0, 5.0)], 0.7),
            SENS
        ));
        assert!(!is_scribble(
            &sample(&[(0.0, 10.0), (5.0, 20.0), (20.0, 0.0)], 0.7),
            SENS
        ));
    }

    fn assert_handwriting_not_scribble(sens: f32) {
        // „mmmm“: Bögen, etwa so breit wie hoch.
        let m = curve(
            |t| {
                let x = t * 80.0;
                let phase = (x / 10.0) * std::f32::consts::PI;
                (x, 12.0 - phase.sin().abs() * 12.0)
            },
            400,
        );
        assert!(!is_scribble(&m, sens), "m");
        // Wellenlinie.
        let wave = curve(|t| (t * 100.0, (t * 30.0).sin() * 6.0), 300);
        assert!(!is_scribble(&wave, sens), "Welle");
        // „vvvvvv“ mit normaler Öffnung (~60° Spitze).
        let corners: Vec<_> = (0..13)
            .map(|i| (i as f32 * 6.0, if i % 2 == 0 { 0.0 } else { 10.0 }))
            .collect();
        assert!(!is_scribble(&sample(&corners, 0.5), sens), "v");
        // Schleifen „llll“ / „eeee“.
        let loops = curve(
            |t| {
                let a = t * std::f32::consts::TAU * 5.0;
                (t * 60.0 + a.cos() * 5.0, a.sin() * 8.0)
            },
            500,
        );
        assert!(!is_scribble(&loops, sens), "Schleifen");
        // Kreis.
        let circle = curve(
            |t| {
                (
                    (t * std::f32::consts::TAU).cos() * 20.0,
                    (t * std::f32::consts::TAU).sin() * 20.0,
                )
            },
            200,
        );
        assert!(!is_scribble(&circle, sens), "Kreis");
        // Unterstreichung mit einmaligem Zurück (z. B. doppelt unterstreichen).
        assert!(
            !is_scribble(&sample(&[(0.0, 0.0), (80.0, 0.0), (0.0, 3.0)], 0.7), sens),
            "unterstreichen"
        );
    }

    #[test]
    fn handwriting_shapes_are_not_scribbles() {
        // Auch bei maximaler Empfindlichkeit darf normale Schrift nicht löschen.
        for sens in [0.0, 0.5, 1.0] {
            assert_handwriting_not_scribble(sens);
        }
    }

    #[test]
    fn tiny_jitter_is_not_a_scribble() {
        let corners: Vec<_> = (0..12)
            .map(|i| (i as f32 * 0.1, if i % 2 == 0 { 0.0 } else { 1.0 }))
            .collect();
        assert!(!is_scribble(&sample(&corners, 0.05), 1.0));
    }

    #[test]
    fn sensitivity_changes_required_reversals() {
        // 4 Umkehrungen: bei hoher Empfindlichkeit eine Geste, bei niedriger nicht.
        let corners: Vec<_> = (0..6)
            .map(|i| (i as f32 * 2.0, if i % 2 == 0 { 0.0 } else { 25.0 }))
            .collect();
        let pts = sample(&corners, 0.7);
        assert!(is_scribble(&pts, 1.0));
        assert!(!is_scribble(&pts, 0.0));
    }

    #[test]
    fn coverage_selects_only_strokes_under_the_gesture() {
        let mk = |x0: f32| {
            let mut s = Stroke::new(StrokeStyle::default());
            for i in 0..10 {
                s.push(StrokePoint::new(x0 + i as f32 * 2.0, 10.0, 1.0), 0.0);
            }
            s
        };
        let under = mk(0.0);
        let partly = mk(25.0); // nur zum kleinen Teil unter der Geste
        let away = mk(200.0);
        let corners: Vec<_> = (0..10)
            .map(|i| (i as f32 * 3.0, if i % 2 == 0 { 0.0 } else { 20.0 }))
            .collect();
        let gesture = sample(&corners, 0.7);
        let hit = covered_strokes(&gesture, [&under, &partly, &away], 0.5);
        assert_eq!(hit.len(), 1);
        assert_eq!(hit[0].id, under.id);
    }

    #[test]
    fn two_point_line_counts_by_length() {
        // Gerade Linie (z. B. vom Lineal) mit nur zwei Punkten: zu 80 % unter der
        // Geste, ein Endpunkt liegt aber außerhalb. Früher: 1 von 2 Punkten = 50 %
        // bei einer Schwelle von 0,6 → nicht gelöscht.
        let mut line = Stroke::new(StrokeStyle::default());
        line.push(StrokePoint::new(0.0, 10.0, 1.0), 0.0);
        line.push(StrokePoint::new(100.0, 10.0, 1.0), 0.0);
        let corners: Vec<_> = (0..20)
            .map(|i| (i as f32 * 80.0 / 19.0, if i % 2 == 0 { 0.0 } else { 20.0 }))
            .collect();
        let gesture = sample(&corners, 0.7);
        assert_eq!(covered_strokes(&gesture, [&line], 0.6).len(), 1);

        // Umgekehrt: dicht abgetastetes Ende unter der Geste, langer Rest daneben.
        let mut hook = Stroke::new(StrokeStyle::default());
        for i in 0..20 {
            hook.push(StrokePoint::new(i as f32 * 0.5, 10.0, 1.0), 0.0);
        }
        hook.push(StrokePoint::new(300.0, 10.0, 1.0), 0.0);
        assert!(covered_strokes(&gesture, [&hook], 0.5).is_empty());
    }
}
