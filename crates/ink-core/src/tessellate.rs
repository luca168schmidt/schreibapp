//! Zerlegung von Strichen in Dreiecke für die GPU.
//!
//! Ein Strich wird als Kette aus Kreisscheiben (an jedem Punkt, Radius aus
//! dem Druck) und Trapezen (zwischen zwei Punkten, tangential an beide
//! Kreise) dargestellt. Das ergibt runde Kappen und Gelenke ohne Artefakte
//! bei spitzen Winkeln. Überlappungen sind bei deckender Tinte unsichtbar;
//! der Textmarker wird in ein eigenes Netz gelegt und mit Minimum-Blending
//! gezeichnet: So dunkeln Überlappungen nicht nach und die Schrift bleibt
//! sichtbar („hinter der Schrift“). Der Bleistift ist deckend und erhält seine
//! Körnung im Shader (positionsabhängiges Rauschen), ebenfalls ohne Überlappungsartefakte.

use crate::color::Rgba;
use crate::geom::Point;
use crate::line_style::{self, Decor};
use crate::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};

/// Dreiecksnetz mit Positionen in Seitenkoordinaten.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 2]>,
    /// Farbe pro Vertex, sRGB-kodiert (Gamma) und vormultipliziert.
    pub colors: Vec<[f32; 4]>,
    /// Körnung pro Vertex: 0 = deckend, sonst Deckungsdichte des Bleistifts (0..1].
    pub grain: Vec<f32>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn clear(&mut self) {
        self.positions.clear();
        self.colors.clear();
        self.grain.clear();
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

    fn push_vertex(&mut self, p: Point, v: VertexStyle) {
        self.positions.push([p.x, p.y]);
        self.colors.push(v.color);
        self.grain.push(v.grain);
    }

    /// Hängt ein anderes Netz an.
    pub fn append(&mut self, other: &Self) {
        let base = self.base();
        self.positions.extend_from_slice(&other.positions);
        self.colors.extend_from_slice(&other.colors);
        self.grain.extend_from_slice(&other.grain);
        self.indices
            .extend(other.indices.iter().map(|i| i.saturating_add(base)));
    }
}

/// Netze einer Seite, getrennt nach Zeichenart.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LayeredMesh {
    /// Textmarker (Minimum-Blending, unter der Tinte).
    pub highlight: Mesh,
    /// Normale Tinte (Füller, Kugelschreiber, Bleistift).
    pub ink: Mesh,
}

impl LayeredMesh {
    pub fn clear(&mut self) {
        self.highlight.clear();
        self.ink.clear();
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.highlight.is_empty() && self.ink.is_empty()
    }
}

#[derive(Debug, Clone, Copy)]
struct VertexStyle {
    color: [f32; 4],
    grain: f32,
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

fn push_disc(mesh: &mut Mesh, c: Point, r: f32, color: VertexStyle, tol: f32) {
    let n = circle_segments(r, tol);
    let center = mesh.base();
    mesh.push_vertex(c, color);
    for i in 0..n {
        let a = (i as f32) / (n as f32) * std::f32::consts::TAU;
        mesh.push_vertex(Point::new(c.x + r * a.cos(), c.y + r * a.sin()), color);
    }
    let n32 = u32::try_from(n).unwrap_or(0);
    for i in 0..n32 {
        mesh.indices
            .extend_from_slice(&[center, center + 1 + i, center + 1 + (i + 1) % n32]);
    }
}

/// Trapez tangential an die Kreise (p0, r0) und (p1, r1).
fn push_segment(mesh: &mut Mesh, p0: Point, r0: f32, p1: Point, r1: f32, color: VertexStyle) {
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
    mesh.indices
        .extend_from_slice(&[b, b + 1, b + 2, b + 1, b + 3, b + 2]);
}

/// Winkel der Füllerfeder (45°) für die richtungsabhängige Strichbreite.
const NIB_ANGLE: f32 = std::f32::consts::FRAC_PI_4;

/// Deckende Ersatzfarbe für den Textmarker: Die Deckkraft wird gegen Weiß
/// eingerechnet, weil der Textmarker mit Minimum-Blending gezeichnet wird.
#[must_use]
pub fn highlighter_color(c: Rgba) -> [f32; 4] {
    let a = f32::from(c.a) / 255.0;
    let mix = |v: u8| 1.0 - (1.0 - f32::from(v) / 255.0) * a;
    [mix(c.r), mix(c.g), mix(c.b), 1.0]
}

fn opaque(c: Rgba) -> [f32; 4] {
    Rgba::rgb(c.r, c.g, c.b).to_gamma_premultiplied()
}

/// Radius an Punkt `i` inklusive stiftspezifischer Effekte.
pub(crate) fn radius_at(points: &[StrokePoint], i: usize, style: &StrokeStyle) -> f32 {
    let p = &points[i];
    let base = style.width_at(p.pressure) * 0.5;
    let r = match style.pen {
        PenKind::Fountain => {
            // Federwinkel: Querstriche zur Feder sind breiter.
            let prev = points[i.saturating_sub(1)].pos();
            let next = points[(i + 1).min(points.len() - 1)].pos();
            match (next - prev).normalized() {
                Some(d) => base * (0.72 + 0.28 * (d.y.atan2(d.x) - NIB_ANGLE).sin().abs()),
                None => base,
            }
        }
        PenKind::Ballpoint | PenKind::Pencil | PenKind::Highlighter => base,
    };
    r.max(0.01)
}

/// Zerlegt Punkte mit dem gegebenen Stil in Dreiecke und hängt sie an das passende Netz.
pub fn tessellate_points(
    out: &mut LayeredMesh,
    points: &[StrokePoint],
    style: &StrokeStyle,
    opts: TessOptions,
) {
    let (mesh, base_style) = match style.pen {
        PenKind::Highlighter => (
            &mut out.highlight,
            VertexStyle {
                color: highlighter_color(style.color),
                grain: 0.0,
            },
        ),
        PenKind::Pencil => (
            &mut out.ink,
            VertexStyle {
                color: opaque(style.color),
                grain: 1.0,
            },
        ),
        PenKind::Fountain | PenKind::Ballpoint => (
            &mut out.ink,
            VertexStyle {
                color: style.color.to_gamma_premultiplied(),
                grain: 0.0,
            },
        ),
    };
    let vstyle = |p: &StrokePoint| match style.pen {
        // Bleistift: mehr Druck → dichtere Graphitspur.
        PenKind::Pencil => VertexStyle {
            grain: 0.25 + 0.6 * p.pressure.clamp(0.0, 1.0),
            ..base_style
        },
        _ => base_style,
    };
    for i in 0..points.len() {
        let p = &points[i];
        let r = radius_at(points, i, style);
        push_disc(mesh, p.pos(), r, vstyle(p), opts.tolerance);
        if let Some(next) = points.get(i + 1) {
            let r1 = radius_at(points, i + 1, style);
            push_segment(mesh, p.pos(), r, next.pos(), r1, vstyle(p));
        }
    }
}

pub fn tessellate_stroke(out: &mut LayeredMesh, stroke: &Stroke, opts: TessOptions) {
    // Füllung zuerst, damit der Umriss darüber liegt.
    if let Some(fill) = &stroke.style.fill {
        push_fill(out, stroke, fill);
    }
    if line_style::is_plain(&stroke.style) {
        tessellate_points(out, &stroke.points, &stroke.style, opts);
        return;
    }
    let styled = line_style::layout(&stroke.points, &stroke.style);
    for run in &styled.runs {
        tessellate_points(out, run, &stroke.style, opts);
    }
    let mesh = match stroke.style.pen {
        PenKind::Highlighter => &mut out.highlight,
        _ => &mut out.ink,
    };
    let color = VertexStyle {
        color: match stroke.style.pen {
            PenKind::Highlighter => highlighter_color(stroke.style.color),
            PenKind::Pencil => opaque(stroke.style.color),
            PenKind::Fountain | PenKind::Ballpoint => stroke.style.color.to_gamma_premultiplied(),
        },
        grain: 0.0,
    };
    for d in &styled.decor {
        push_decor(mesh, d, color, opts.tolerance);
    }
}

/// Fläche bzw. Schraffur einer geschlossenen Form.
fn push_fill(out: &mut LayeredMesh, stroke: &Stroke, fill: &crate::fill::ShapeFill) {
    let g = crate::fill::geometry(&stroke.points, fill, stroke.style.width);
    if g.is_empty() {
        return;
    }
    let (mesh, color) = match stroke.style.pen {
        PenKind::Highlighter => (&mut out.highlight, highlighter_color(fill.color)),
        _ => (&mut out.ink, fill.color.to_gamma_premultiplied()),
    };
    let color = VertexStyle { color, grain: 0.0 };
    if !g.triangles.is_empty() {
        let b = mesh.base();
        for &p in &g.polygon {
            mesh.push_vertex(p, color);
        }
        for t in &g.triangles {
            let idx = |i: usize| b + u32::try_from(i).unwrap_or(0);
            mesh.indices
                .extend_from_slice(&[idx(t[0]), idx(t[1]), idx(t[2])]);
        }
    }
    for q in &g.quads {
        push_decor(mesh, &Decor::Poly(q.to_vec()), color, 0.05);
    }
}

/// Zusatzform eines Linienendes (Tupfen oder konvexes Vieleck als Fächer).
fn push_decor(mesh: &mut Mesh, d: &Decor, color: VertexStyle, tol: f32) {
    match d {
        Decor::Disc { center, radius } => push_disc(mesh, *center, *radius, color, tol),
        Decor::Poly(pts) => {
            let b = mesh.base();
            for &p in pts {
                mesh.push_vertex(p, color);
            }
            let n = u32::try_from(pts.len()).unwrap_or(0);
            for i in 1..n.saturating_sub(1) {
                mesh.indices.extend_from_slice(&[b, b + i, b + i + 1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;

    fn ink(s: &Stroke) -> Mesh {
        let mut lm = LayeredMesh::default();
        tessellate_stroke(&mut lm, s, TessOptions::default());
        assert!(lm.highlight.is_empty());
        lm.ink
    }

    fn stroke(points: &[(f32, f32, f32)]) -> Stroke {
        let mut s = Stroke::new(StrokeStyle {
            pen: PenKind::Ballpoint,
            width: 2.0,
            pressure_sensitivity: 1.0,
            ..Default::default()
        });
        for &(x, y, p) in points {
            s.push(StrokePoint::new(x, y, p), 0.0);
        }
        s
    }

    #[test]
    fn empty_stroke_gives_empty_mesh() {
        let m = ink(&stroke(&[]));
        assert!(m.is_empty());
    }

    #[test]
    fn single_point_is_a_dot() {
        let m = ink(&stroke(&[(5.0, 5.0, 1.0)]));
        assert!(m.triangle_count() >= 6);
        assert_eq!(m.positions.len(), m.colors.len());
    }

    #[test]
    fn indices_are_in_range_and_mesh_within_bounds() {
        let s = stroke(&[
            (0.0, 0.0, 0.1),
            (10.0, 0.0, 1.0),
            (10.0, 10.0, 0.5),
            (0.0, 0.0, 0.8),
        ]);
        let m = ink(&s);
        let n = u32::try_from(m.positions.len()).unwrap();
        assert!(m.indices.iter().all(|&i| i < n));
        assert_eq!(m.indices.len() % 3, 0);
        let b: Rect = s.bounds().expand(1e-3);
        for p in &m.positions {
            assert!(
                b.contains(Point::new(p[0], p[1])),
                "{p:?} außerhalb von {b:?}"
            );
        }
    }

    #[test]
    fn segment_width_follows_pressure() {
        // Waagerechter Strich von dünn (p=0.25) nach dick (p=1.0).
        let s = stroke(&[(0.0, 0.0, 0.25), (100.0, 0.0, 1.0)]);
        let m = ink(&s);
        let near = |x: f32| {
            m.positions
                .iter()
                .filter(|p| (p[0] - x).abs() < 1.5)
                .map(|p| p[1].abs())
                .fold(0.0_f32, f32::max)
        };
        assert!(near(0.0) < 0.3, "Anfang zu dick: {}", near(0.0));
        assert!(
            (near(100.0) - 1.0).abs() < 0.05,
            "Ende hat falsche Breite: {}",
            near(100.0)
        );
    }

    #[test]
    fn highlighter_goes_to_own_layer_with_opaque_light_color() {
        let mut s = Stroke::new(StrokeStyle::default_for(PenKind::Highlighter));
        s.push(StrokePoint::new(0.0, 0.0, 1.0), 0.0);
        s.push(StrokePoint::new(10.0, 0.0, 1.0), 0.0);
        let mut lm = LayeredMesh::default();
        tessellate_stroke(&mut lm, &s, TessOptions::default());
        assert!(lm.ink.is_empty());
        assert!(!lm.highlight.is_empty());
        let c = lm.highlight.colors[0];
        assert!((c[3] - 1.0).abs() < 1e-6);
        // Halbtransparentes Gelb wird zu hellem, deckendem Gelb.
        assert!(c[0] > 0.99 && c[2] > 0.4 && c[2] < 0.7, "{c:?}");
    }

    #[test]
    fn pencil_grain_follows_pressure() {
        let mut s = Stroke::new(StrokeStyle::default_for(PenKind::Pencil));
        s.push(StrokePoint::new(0.0, 0.0, 0.0), 0.0);
        s.push(StrokePoint::new(10.0, 0.0, 1.0), 0.0);
        let m = ink(&s);
        let min = m.grain.iter().copied().fold(f32::MAX, f32::min);
        let max = m.grain.iter().copied().fold(0.0, f32::max);
        assert!((min - 0.25).abs() < 1e-6 && (max - 0.85).abs() < 1e-6);
        assert_eq!(m.grain.len(), m.positions.len());
    }

    #[test]
    fn fountain_width_depends_on_direction() {
        let make = |dx: f32, dy: f32| {
            let mut s = Stroke::new(StrokeStyle {
                pressure_sensitivity: 0.0,
                ..StrokeStyle::default_for(PenKind::Fountain)
            });
            s.push(StrokePoint::new(0.0, 0.0, 1.0), 0.0);
            s.push(StrokePoint::new(dx, dy, 1.0), 0.0);
            radius_at(&s.points, 0, &s.style)
        };
        // Parallel zur Feder (45°) schmal, quer dazu breit.
        assert!(make(10.0, 10.0) < make(10.0, -10.0));
    }

    #[test]
    fn append_offsets_indices() {
        let a = ink(&stroke(&[(0.0, 0.0, 1.0)]));
        let mut b = a.clone();
        b.append(&a);
        assert_eq!(b.positions.len(), a.positions.len() * 2);
        let n = u32::try_from(b.positions.len()).unwrap();
        assert!(b.indices.iter().all(|&i| i < n));
        assert_eq!(
            b.indices[a.indices.len()],
            a.indices[0] + u32::try_from(a.positions.len()).unwrap()
        );
    }

    #[test]
    fn dashed_stroke_has_gaps_and_arrow_head() {
        use crate::line_style::{LineDash, LineEnds};
        let mut s = stroke(&[(0.0, 0.0, 1.0), (100.0, 0.0, 1.0)]);
        s.style.pressure_sensitivity = 0.0;
        let solid = ink(&s);
        s.style.dash = LineDash::Dashed;
        let dashed = ink(&s);
        // In einer Lücke (11 pt Strich, dann 7 pt Lücke) liegt kein Dreieck.
        let covers = |m: &Mesh, x: f32| {
            m.indices.chunks(3).any(|t| {
                let xs = t.iter().map(|&i| m.positions[i as usize][0]);
                let (lo, hi) = xs.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
                lo <= x && x <= hi
            })
        };
        assert!(covers(&solid, 14.5));
        assert!(!covers(&dashed, 14.5));
        assert!(covers(&dashed, 5.0));
        s.style.dash = LineDash::Solid;
        s.style.ends = LineEnds::Arrow;
        let arrow = ink(&s);
        // Spitze ist breiter als die Linie (Breite 2 → Radius 1).
        let max_y = arrow
            .positions
            .iter()
            .map(|p| p[1].abs())
            .fold(0.0, f32::max);
        assert!(max_y > 3.0, "{max_y}");
        let b = s.bounds();
        for p in &arrow.positions {
            assert!(b.contains(Point::new(p[0], p[1])), "{p:?} außerhalb {b:?}");
        }
    }

    #[test]
    fn filled_square_lies_below_outline() {
        use crate::fill::{FillPattern, ShapeFill};
        let mut s = stroke(&[
            (0.0, 0.0, 1.0),
            (50.0, 0.0, 1.0),
            (50.0, 50.0, 1.0),
            (0.0, 50.0, 1.0),
            (0.0, 0.0, 1.0),
        ]);
        let plain = ink(&s);
        s.style.fill = Some(ShapeFill {
            color: Rgba::with_alpha(255, 0, 0, 80),
            pattern: FillPattern::Solid,
        });
        let filled = ink(&s);
        // Zwei Flächendreiecke vorne, danach der unveränderte Umriss.
        assert_eq!(filled.indices.len(), plain.indices.len() + 6);
        assert_eq!(filled.positions.len(), plain.positions.len() + 4);
        let red = Rgba::with_alpha(255, 0, 0, 80).to_gamma_premultiplied();
        assert_eq!(filled.colors[0], red);
        // Offene Striche bleiben ungefüllt.
        s.points.pop();
        s.points.pop();
        let open = ink(&s);
        assert!(open.colors.iter().all(|c| *c != red));
    }

    #[test]
    fn circle_segment_count_is_bounded() {
        assert_eq!(circle_segments(0.0, 0.05), 6);
        assert_eq!(circle_segments(10_000.0, 0.05), 48);
        let mid = circle_segments(2.0, 0.05);
        assert!((6..=48).contains(&mid));
    }
}
