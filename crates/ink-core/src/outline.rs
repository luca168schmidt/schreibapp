//! Umriss eines Strichs als Vektorformen (für PDF-Export).
//!
//! Dieselbe Geometrie wie bei der Tessellierung: Kreisscheiben an jedem Punkt
//! und Trapeze tangential dazwischen. Alle Formen haben denselben Umlaufsinn,
//! damit sie mit der Nonzero-Füllregel als eine Fläche gefüllt werden
//! (wichtig für halbtransparente Striche: keine doppelt dunklen Überlappungen).

use crate::geom::Point;
use crate::stroke::Stroke;
use crate::tessellate::radius_at;

/// Teilform eines Strich-Umrisses.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Disc {
        center: Point,
        radius: f32,
    },
    /// Viereck, gegen den Uhrzeigersinn (in y-nach-unten-Koordinaten mathematisch negativ;
    /// entscheidend ist nur, dass alle Formen gleich orientiert sind).
    Quad([Point; 4]),
}

/// Vorzeichenbehaftete Fläche (Shoelace) eines Polygons.
#[must_use]
pub fn signed_area(pts: &[Point]) -> f32 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        * 0.5
}

/// Zerlegt einen Strich in Kreisscheiben und Trapeze.
#[must_use]
pub fn stroke_shapes(stroke: &Stroke) -> Vec<Shape> {
    let pts = &stroke.points;
    let mut out = Vec::with_capacity(pts.len() * 2);
    for i in 0..pts.len() {
        let p0 = pts[i].pos();
        let r0 = radius_at(pts, i, &stroke.style);
        out.push(Shape::Disc {
            center: p0,
            radius: r0,
        });
        let Some(next) = pts.get(i + 1) else { continue };
        let p1 = next.pos();
        let r1 = radius_at(pts, i + 1, &stroke.style);
        let d = p1 - p0;
        let len = d.length();
        let Some(dir) = d.normalized() else { continue };
        if len <= (r0 - r1).abs() {
            continue;
        }
        let sin_a = (r0 - r1) / len;
        let cos_a = (1.0 - sin_a * sin_a).max(0.0).sqrt();
        let n = dir.perp();
        let left = n * cos_a + dir * sin_a;
        let right = n * (-cos_a) + dir * sin_a;
        let mut q = [
            p0 + left * r0,
            p1 + left * r1,
            p1 + right * r1,
            p0 + right * r0,
        ];
        if signed_area(&q) < 0.0 {
            q.reverse();
        }
        out.push(Shape::Quad(q));
    }
    out
}

/// Knicke bis zu diesem Winkel werden mit gemeinsamer (gemittelter) Kante
/// verbunden, schärfere bekommen eine Kreisscheibe.
const MITER_MAX_DEG: f32 = 35.0;

fn dot(a: Point, b: Point) -> f32 {
    a.x * b.x + a.y * b.y
}

/// Abstand von `p` zur Strecke `a`–`b` und Lage `t` (0..1) des Fußpunkts.
fn seg_dist(p: Point, a: Point, b: Point) -> (f32, f32) {
    let d = b - a;
    let len2 = dot(d, d);
    let t = if len2 > f32::EPSILON {
        (dot(p - a, d) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.distance(a + d * t), t)
}

/// Douglas-Peucker über Lage und Radius: behaltene Indizes.
fn simplify(pos: &[Point], rad: &[f32], tol: f32) -> Vec<usize> {
    let n = pos.len();
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0, n - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (mut worst, mut at) = (0.0_f32, a);
        for i in a + 1..b {
            let (d, t) = seg_dist(pos[i], pos[a], pos[b]);
            let dr = (rad[i] - (rad[a] + (rad[b] - rad[a]) * t)).abs();
            let e = d.max(dr);
            if e > worst {
                worst = e;
                at = i;
            }
        }
        if worst > tol {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

/// Kompakter Umriss für den PDF-Export: Punkte vereinfacht (Abweichung
/// höchstens `tol`), Vierecke mit gemeinsamer Kante an flachen Knicken
/// (lückenlos und ohne Überlappung) und Kreisscheiben nur an den Enden und an
/// scharfen Knicken. Ergibt dieselbe Fläche wie [`stroke_shapes`] bis auf
/// `tol`, braucht aber nur einen Bruchteil der Pfaddaten.
#[must_use]
pub fn compact_shapes(stroke: &Stroke, tol: f32) -> Vec<Shape> {
    let pts = &stroke.points;
    if pts.is_empty() {
        return Vec::new();
    }
    let rad_all: Vec<f32> = (0..pts.len())
        .map(|i| radius_at(pts, i, &stroke.style))
        .collect();
    // Doppelte Punkte (Länge 0) entfernen, Radius dabei maximal halten.
    let mut pos: Vec<Point> = Vec::with_capacity(pts.len());
    let mut rad: Vec<f32> = Vec::with_capacity(pts.len());
    for (p, &r) in pts.iter().zip(&rad_all) {
        let q = p.pos();
        match (pos.last(), rad.last_mut()) {
            (Some(last), Some(lr)) if last.distance(q) < 1e-3 => *lr = lr.max(r),
            _ => {
                pos.push(q);
                rad.push(r);
            }
        }
    }
    let idx = simplify(&pos, &rad, tol.max(0.0));
    let q: Vec<Point> = idx.iter().map(|&i| pos[i]).collect();
    let r: Vec<f32> = idx.iter().map(|&i| rad[i]).collect();
    let n = q.len();
    let mut out = Vec::with_capacity(n + 2);
    out.push(Shape::Disc {
        center: q[0],
        radius: r[0],
    });
    if n == 1 {
        return out;
    }
    // Richtungen und Normalen der Segmente.
    let dirs: Vec<Point> = (0..n - 1)
        .map(|k| {
            (q[k + 1] - q[k])
                .normalized()
                .unwrap_or(Point::new(1.0, 0.0))
        })
        .collect();
    let cos_max = MITER_MAX_DEG.to_radians().cos();
    // Seitenversatz an Punkt k für Segment `seg` (gemittelt an flachen Knicken).
    let offset = |k: usize, seg: usize| -> Point {
        let own = dirs[seg].perp();
        if k == 0 || k == n - 1 {
            return own * r[k];
        }
        let (a, b) = (dirs[k - 1], dirs[k]);
        if dot(a, b) < cos_max {
            return own * r[k];
        }
        match (a.perp() + b.perp()).normalized() {
            Some(m) => {
                let c = dot(m, own).max(0.5);
                m * (r[k] / c)
            }
            None => own * r[k],
        }
    };
    for k in 0..n - 1 {
        let (o0, o1) = (offset(k, k), offset(k + 1, k));
        let mut quad = [q[k] + o0, q[k + 1] + o1, q[k + 1] - o1, q[k] - o0];
        if signed_area(&quad) < 0.0 {
            quad.reverse();
        }
        out.push(Shape::Quad(quad));
        let j = k + 1;
        if j < n - 1 && dot(dirs[k], dirs[j]) < cos_max {
            out.push(Shape::Disc {
                center: q[j],
                radius: r[j],
            });
        }
    }
    out.push(Shape::Disc {
        center: q[n - 1],
        radius: r[n - 1],
    });
    out
}

/// Wie [`compact_shapes`], aber mit Strichart und Linienenden: jedes
/// Teilstück einzeln, Enden als Kreisscheibe bzw. Vieleck (als Viereck; ein
/// Dreieck bekommt einen Punkt auf der Grundseite).
#[must_use]
pub fn styled_compact_shapes(stroke: &Stroke, tol: f32) -> Vec<Shape> {
    if crate::line_style::is_plain(&stroke.style) {
        return compact_shapes(stroke, tol);
    }
    let styled = crate::line_style::layout(&stroke.points, &stroke.style);
    let mut out = Vec::new();
    let mut part = Stroke::new(stroke.style.clone());
    for run in styled.runs {
        part.points = run;
        out.extend(compact_shapes(&part, tol));
    }
    for d in styled.decor {
        match d {
            crate::line_style::Decor::Disc { center, radius } => {
                out.push(Shape::Disc { center, radius });
            }
            crate::line_style::Decor::Poly(p) => {
                let mut q = match p[..] {
                    [a, b, c] => [a, b, Point::new((b.x + c.x) * 0.5, (b.y + c.y) * 0.5), c],
                    [a, b, c, d] => [a, b, c, d],
                    _ => continue,
                };
                if signed_area(&q) < 0.0 {
                    q.reverse();
                }
                out.push(Shape::Quad(q));
            }
        }
    }
    out
}

/// Kubische Bézier-Annäherung eines Kreises in derselben Orientierung wie die
/// Trapeze (positive Fläche): Startpunkt und vier Segmente `(c1, c2, end)`.
#[must_use]
pub fn circle_beziers(center: Point, r: f32) -> (Point, [[Point; 3]; 4]) {
    // Kontrollpunkt-Abstand für Viertelkreise.
    const K: f32 = 0.552_284_8;
    let c = center;
    let k = r * K;
    let p = |x: f32, y: f32| Point::new(c.x + x, c.y + y);
    // Reihenfolge rechts → unten → links → oben ergibt bei y nach unten eine positive Fläche.
    (
        p(r, 0.0),
        [
            [p(r, k), p(k, r), p(0.0, r)],
            [p(-k, r), p(-r, k), p(-r, 0.0)],
            [p(-r, -k), p(-k, -r), p(0.0, -r)],
            [p(k, -r), p(r, -k), p(r, 0.0)],
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{StrokePoint, StrokeStyle};

    #[test]
    fn shapes_have_consistent_orientation() {
        let mut s = Stroke::new(StrokeStyle::default());
        for (i, (x, y)) in [(0.0, 0.0), (30.0, 5.0), (40.0, 40.0), (10.0, 60.0)]
            .into_iter()
            .enumerate()
        {
            s.push(StrokePoint::new(x, y, 0.3 + 0.2 * i as f32), i as f32);
        }
        let shapes = stroke_shapes(&s);
        assert_eq!(
            shapes
                .iter()
                .filter(|s| matches!(s, Shape::Disc { .. }))
                .count(),
            4
        );
        assert_eq!(
            shapes
                .iter()
                .filter(|s| matches!(s, Shape::Quad(_)))
                .count(),
            3
        );
        for sh in &shapes {
            if let Shape::Quad(q) = sh {
                assert!(signed_area(q) > 0.0);
            }
        }
        // Kreis: Polygon aus Start- und Endpunkten hat dieselbe Orientierung.
        let (start, segs) = circle_beziers(Point::new(5.0, 5.0), 2.0);
        let mut poly = vec![start];
        poly.extend(segs.iter().map(|s| s[2]));
        poly.pop();
        assert!(signed_area(&poly) > 0.0);
    }

    fn covered(shapes: &[Shape], p: Point) -> bool {
        shapes.iter().any(|sh| match *sh {
            Shape::Disc { center, radius } => center.distance(p) <= radius,
            Shape::Quad(q) => {
                // Winding-Zahl (Vierecke dürfen leicht konkav sein).
                let mut w = 0;
                for i in 0..4 {
                    let (a, b) = (q[i], q[(i + 1) % 4]);
                    let cross = (b.x - a.x) * (p.y - a.y) - (p.x - a.x) * (b.y - a.y);
                    if a.y <= p.y && b.y > p.y && cross > 0.0 {
                        w += 1;
                    } else if a.y > p.y && b.y <= p.y && cross < 0.0 {
                        w -= 1;
                    }
                }
                w != 0
            }
        })
    }

    #[test]
    fn compact_outline_matches_full_outline_with_far_fewer_shapes() {
        // Handschrift-ähnlich: Schleifen, Spitzen, wechselnder Druck.
        let mut s = Stroke::new(StrokeStyle::default());
        for i in 0..200 {
            let t = i as f32 * 0.05;
            let x = 20.0 + t * 8.0 + (t * 3.0).sin() * 6.0;
            let y = 50.0 + (t * 4.5).cos() * 10.0 + if i == 100 { 6.0 } else { 0.0 };
            s.push(
                StrokePoint::new(x, y, 0.3 + 0.4 * (t * 2.0).sin().abs()),
                0.0,
            );
        }
        let full = stroke_shapes(&s);
        let tol = 0.15;
        let compact = compact_shapes(&s, tol);
        assert!(
            compact.len() * 3 < full.len(),
            "{} vs {}",
            compact.len(),
            full.len()
        );
        for sh in &compact {
            if let Shape::Quad(q) = sh {
                assert!(signed_area(q) >= 0.0);
            }
        }
        // Raster über das Gebiet: innen sicher gedeckt, außen sicher frei.
        let mut checked = 0;
        for gx in 0..400 {
            for gy in 0..120 {
                let p = Point::new(10.0 + gx as f32 * 0.25, 30.0 + gy as f32 * 0.4);
                let inside_full = covered(&full, p);
                // Abstand zum Rand der vollen Form grob über Nachbarpunkte prüfen.
                let near_edge = [(0.0, 0.3), (0.0, -0.3), (0.3, 0.0), (-0.3, 0.0)]
                    .iter()
                    .any(|&(dx, dy)| covered(&full, Point::new(p.x + dx, p.y + dy)) != inside_full);
                if near_edge {
                    continue;
                }
                checked += 1;
                assert_eq!(covered(&compact, p), inside_full, "bei {p:?}");
            }
        }
        assert!(checked > 10_000);
    }

    #[test]
    fn styled_outline_has_dashes_and_arrow_head() {
        use crate::line_style::{LineDash, LineEnds};
        let mut s = Stroke::new(StrokeStyle {
            dash: LineDash::Dashed,
            ends: LineEnds::Arrow,
            ..StrokeStyle::default()
        });
        for i in 0..=20 {
            s.push(StrokePoint::new(i as f32 * 5.0, 0.0, 0.5), 0.0);
        }
        let shapes = styled_compact_shapes(&s, 0.15);
        let quads: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Quad(q) => Some(q),
                Shape::Disc { .. } => None,
            })
            .collect();
        // Mehrere Striche plus Pfeilspitze, alle positiv orientiert.
        assert!(quads.len() > 4);
        assert!(quads.iter().all(|q| signed_area(&q[..]) >= 0.0));
        assert!(quads.iter().any(|q| q.contains(&Point::new(100.0, 0.0))));
        // Gewöhnliche Striche: unverändert.
        s.style.dash = LineDash::Solid;
        s.style.ends = LineEnds::None;
        assert_eq!(styled_compact_shapes(&s, 0.15), compact_shapes(&s, 0.15));
    }

    #[test]
    fn compact_outline_of_single_point_is_a_dot() {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(5.0, 5.0, 0.5), 0.0);
        assert!(matches!(compact_shapes(&s, 0.15)[..], [Shape::Disc { .. }]));
    }
}
