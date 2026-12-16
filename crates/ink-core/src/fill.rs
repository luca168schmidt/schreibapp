//! Füllung geschlossener Formen: Fläche, Schraffur oder Kreuzschraffur.
//!
//! Die Füllung hängt optional am Strichstil ([`crate::StrokeStyle::fill`]) und
//! wird – wie Strichart und Enden – aus den gespeicherten Punkten abgeleitet.
//! Tessellierung, PDF-/PNG-Export und Vorschau nutzen dieselbe Geometrie
//! ([`geometry`]). Striche ohne Füllung kosten nichts zusätzlich.

use crate::color::Rgba;
use crate::geom::Point;
use crate::stroke::StrokePoint;
use serde::{Deserialize, Serialize};

/// Art der Füllung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FillPattern {
    /// Keine Füllung (nur in den Stifteinstellungen; Striche speichern dann nichts).
    #[default]
    None,
    Solid,
    Hatch,
    CrossHatch,
}

impl FillPattern {
    pub const ALL: [Self; 4] = [Self::None, Self::Solid, Self::Hatch, Self::CrossHatch];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Keine Füllung",
            Self::Solid => "Fläche",
            Self::Hatch => "Schraffur",
            Self::CrossHatch => "Kreuzschraffur",
        }
    }
}

/// Füllung einer Form (Farbe mit Deckkraft im Alpha).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShapeFill {
    pub color: Rgba,
    pub pattern: FillPattern,
}

/// Höchstzahl der Eckpunkte für die Triangulierung (mehr wird ausgedünnt).
const MAX_POLY: usize = 200;

/// Fertige Füllgeometrie in Seitenkoordinaten.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FillGeometry {
    /// Umriss der Fläche (nur bei [`FillPattern::Solid`]).
    pub polygon: Vec<Point>,
    /// Dreiecke der Fläche (Indizes in `polygon`).
    pub triangles: Vec<[usize; 3]>,
    /// Schraffurlinien als schmale Vierecke.
    pub quads: Vec<[Point; 4]>,
}

impl FillGeometry {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.triangles.is_empty() && self.quads.is_empty()
    }
}

/// `true`, wenn Anfang und Ende so nah beieinander liegen, dass der Strich
/// eine geschlossene Form ist.
#[must_use]
pub fn is_closed(points: &[StrokePoint], width: f32) -> bool {
    if points.len() < 3 {
        return false;
    }
    let (Some(a), Some(b)) = (points.first(), points.last()) else {
        return false;
    };
    let perimeter: f32 = points
        .windows(2)
        .map(|w| w[0].pos().distance(w[1].pos()))
        .sum();
    a.pos().distance(b.pos()) <= (width * 2.0).max(perimeter * 0.05)
}

/// Abstand der Schraffurlinien und ihre Breite zur Strichbreite.
fn hatch_metrics(width: f32) -> (f32, f32) {
    let w = width.max(0.3);
    ((w * 3.0).max(6.0), (w * 0.5).clamp(0.5, 2.0))
}

/// Berechnet die Füllung eines Strichs (leer, wenn nicht geschlossen).
#[must_use]
pub fn geometry(points: &[StrokePoint], fill: &ShapeFill, width: f32) -> FillGeometry {
    let mut out = FillGeometry::default();
    if fill.pattern == FillPattern::None || !is_closed(points, width) {
        return out;
    }
    let mut poly = thin(points);
    if poly.len() >= 2 && poly[0].distance(poly[poly.len() - 1]) < 1e-3 {
        poly.pop();
    }
    if poly.len() < 3 {
        return out;
    }
    let (spacing, line) = hatch_metrics(width);
    match fill.pattern {
        FillPattern::None => {}
        FillPattern::Solid => {
            out.triangles = triangulate(&poly);
            out.polygon = poly;
        }
        FillPattern::Hatch => {
            out.quads = hatch(&poly, spacing, std::f32::consts::FRAC_PI_4, line);
        }
        FillPattern::CrossHatch => {
            out.quads = hatch(&poly, spacing, std::f32::consts::FRAC_PI_4, line);
            out.quads
                .extend(hatch(&poly, spacing, -std::f32::consts::FRAC_PI_4, line));
        }
    }
    out
}

/// Punkte als Vieleck, höchstens [`MAX_POLY`] Ecken.
fn thin(points: &[StrokePoint]) -> Vec<Point> {
    let step = points.len().div_ceil(MAX_POLY).max(1);
    let mut v: Vec<Point> = points.iter().step_by(step).map(StrokePoint::pos).collect();
    if let Some(last) = points.last()
        && v.last().is_some_and(|p| *p != last.pos())
    {
        v.push(last.pos());
    }
    v
}

fn cross(o: Point, a: Point, b: Point) -> f32 {
    (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x)
}

fn signed_area(poly: &[Point]) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f32>()
        * 0.5
}

fn in_triangle(p: Point, a: Point, b: Point, c: Point) -> bool {
    let d1 = cross(a, b, p);
    let d2 = cross(b, c, p);
    let d3 = cross(c, a, p);
    d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0
}

/// Ohrenschneiden (auch für nicht konvexe Umrisse). Sich selbst schneidende
/// Umrisse werden bestmöglich gefüllt; die Schleife endet immer.
#[must_use]
pub fn triangulate(poly: &[Point]) -> Vec<[usize; 3]> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    if n < 3 {
        return out;
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if signed_area(poly) < 0.0 {
        idx.reverse();
    }
    let mut guard = 0;
    while idx.len() > 3 && guard < idx.len() {
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if cross(a, b, c) <= 0.0 {
                continue;
            }
            let blocked = idx
                .iter()
                .any(|&j| j != ia && j != ib && j != ic && in_triangle(poly[j], a, b, c));
            if blocked {
                continue;
            }
            out.push([ia, ib, ic]);
            idx.remove(i);
            cut = true;
            break;
        }
        if cut {
            guard = 0;
        } else {
            // Kein Ohr gefunden (entartet/selbstschneidend): Fächer vom Rest.
            guard += 1;
            let m = idx.len();
            out.push([idx[(m - 1) % m], idx[0], idx[1]]);
            idx.remove(0);
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// Parallele Linien im Winkel `angle`, mit Gerade-Ungerade-Regel auf das
/// Vieleck zugeschnitten.
fn hatch(poly: &[Point], spacing: f32, angle: f32, line: f32) -> Vec<[Point; 4]> {
    let mut out = Vec::new();
    let (dir, nrm) = (
        Point::new(angle.cos(), angle.sin()),
        Point::new(-angle.sin(), angle.cos()),
    );
    let dot = |p: Point, v: Point| p.x * v.x + p.y * v.y;
    let (lo, hi) = poly.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &p| {
        (lo.min(dot(p, nrm)), hi.max(dot(p, nrm)))
    });
    if !(hi - lo).is_finite() || spacing <= 0.0 {
        return out;
    }
    // Linien an festen Vielfachen, damit benachbarte Formen gleich aussehen.
    let mut k = (lo / spacing).ceil();
    let half = line * 0.5;
    let n = poly.len();
    let mut xs: Vec<f32> = Vec::new();
    while k * spacing <= hi && out.len() < 20_000 {
        let c = k * spacing;
        k += 1.0;
        xs.clear();
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let (da, db) = (dot(a, nrm) - c, dot(b, nrm) - c);
            if (da < 0.0) != (db < 0.0) {
                let t = da / (da - db);
                let p = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                xs.push(dot(p, dir));
            }
        }
        xs.sort_by(f32::total_cmp);
        for pair in xs.chunks_exact(2) {
            let (s, e) = (pair[0], pair[1]);
            if e - s < 1e-3 {
                continue;
            }
            let p0 = dir * s + nrm * c;
            let p1 = dir * e + nrm * c;
            out.push([
                p0 - nrm * half,
                p1 - nrm * half,
                p1 + nrm * half,
                p0 + nrm * half,
            ]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(size: f32) -> Vec<StrokePoint> {
        let c = [
            (0.0, 0.0),
            (size, 0.0),
            (size, size),
            (0.0, size),
            (0.0, 0.0),
        ];
        c.iter()
            .map(|&(x, y)| StrokePoint::new(x, y, 0.5))
            .collect()
    }

    fn area_of(g: &FillGeometry) -> f32 {
        g.triangles
            .iter()
            .map(|t| cross(g.polygon[t[0]], g.polygon[t[1]], g.polygon[t[2]]).abs() * 0.5)
            .sum()
    }

    #[test]
    fn solid_square_is_covered_exactly() {
        let fill = ShapeFill {
            color: Rgba::BLACK,
            pattern: FillPattern::Solid,
        };
        let g = geometry(&square(100.0), &fill, 2.0);
        assert_eq!(g.triangles.len(), 2);
        assert!((area_of(&g) - 10_000.0).abs() < 1e-2);
    }

    #[test]
    fn concave_polygon_triangulates_to_its_area() {
        // L-Form (Fläche 3 Einheitsquadrate à 100).
        let l = [
            (0.0, 0.0),
            (20.0, 0.0),
            (20.0, 10.0),
            (10.0, 10.0),
            (10.0, 20.0),
            (0.0, 20.0),
        ];
        let poly: Vec<Point> = l.iter().map(|&(x, y)| Point::new(x, y)).collect();
        let t = triangulate(&poly);
        assert_eq!(t.len(), 4);
        let a: f32 = t
            .iter()
            .map(|t| cross(poly[t[0]], poly[t[1]], poly[t[2]]).abs() * 0.5)
            .sum();
        assert!((a - 300.0).abs() < 1e-3, "{a}");
        // Umgekehrte Reihenfolge ergibt dieselbe Fläche.
        let rev: Vec<Point> = poly.iter().rev().copied().collect();
        assert_eq!(triangulate(&rev).len(), 4);
    }

    #[test]
    fn hatch_lines_stay_inside() {
        let fill = ShapeFill {
            color: Rgba::BLACK,
            pattern: FillPattern::Hatch,
        };
        let g = geometry(&square(60.0), &fill, 1.0);
        assert!(g.triangles.is_empty());
        // Diagonale 85 pt, Abstand 6 pt → etwa 14 Linien.
        assert!((12..=16).contains(&g.quads.len()), "{}", g.quads.len());
        for q in &g.quads {
            for p in q {
                assert!(
                    p.x > -1.0 && p.x < 61.0 && p.y > -1.0 && p.y < 61.0,
                    "{p:?}"
                );
            }
        }
        let cross_fill = ShapeFill {
            pattern: FillPattern::CrossHatch,
            ..fill
        };
        let c = geometry(&square(60.0), &cross_fill, 1.0);
        assert!(c.quads.len().abs_diff(g.quads.len() * 2) <= 2);
    }

    #[test]
    fn open_strokes_get_no_fill() {
        let fill = ShapeFill {
            color: Rgba::BLACK,
            pattern: FillPattern::Solid,
        };
        let open: Vec<StrokePoint> = (0..20)
            .map(|i| StrokePoint::new(i as f32 * 5.0, 0.0, 0.5))
            .collect();
        assert!(geometry(&open, &fill, 2.0).is_empty());
        let none = ShapeFill {
            pattern: FillPattern::None,
            ..fill
        };
        assert!(geometry(&square(50.0), &none, 2.0).is_empty());
    }

    #[test]
    fn huge_polygons_are_thinned() {
        let n = 5000;
        let pts: Vec<StrokePoint> = (0..=n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                StrokePoint::new(100.0 * a.cos(), 100.0 * a.sin(), 0.5)
            })
            .collect();
        let fill = ShapeFill {
            color: Rgba::BLACK,
            pattern: FillPattern::Solid,
        };
        let g = geometry(&pts, &fill, 2.0);
        assert!(g.polygon.len() <= MAX_POLY + 1);
        let a = area_of(&g);
        assert!((a - std::f32::consts::PI * 10_000.0).abs() < 100.0, "{a}");
    }
}
