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
}
