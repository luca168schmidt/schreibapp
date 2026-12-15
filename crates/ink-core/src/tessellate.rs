//! Zerlegung von Strichen in Dreiecke für die GPU.
//!
//! Ein Strich wird als Kette aus Kreisscheiben (an jedem Punkt, Radius aus
//! dem Druck) und Trapezen (zwischen zwei Punkten, tangential an beide
//! Kreise) dargestellt. Das ergibt runde Kappen und Gelenke ohne Artefakte
//! bei spitzen Winkeln. Überlappungen sind bei deckender Tinte unsichtbar;
//! transparente Stifte (Textmarker) werden später in eine eigene Ebene
//! gerendert.

use crate::geom::Point;
use crate::stroke::{Stroke, StrokePoint, StrokeStyle};

/// Dreiecksnetz mit Positionen in Seitenkoordinaten.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 2]>,
    /// Farbe pro Vertex, sRGB-kodiert (Gamma) und vormultipliziert.
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn clear(&mut self) {
        self.positions.clear();
        self.colors.clear();
        self.indices.clear();
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    fn base(&self) -> u32 {
        // Ein Netz mit mehr als u32::MAX Vertices ist praktisch ausgeschlossen;
        // im Zweifel wird gesättigt, was zu sichtbaren Fehlern statt Absturz führt.
        u32::try_from(self.positions.len()).unwrap_or(u32::MAX)
    }

    fn push_vertex(&mut self, p: Point, color: [f32; 4]) {
        self.positions.push([p.x, p.y]);
        self.colors.push(color);
    }
}

/// Parameter für die Tessellierung.
#[derive(Debug, Clone, Copy)]
pub struct TessOptions {
    /// Maximale Abweichung der Kreisannäherung in Punkt (kleiner = runder).
    pub tolerance: f32,
}

impl Default for TessOptions {
    fn default() -> Self {
        Self { tolerance: 0.05 }
    }
}

fn circle_segments(radius: f32, tol: f32) -> usize {
    if radius <= tol {
        return 6;
    }
    // Sehnenfehler: r * (1 - cos(pi / n)) <= tol
    let n = std::f32::consts::PI / (1.0 - tol / radius).clamp(-1.0, 1.0).acos();
    if n.is_finite() {
        // Begrenzt auf 6..=48; die Umwandlung ist dadurch verlustfrei.
        n.ceil().clamp(6.0, 48.0) as usize
    } else {
        48
    }
}

fn push_disc(mesh: &mut Mesh, c: Point, r: f32, color: [f32; 4], tol: f32) {
    let n = circle_segments(r, tol);
    let center = mesh.base();
    mesh.push_vertex(c, color);
    for i in 0..n {
        let a = (i as f32) / (n as f32) * std::f32::consts::TAU;
        mesh.push_vertex(Point::new(c.x + r * a.cos(), c.y + r * a.sin()), color);
    }
    let n32 = u32::try_from(n).unwrap_or(0);
    for i in 0..n32 {
        mesh.indices.extend_from_slice(&[center, center + 1 + i, center + 1 + (i + 1) % n32]);
    }
}

/// Trapez tangential an die Kreise (p0, r0) und (p1, r1).
fn push_segment(mesh: &mut Mesh, p0: Point, r0: f32, p1: Point, r1: f32, color: [f32; 4]) {
    let d = p1 - p0;
    let len = d.length();
    let Some(dir) = d.normalized() else { return };
    // Wenn ein Kreis den anderen enthält, reicht die Kreisscheibe.
    if len <= (r0 - r1).abs() {
        return;
    }
    // Äußere Tangenten zweier Kreise: Winkel-Korrektur für unterschiedliche Radien.
    let sin_a = (r0 - r1) / len;
    let cos_a = (1.0 - sin_a * sin_a).max(0.0).sqrt();
    let n = dir.perp();
    let left = n * cos_a + dir * sin_a;
    let right = n * (-cos_a) + dir * sin_a;
    let b = mesh.base();
    mesh.push_vertex(p0 + left * r0, color);
    mesh.push_vertex(p0 + right * r0, color);
    mesh.push_vertex(p1 + left * r1, color);
    mesh.push_vertex(p1 + right * r1, color);
    mesh.indices.extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
}

/// Hängt die Dreiecke eines Strichs an `mesh` an.
pub fn tessellate_points(mesh: &mut Mesh, points: &[StrokePoint], style: &StrokeStyle, opts: TessOptions) {
    let color = style.color.to_gamma_premultiplied();
    let radius = |p: &StrokePoint| (style.width_at(p.pressure) * 0.5).max(0.01);
    for (i, p) in points.iter().enumerate() {
        push_disc(mesh, p.pos(), radius(p), color, opts.tolerance);
        if let Some(next) = points.get(i + 1) {
            push_segment(mesh, p.pos(), radius(p), next.pos(), radius(next), color);
        }
    }
}

pub fn tessellate_stroke(mesh: &mut Mesh, stroke: &Stroke, opts: TessOptions) {
    tessellate_points(mesh, &stroke.points, &stroke.style, opts);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;

    fn stroke(points: &[(f32, f32, f32)]) -> Stroke {
        let mut s = Stroke::new(StrokeStyle { width: 2.0, pressure_sensitivity: 1.0, ..Default::default() });
        for &(x, y, p) in points {
            s.push(StrokePoint::new(x, y, p), 0.0);
        }
        s
    }

    #[test]
    fn empty_stroke_gives_empty_mesh() {
        let mut m = Mesh::default();
        tessellate_stroke(&mut m, &stroke(&[]), TessOptions::default());
        assert!(m.is_empty());
    }

    #[test]
    fn single_point_is_a_dot() {
        let mut m = Mesh::default();
        tessellate_stroke(&mut m, &stroke(&[(5.0, 5.0, 1.0)]), TessOptions::default());
        assert!(m.triangle_count() >= 6);
        assert_eq!(m.positions.len(), m.colors.len());
    }

    #[test]
    fn indices_are_in_range_and_mesh_within_bounds() {
        let s = stroke(&[(0.0, 0.0, 0.1), (10.0, 0.0, 1.0), (10.0, 10.0, 0.5), (0.0, 0.0, 0.8)]);
        let mut m = Mesh::default();
        tessellate_stroke(&mut m, &s, TessOptions::default());
        let n = u32::try_from(m.positions.len()).unwrap();
        assert!(m.indices.iter().all(|&i| i < n));
        assert_eq!(m.indices.len() % 3, 0);
        let b: Rect = s.bounds().expand(1e-3);
        for p in &m.positions {
            assert!(b.contains(Point::new(p[0], p[1])), "{p:?} außerhalb von {b:?}");
        }
    }

    #[test]
    fn segment_width_follows_pressure() {
        // Waagerechter Strich von dünn (p=0.25) nach dick (p=1.0).
        let s = stroke(&[(0.0, 0.0, 0.25), (100.0, 0.0, 1.0)]);
        let mut m = Mesh::default();
        tessellate_stroke(&mut m, &s, TessOptions::default());
        let near = |x: f32| {
            m.positions
                .iter()
                .filter(|p| (p[0] - x).abs() < 1.5)
                .map(|p| p[1].abs())
                .fold(0.0_f32, f32::max)
        };
        assert!(near(0.0) < 0.3, "Anfang zu dick: {}", near(0.0));
        assert!((near(100.0) - 1.0).abs() < 0.05, "Ende hat falsche Breite: {}", near(100.0));
    }

    #[test]
    fn circle_segment_count_is_bounded() {
        assert_eq!(circle_segments(0.0, 0.05), 6);
        assert_eq!(circle_segments(10_000.0, 0.05), 48);
        let mid = circle_segments(2.0, 0.05);
        assert!((6..=48).contains(&mid));
    }
}
