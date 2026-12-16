//! Kurven (Splines): ein Strich, der durch wenige Stützpunkte festgelegt ist
//! und nachträglich über diese Punkte angepasst werden kann.
//!
//! Die Stützpunkte stehen optional im Strich ([`crate::Stroke::curve`]); die
//! gespeicherten Punkte sind die daraus abgetastete Kurve, sodass Darstellung,
//! Export und Radieren ohne Sonderfall funktionieren. Kurvenform: zentripetale
//! Catmull-Rom-Spline (läuft durch alle Stützpunkte, ohne Schleifen an engen
//! Stellen). Liegen erster und letzter Stützpunkt aufeinander, ist die Kurve
//! geschlossen.

use crate::geom::Point;
use crate::stroke::{Stroke, StrokePoint};

/// Höchstzahl der Stützpunkte beim Umwandeln eines Strichs.
pub const MAX_CONTROLS: usize = 24;

/// Abstand der abgetasteten Punkte in Punkt.
const STEP: f32 = 1.5;

/// Ramer-Douglas-Peucker: wichtigste Punkte mit höchstens `tol` Abweichung.
fn rdp(pts: &[Point], tol: f32, out: &mut Vec<Point>) {
    let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else {
        return;
    };
    let mut worst = (0.0, 0);
    let ab = b - a;
    let len = ab.length();
    for (i, &p) in pts
        .iter()
        .enumerate()
        .skip(1)
        .take(pts.len().saturating_sub(2))
    {
        let d = if len > 1e-6 {
            ((p.x - a.x) * ab.y - (p.y - a.y) * ab.x).abs() / len
        } else {
            p.distance(a)
        };
        if d > worst.0 {
            worst = (d, i);
        }
    }
    if worst.0 > tol {
        rdp(&pts[..=worst.1], tol, out);
        out.pop();
        rdp(&pts[worst.1..], tol, out);
    } else {
        out.push(a);
        out.push(b);
    }
}

/// Stützpunkte für einen freihand gezeichneten Strich.
#[must_use]
pub fn controls_from(points: &[Point], tol: f32) -> Vec<Point> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut tol = tol.max(0.1);
    loop {
        let mut out = Vec::new();
        rdp(points, tol, &mut out);
        out.dedup_by(|a, b| a.distance(*b) < 1e-3);
        if out.len() <= MAX_CONTROLS {
            // Fast geschlossen: exakt schließen.
            let n = out.len();
            if n >= 4 {
                let span = out.iter().fold(0.0f32, |m, p| m.max(p.distance(out[0])));
                if out[0].distance(out[n - 1]) < (span * 0.08).max(tol * 2.0) {
                    out[n - 1] = out[0];
                }
            }
            return out;
        }
        tol *= 1.5;
    }
}

fn catmull(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    // Zentripetale Parametrisierung (alpha = 0,5).
    let knot = |a: Point, b: Point| a.distance(b).sqrt().max(1e-4);
    let t0 = 0.0;
    let t1 = t0 + knot(p0, p1);
    let t2 = t1 + knot(p1, p2);
    let t3 = t2 + knot(p2, p3);
    let t = t1 + (t2 - t1) * t;
    let lerp = |a: Point, b: Point, ta: f32, tb: f32| {
        let w = (t - ta) / (tb - ta);
        a * (1.0 - w) + b * w
    };
    let a1 = lerp(p0, p1, t0, t1);
    let a2 = lerp(p1, p2, t1, t2);
    let a3 = lerp(p2, p3, t2, t3);
    let b1 = lerp(a1, a2, t0, t2);
    let b2 = lerp(a2, a3, t1, t3);
    lerp(b1, b2, t1, t2)
}

/// `true`, wenn die Kurve geschlossen ist.
#[must_use]
pub fn is_closed(ctrl: &[Point]) -> bool {
    ctrl.len() >= 4 && ctrl.first() == ctrl.last()
}

/// Tastet die Kurve ab (Punkte etwa alle [`STEP`]).
#[must_use]
pub fn sample(ctrl: &[Point]) -> Vec<Point> {
    let n = ctrl.len();
    if n < 3 {
        return ctrl.to_vec();
    }
    let closed = is_closed(ctrl);
    let pts = if closed { &ctrl[..n - 1] } else { ctrl };
    let m = pts.len();
    let get = |i: isize| -> Point {
        if closed {
            pts[i.rem_euclid(m as isize) as usize]
        } else if i < 0 {
            // Gespiegelter Hilfspunkt am Anfang bzw. Ende.
            pts[0] * 2.0 - pts[1]
        } else if i as usize >= m {
            pts[m - 1] * 2.0 - pts[m - 2]
        } else {
            pts[i as usize]
        }
    };
    let segs = if closed { m } else { m - 1 };
    let mut out = Vec::new();
    for s in 0..segs {
        let i = s as isize;
        let (p0, p1, p2, p3) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        let k = ((p1.distance(p2) / STEP).ceil() as usize).clamp(1, 400);
        for j in 0..k {
            out.push(catmull(p0, p1, p2, p3, j as f32 / k as f32));
        }
    }
    out.push(if closed { pts[0] } else { pts[m - 1] });
    out
}

/// Macht aus `stroke` eine Kurve durch `ctrl` (Druck: Mittel des Strichs).
pub fn apply(stroke: &mut Stroke, ctrl: Vec<Point>) {
    let n = stroke.points.len().max(1) as f32;
    let pressure = stroke.points.iter().map(|p| p.pressure).sum::<f32>() / n;
    let pressure = if pressure > 0.0 { pressure } else { 0.5 };
    let t_ms = stroke.points.last().map_or(0, |p| p.t_ms);
    stroke.points = sample(&ctrl)
        .into_iter()
        .map(|q| StrokePoint {
            x: q.x,
            y: q.y,
            pressure,
            tilt_x: 0,
            tilt_y: 0,
            t_ms,
        })
        .collect();
    stroke.curve = Some(ctrl);
}

/// Verschiebt Stützpunkt `index` nach `to` (bei geschlossenen Kurven wandert
/// der doppelte Endpunkt mit). Gibt die neue Kurve zurück.
#[must_use]
pub fn move_control(stroke: &Stroke, index: usize, to: Point) -> Option<Stroke> {
    let mut ctrl = stroke.curve.clone()?;
    let closed = is_closed(&ctrl);
    let n = ctrl.len();
    *ctrl.get_mut(index)? = to;
    if closed && (index == 0 || index == n - 1) {
        ctrl[0] = to;
        ctrl[n - 1] = to;
    }
    let mut s = stroke.clone();
    apply(&mut s, ctrl);
    Some(s)
}

/// Anfasser (ohne doppelten Endpunkt geschlossener Kurven).
#[must_use]
pub fn handles(ctrl: &[Point]) -> &[Point] {
    if is_closed(ctrl) {
        &ctrl[..ctrl.len() - 1]
    } else {
        ctrl
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::StrokeStyle;

    fn wave() -> Vec<Point> {
        (0..=200)
            .map(|i| {
                let x = i as f32;
                Point::new(x, (x / 30.0).sin() * 20.0)
            })
            .collect()
    }

    #[test]
    fn curve_passes_through_its_controls_and_follows_the_stroke() {
        let raw = wave();
        let ctrl = controls_from(&raw, 1.5);
        assert!(
            ctrl.len() >= 4 && ctrl.len() <= MAX_CONTROLS,
            "{}",
            ctrl.len()
        );
        let s = sample(&ctrl);
        for c in &ctrl {
            assert!(s.iter().any(|p| p.distance(*c) < 1e-3));
        }
        // Höchstens wenige Punkt Abweichung vom Original.
        for p in raw.iter().step_by(7) {
            let d = s.iter().map(|q| q.distance(*p)).fold(f32::MAX, f32::min);
            assert!(d < 3.0, "{p:?} {d}");
        }
        // Gleichmäßig abgetastet.
        assert!(s.windows(2).all(|w| w[0].distance(w[1]) < 3.0));
    }

    #[test]
    fn moving_a_selection_moves_the_controls_too() {
        use crate::document::Item;
        use crate::geom::Affine;
        let mut s = Stroke::new(StrokeStyle::default());
        s.points = wave()
            .iter()
            .map(|p| StrokePoint::new(p.x, p.y, 0.5))
            .collect();
        apply(&mut s, controls_from(&wave(), 1.5));
        let Item::Stroke(t) =
            Item::Stroke(s.clone()).transformed(&Affine::translate(Point::new(10.0, 5.0)))
        else {
            unreachable!()
        };
        let (a, b) = (s.curve.clone().unwrap(), t.curve.clone().unwrap());
        assert!(
            a.iter()
                .zip(&b)
                .all(|(p, q)| q.distance(*p + Point::new(10.0, 5.0)) < 1e-4)
        );
        // Nach dem Verschieben passt die Kurve weiter zu ihren Punkten.
        let edited = move_control(&t, 1, b[1]).unwrap();
        assert!(edited.points[0].pos().distance(t.points[0].pos()) < 1e-3);
    }

    #[test]
    fn many_wiggles_are_limited() {
        let raw: Vec<Point> = (0..2000)
            .map(|i| Point::new(i as f32, if i % 2 == 0 { 0.0 } else { 5.0 }))
            .collect();
        assert!(controls_from(&raw, 0.5).len() <= MAX_CONTROLS);
    }

    #[test]
    fn closed_loop_stays_closed_when_edited() {
        let raw: Vec<Point> = (0..=100)
            .map(|i| {
                let a = i as f32 / 100.0 * std::f32::consts::TAU;
                Point::new(50.0 * a.cos(), 50.0 * a.sin())
            })
            .collect();
        let ctrl = controls_from(&raw, 1.0);
        assert!(is_closed(&ctrl));
        let mut s = Stroke::new(StrokeStyle::default());
        s.points = raw
            .iter()
            .map(|p| StrokePoint::new(p.x, p.y, 0.6))
            .collect();
        apply(&mut s, ctrl.clone());
        assert_eq!(handles(&ctrl).len(), ctrl.len() - 1);
        let moved = move_control(&s, 0, Point::new(80.0, 0.0)).unwrap();
        let c = moved.curve.as_ref().unwrap();
        assert!(is_closed(c));
        assert_eq!(c[0], Point::new(80.0, 0.0));
        let first = moved.points.first().unwrap().pos();
        let last = moved.points.last().unwrap().pos();
        assert!(first.distance(last) < 1e-3);
        assert!(moved.points.iter().all(|p| (p.pressure - 0.6).abs() < 1e-5));
        assert!(move_control(&moved, 99, Point::new(0.0, 0.0)).is_none());
    }
}
