//! Geometrie und Darstellung der Zeichenhilfen (Lineal, Geodreieck,
//! Winkelmesser, Zirkel). Alle Maße in Punkt (Dokumentkoordinaten).
//!
//! Lokales Koordinatensystem einer Zeichenhilfe: Ursprung `center`,
//! `u` entlang `dir()`, `v` entlang `normal()` (bei Winkel 0 nach oben).

use egui::{Color32, Pos2, Stroke, Vec2};
use ink_core::Point;

pub(super) const PT_PER_CM: f32 = 72.0 / 2.54;
/// Lineal: Länge und Breite.
pub(super) const RULER_LENGTH: f32 = 20.0 * PT_PER_CM;
pub(super) const RULER_WIDTH: f32 = 1.8 * PT_PER_CM;
/// Geodreieck: halbe Länge der langen Kante (= Höhe).
pub(super) const SQUARE_HALF: f32 = 8.0 * PT_PER_CM;
/// Winkelmesser: Radius.
pub(super) const PROTRACTOR_R: f32 = 6.0 * PT_PER_CM;
/// Zirkel: Radius beim Einblenden.
pub(super) const COMPASS_DEFAULT_R: f32 = 3.0 * PT_PER_CM;
/// Zirkel: kleinster/größter Radius.
pub(super) const COMPASS_MIN_R: f32 = 0.2 * PT_PER_CM;
pub(super) const COMPASS_MAX_R: f32 = 40.0 * PT_PER_CM;
/// Länge des Messarms des Winkelmessers (über den Rand hinaus).
const ARM_LEN: f32 = PROTRACTOR_R * 1.3;

/// Art der Zeichenhilfe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum AidKind {
    #[default]
    Ruler,
    SetSquare,
    Protractor,
    Compass,
}

impl AidKind {
    pub(crate) const ALL: [Self; 4] = [
        Self::Ruler,
        Self::SetSquare,
        Self::Protractor,
        Self::Compass,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Ruler => "Lineal",
            Self::SetSquare => "Geodreieck",
            Self::Protractor => "Winkelmesser",
            Self::Compass => "Zirkel",
        }
    }

    pub(crate) const fn hint(self) -> &'static str {
        match self {
            Self::Ruler => "An der Kante zeichnen ergibt gerade Linien",
            Self::SetSquare => {
                "Drehbar mit Winkelskala – an allen drei Kanten zeichnen ergibt gerade Linien"
            }
            Self::Protractor => {
                "Grundlinie auf die erste Linie legen (Knopf dreht), Arm auf die zweite ziehen – \
                 der Winkel steht in der Mitte; am Arm zeichnen ergibt eine Linie in diesem Winkel"
            }
            Self::Compass => {
                "Mitte ziehen zum Verschieben, Griff ziehen für den Radius; \
                 am Kreis zeichnen ergibt Kreis oder Kreisbogen"
            }
        }
    }
}

/// Führung, auf die die Punkte eines Strichs gelegt werden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Guide {
    /// Gerade durch `on` mit Einheitsrichtung `dir`.
    Line { on: Point, dir: Point },
    /// Kreis um `center`.
    Circle { center: Point, radius: f32 },
}

impl Guide {
    /// Punkt `p` auf die Führung legen.
    #[must_use]
    pub(super) fn project(self, p: Point) -> Point {
        match self {
            Self::Line { on, dir } => super::ruler::project(p, on, dir),
            Self::Circle { center, radius } => {
                let v = p - center;
                let len = (v.x * v.x + v.y * v.y).sqrt();
                if len <= f32::EPSILON {
                    center + Point::new(radius, 0.0)
                } else {
                    center + v * (radius / len)
                }
            }
        }
    }

    /// Punkte von `from` (ausschließlich) bis `to` (eingeschlossen, auf die
    /// Führung gelegt); auf Kreisen entlang des Bogens mit höchstens `step`
    /// Abstand, damit schnelle Bewegungen keine Sehnen ergeben.
    #[must_use]
    pub(super) fn path(self, from: Point, to: Point, step: f32) -> Vec<Point> {
        let end = self.project(to);
        let Self::Circle { center, radius } = self else {
            return vec![end];
        };
        let a0 = (from.y - center.y).atan2(from.x - center.x);
        let a1 = (end.y - center.y).atan2(end.x - center.x);
        let mut d = a1 - a0;
        let tau = std::f32::consts::TAU;
        d = (d + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI;
        let n = ((d.abs() * radius) / step.max(0.01))
            .ceil()
            .clamp(1.0, 720.0) as usize;
        let mut out: Vec<Point> = (1..n)
            .map(|i| {
                let a = a0 + d * i as f32 / n as f32;
                center + Point::new(a.cos() * radius, a.sin() * radius)
            })
            .collect();
        out.push(end);
        out
    }
}

/// Lage einer Zeichenhilfe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub center: Pos2,
    pub angle: f32,
}

impl Frame {
    pub(super) fn dir(&self) -> Vec2 {
        Vec2::angled(self.angle)
    }

    pub(super) fn normal(&self) -> Vec2 {
        self.dir().rot90()
    }

    /// Dokumentpunkt aus lokalen Koordinaten.
    pub(super) fn at(&self, u: f32, v: f32) -> Pos2 {
        self.center + self.dir() * u + self.normal() * v
    }

    /// Lokale Koordinaten (entlang, quer) eines Dokumentpunkts.
    pub(super) fn local(&self, p: Pos2) -> (f32, f32) {
        let v = p - self.center;
        (v.dot(self.dir()), v.dot(self.normal()))
    }

    /// Punkt im lokalen Polarwinkel `theta` (0 = entlang `u`, π/2 = entlang `v`).
    pub(super) fn polar(&self, theta: f32, r: f32) -> Pos2 {
        self.at(theta.cos() * r, theta.sin() * r)
    }

    /// Lokaler Polarwinkel eines Dokumentpunkts.
    pub(super) fn theta(&self, p: Pos2) -> f32 {
        let (u, v) = self.local(p);
        v.atan2(u)
    }
}

/// Kanten (Strecken in lokalen Koordinaten), an denen Striche einrasten.
/// `arm` = Winkel des Messarms (nur Winkelmesser).
#[must_use]
pub(super) fn edges(kind: AidKind, arm: f32) -> Vec<((f32, f32), (f32, f32))> {
    match kind {
        AidKind::Ruler => {
            let (l, w) = (RULER_LENGTH * 0.5, RULER_WIDTH * 0.5);
            vec![((-l, -w), (l, -w)), ((-l, w), (l, w))]
        }
        AidKind::SetSquare => {
            let h = SQUARE_HALF;
            vec![
                ((-h, 0.0), (h, 0.0)),
                ((h, 0.0), (0.0, h)),
                ((0.0, h), (-h, 0.0)),
            ]
        }
        AidKind::Protractor => {
            let r = PROTRACTOR_R;
            vec![
                ((-r, 0.0), (r, 0.0)),
                ((0.0, 0.0), (arm.cos() * ARM_LEN, arm.sin() * ARM_LEN)),
            ]
        }
        AidKind::Compass => Vec::new(),
    }
}

/// Abstand von (u, v) zur Strecke a–b und Lage entlang der Strecke
/// (0 = a, Länge = b; außerhalb negativ bzw. größer).
#[must_use]
pub(super) fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> (f32, f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt().max(f32::EPSILON);
    let (tx, ty) = (dx / len, dy / len);
    let (px, py) = (p.0 - a.0, p.1 - a.1);
    let along = px * tx + py * ty;
    let across = (px * ty - py * tx).abs();
    (across, along, len)
}

/// Liegt (u, v) auf dem Körper der Zeichenhilfe (dort wird verschoben)?
#[must_use]
pub(super) fn body_contains(kind: AidKind, u: f32, v: f32) -> bool {
    match kind {
        AidKind::Ruler => u.abs() <= RULER_LENGTH * 0.5 && v.abs() <= RULER_WIDTH * 0.5,
        AidKind::SetSquare => v >= 0.0 && v <= SQUARE_HALF - u.abs(),
        AidKind::Protractor => v >= 0.0 && u * u + v * v <= PROTRACTOR_R * PROTRACTOR_R,
        AidKind::Compass => false,
    }
}

/// Lage des Dreh-Knopfs (lokal).
#[must_use]
pub(super) fn knob(kind: AidKind) -> Option<(f32, f32)> {
    match kind {
        AidKind::Ruler => Some((RULER_LENGTH * 0.5 - RULER_WIDTH * 0.5, 0.0)),
        AidKind::SetSquare => Some((0.0, SQUARE_HALF * 0.74)),
        AidKind::Protractor => Some((-PROTRACTOR_R * 0.72, PROTRACTOR_R * 0.16)),
        AidKind::Compass => None,
    }
}

/// Griff am Ende des Messarms (lokal).
#[must_use]
pub(super) fn arm_handle(arm: f32) -> (f32, f32) {
    (arm.cos() * ARM_LEN, arm.sin() * ARM_LEN)
}

/// Winkel (Bogenmaß) in Grad, auf [0, 360) gebracht.
#[must_use]
pub(super) fn degrees_0_360(a: f32) -> f32 {
    let d = a.to_degrees().rem_euclid(360.0);
    if d >= 359.95 { 0.0 } else { d }
}

/// Zahl mit Komma als Dezimaltrenner.
#[must_use]
pub(super) fn de_num(x: f32, decimals: usize) -> String {
    let s = format!("{x:.decimals$}").replace('.', ",");
    // „-0,0“ vermeiden.
    if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == ',') {
        s[1..].to_owned()
    } else {
        s
    }
}

/// Radius auf ganze Millimeter.
#[must_use]
pub(super) fn snap_radius(r: f32) -> f32 {
    let mm = PT_PER_CM / 10.0;
    ((r / mm).round() * mm).clamp(COMPASS_MIN_R, COMPASS_MAX_R)
}

// ---------------------------------------------------------------- Zeichnen

pub(super) struct Look {
    pub fill: Color32,
    pub border: Stroke,
    pub ink: Color32,
    pub accent: Color32,
}

impl Look {
    pub(super) fn new() -> Self {
        Self {
            fill: Color32::from_rgba_unmultiplied(236, 240, 246, 200),
            border: Stroke::new(1.0, Color32::from_rgb(0x8A, 0x96, 0xA8)),
            ink: Color32::from_rgb(0x44, 0x4E, 0x5E),
            accent: crate::theme::accent(),
        }
    }
}

/// Skala in cm/mm entlang der lokalen u-Achse von `from` bis `to` (lokal, in Punkt),
/// Striche zeigen von der Kante bei `v = edge` nach `inward` (±1).
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_cm_scale(
    painter: &egui::Painter,
    f: &Frame,
    to: &dyn Fn(Pos2) -> Pos2,
    zoom: f32,
    from: f32,
    to_u: f32,
    origin: f32,
    edge: f32,
    inward: f32,
    look: &Look,
) {
    let mm = PT_PER_CM / 10.0;
    let k0 = ((from - origin) / mm).ceil() as i32;
    let k1 = ((to_u - origin) / mm).floor() as i32;
    let stroke = Stroke::new(1.0, look.ink);
    for k in k0..=k1 {
        let u = origin + k as f32 * mm;
        let len = if k % 10 == 0 {
            0.5 * PT_PER_CM
        } else if k % 5 == 0 {
            0.36 * PT_PER_CM
        } else {
            0.22 * PT_PER_CM
        };
        if k % 10 != 0 && zoom * mm < 3.0 {
            continue;
        }
        painter.line_segment(
            [to(f.at(u, edge)), to(f.at(u, edge + len * inward))],
            stroke,
        );
        if k % 10 == 0 && zoom * PT_PER_CM > 25.0 {
            painter.text(
                to(f.at(u, edge + 0.8 * PT_PER_CM * inward)),
                egui::Align2::CENTER_CENTER,
                format!("{}", (k / 10).abs()),
                egui::FontId::proportional((8.0 * zoom).clamp(8.0, 13.0)),
                look.ink,
            );
        }
    }
}

/// Gradskala auf einem Bogen um den Ursprung (0° … 180°), Striche nach innen.
pub(super) fn paint_degree_scale(
    painter: &egui::Painter,
    f: &Frame,
    to: &dyn Fn(Pos2) -> Pos2,
    zoom: f32,
    r: f32,
    look: &Look,
) {
    let stroke = Stroke::new(1.0, look.ink);
    // Platz je Grad auf dem Bildschirm.
    let per_deg = r * zoom * 1f32.to_radians();
    for d in 0..=180 {
        let len = if d % 10 == 0 {
            0.45 * PT_PER_CM
        } else if d % 5 == 0 {
            0.3 * PT_PER_CM
        } else {
            0.18 * PT_PER_CM
        };
        if d % 5 != 0 && per_deg < 2.5 || d % 10 != 0 && per_deg < 1.2 {
            continue;
        }
        let t = (d as f32).to_radians();
        painter.line_segment([to(f.polar(t, r)), to(f.polar(t, r - len))], stroke);
        if d % 10 == 0 && per_deg * 10.0 > 14.0 {
            painter.text(
                to(f.polar(t, r - 0.75 * PT_PER_CM)),
                egui::Align2::CENTER_CENTER,
                format!("{d}"),
                egui::FontId::proportional((7.0 * zoom).clamp(7.0, 12.0)),
                look.ink,
            );
        }
    }
}

/// Halbkreis/Bogen als Punktfolge (lokal 0 … π) in Bildschirmkoordinaten.
pub(super) fn arc_points(
    f: &Frame,
    to: &dyn Fn(Pos2) -> Pos2,
    r: f32,
    from: f32,
    sweep: f32,
    n: usize,
) -> Vec<Pos2> {
    (0..=n)
        .map(|i| to(f.polar(from + sweep * i as f32 / n as f32, r)))
        .collect()
}

/// Dreh-Knopf zeichnen.
pub(super) fn paint_knob(painter: &egui::Painter, k: Pos2, r: f32, look: &Look) {
    painter.circle(k, r, Color32::WHITE, Stroke::new(1.5, look.accent));
    let arc: Vec<Pos2> = (0..=12)
        .map(|i| k + Vec2::angled(-2.6 + 4.2 * i as f32 / 12.0) * (r * 0.55))
        .collect();
    painter.add(egui::Shape::line(arc, Stroke::new(1.4, look.accent)));
}

/// Ziehpunkt (Kreis mit Punkt).
pub(super) fn paint_handle(painter: &egui::Painter, k: Pos2, r: f32, look: &Look) {
    painter.circle(k, r, Color32::WHITE, Stroke::new(1.5, look.accent));
    painter.circle_filled(k, r * 0.3, look.accent);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2 as p;

    #[test]
    fn frame_round_trip() {
        let f = Frame {
            center: p(100.0, 50.0),
            angle: 0.7,
        };
        let q = f.at(12.0, -5.0);
        let (u, v) = f.local(q);
        assert!((u - 12.0).abs() < 1e-3 && (v + 5.0).abs() < 1e-3);
        // Bei Winkel 0 zeigt v nach oben (Bildschirm-y nimmt ab).
        let f0 = Frame {
            center: p(0.0, 0.0),
            angle: 0.0,
        };
        assert!(f0.at(0.0, 10.0).y < 0.0);
        assert!((f0.theta(f0.polar(1.0, 5.0)) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn set_square_edges_and_body() {
        let e = edges(AidKind::SetSquare, 0.0);
        assert_eq!(e.len(), 3);
        // Spitze liegt auf der Höhe, die lange Kante ist 16 cm.
        let (a, b) = e[0];
        assert!(((b.0 - a.0) - 16.0 * PT_PER_CM).abs() < 1e-3);
        assert!(body_contains(AidKind::SetSquare, 0.0, SQUARE_HALF * 0.5));
        assert!(!body_contains(
            AidKind::SetSquare,
            SQUARE_HALF * 0.8,
            SQUARE_HALF * 0.5
        ));
        assert!(!body_contains(AidKind::SetSquare, 0.0, -1.0));
        // Abstand zur Schenkelkante: Punkt (h/2, h/2) liegt genau darauf.
        let (d, along, len) =
            segment_distance((SQUARE_HALF * 0.5, SQUARE_HALF * 0.5), e[1].0, e[1].1);
        assert!(d < 1e-3 && (along - len * 0.5).abs() < 1e-2);
    }

    #[test]
    fn protractor_arm_edge_follows_angle() {
        let e = edges(AidKind::Protractor, std::f32::consts::FRAC_PI_2);
        let (_, b) = e[1];
        assert!(b.0.abs() < 1e-3 && b.1 > PROTRACTOR_R);
        assert!(body_contains(AidKind::Protractor, 0.0, PROTRACTOR_R * 0.9));
        assert!(!body_contains(
            AidKind::Protractor,
            0.0,
            -PROTRACTOR_R * 0.1
        ));
        assert!((degrees_0_360(-std::f32::consts::FRAC_PI_2) - 270.0).abs() < 1e-3);
        assert_eq!(degrees_0_360(-1e-6), 0.0);
    }

    #[test]
    fn circle_guide_projects_and_fills_arc() {
        let g = Guide::Circle {
            center: Point::new(0.0, 0.0),
            radius: 10.0,
        };
        let q = g.project(Point::new(3.0, 4.0));
        assert!((q.x - 6.0).abs() < 1e-4 && (q.y - 8.0).abs() < 1e-4);
        // Viertelkreis in Schritten von höchstens 1 pt.
        let pts = g.path(Point::new(10.0, 0.0), Point::new(0.0, 20.0), 1.0);
        assert!(pts.len() >= 15, "{}", pts.len());
        for w in pts.windows(2) {
            assert!(w[0].distance(w[1]) <= 1.01);
        }
        for q in &pts {
            assert!(((q.x * q.x + q.y * q.y).sqrt() - 10.0).abs() < 1e-3);
        }
        let last = pts[pts.len() - 1];
        assert!(last.x.abs() < 1e-4 && (last.y - 10.0).abs() < 1e-4);
        // Über die ±180°-Grenze den kurzen Weg nehmen.
        let pts = g.path(Point::new(-10.0, 0.1), Point::new(-10.0, -0.1), 1.0);
        assert!(pts.len() <= 2);
        // Gerade: nur der Endpunkt.
        let l = Guide::Line {
            on: Point::ZERO,
            dir: Point::new(1.0, 0.0),
        };
        assert_eq!(
            l.path(Point::ZERO, Point::new(5.0, 3.0), 1.0),
            vec![Point::new(5.0, 0.0)]
        );
    }

    #[test]
    fn numbers_and_radius() {
        assert_eq!(de_num(3.25, 1), "3,2");
        assert_eq!(de_num(-0.01, 1), "0,0");
        assert_eq!(de_num(12.0, 0), "12");
        let r = snap_radius(3.04 * PT_PER_CM);
        assert!((r - 3.0 * PT_PER_CM).abs() < 1e-3);
        assert_eq!(snap_radius(0.0), COMPASS_MIN_R);
    }
}
