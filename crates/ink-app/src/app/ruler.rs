//! Zeichenhilfen: Lineal, Geodreieck, Winkelmesser und Zirkel. Sie liegen über
//! der Seite und lassen sich verschieben und drehen. Striche, die nahe an einer
//! Kante (bzw. am Kreis des Zirkels) beginnen, werden exakt auf diese gelegt.
//! Geometrie und Zeichnen der einzelnen Arten stehen in `aids.rs`.

use super::aids::{self, AidKind, Frame, Guide, Look, PT_PER_CM};
use super::{InputSource, SchreibApp};
use egui::{Pos2, Rect, Stroke, Vec2, pos2};
use ink_core::Point;

/// Abstand (Bildschirmpunkte) zur Kante, ab dem ein Strich einrastet.
const SNAP_SCREEN: f32 = 18.0;
/// Radius des Dreh-Knopfs (Bildschirmpunkte).
const KNOB_R: f32 = 14.0;
/// Fangradius der Zirkel-Mitte (Bildschirmpunkte).
const PIN_R: f32 = 22.0;
/// Breite des Menüs der Zeichenhilfen.
const AID_MENU_W: f32 = 330.0;
/// Platz um die Winkelangabe in der Mitte des Lineals (Bildschirm-Punkte).
const ANGLE_LABEL_R: f32 = 24.0;

/// Lage der Zeichenhilfe in Dokumentkoordinaten.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ruler {
    center: Pos2,
    angle: f32,
    kind: AidKind,
    /// Zirkel: Radius.
    radius: f32,
    /// Winkelmesser: Winkel des Messarms gegen die Grundlinie (lokal).
    arm: f32,
}

#[derive(Debug, Clone, Copy)]
enum DragKind {
    Move {
        grab: Vec2,
    },
    /// Drehen; `offset` = lokaler Polarwinkel des Knopfs.
    Rotate {
        offset: f32,
    },
    /// Messarm des Winkelmessers.
    Arm,
    /// Radius des Zirkels.
    Radius,
}

/// Laufendes Verschieben/Drehen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RulerDrag {
    source: InputSource,
    pointer_id: u64,
    kind: DragKind,
}

impl Ruler {
    fn new(kind: AidKind, center: Pos2) -> Self {
        Self {
            center,
            angle: 0.0,
            kind,
            radius: aids::COMPASS_DEFAULT_R,
            arm: 60f32.to_radians(),
        }
    }

    fn frame(&self) -> Frame {
        Frame {
            center: self.center,
            angle: self.angle,
        }
    }

    fn dir(&self) -> Vec2 {
        self.frame().dir()
    }

    fn normal(&self) -> Vec2 {
        self.frame().normal()
    }

    /// Ecken des Lineals in Dokumentkoordinaten (oben links, oben rechts, unten rechts, unten links).
    fn corners(&self) -> [Pos2; 4] {
        let (d, n) = (
            self.dir() * (aids::RULER_LENGTH * 0.5),
            self.normal() * (aids::RULER_WIDTH * 0.5),
        );
        let c = self.center;
        [c - d - n, c + d - n, c + d + n, c - d + n]
    }

    /// Lokale Koordinaten (entlang, quer) eines Dokumentpunkts.
    fn local(&self, p: Pos2) -> (f32, f32) {
        self.frame().local(p)
    }

    fn knob(&self) -> Option<Pos2> {
        aids::knob(self.kind).map(|(u, v)| self.frame().at(u, v))
    }

    fn arm_handle(&self) -> Pos2 {
        let (u, v) = aids::arm_handle(self.arm);
        self.frame().at(u, v)
    }

    fn radius_handle(&self) -> Pos2 {
        self.frame().at(self.radius, 0.0)
    }

    /// Führung für einen Strich, der beim Dokumentpunkt `d` beginnt.
    fn guide_near(&self, d: Pos2, snap: f32) -> Option<(Pos2, Vec2, f32)> {
        let f = self.frame();
        let p = f.local(d);
        let mut best: Option<(Pos2, Vec2, f32)> = None;
        for (a, b) in aids::edges(self.kind, self.arm) {
            let (dist, along, len) = aids::segment_distance(p, a, b);
            if dist > snap || along < -snap || along > len + snap {
                continue;
            }
            if best.is_none_or(|(_, _, bd)| dist < bd) {
                let (pa, pb) = (f.at(a.0, a.1), f.at(b.0, b.1));
                best = Some((pa, (pb - pa).normalized(), dist));
            }
        }
        best
    }
}

impl SchreibApp {
    pub(crate) fn ruler_visible(&self) -> bool {
        self.ruler.is_some()
    }

    /// Art der (zuletzt) eingeblendeten Zeichenhilfe.
    pub(crate) fn aid_kind(&self) -> AidKind {
        self.ruler.map_or(self.aid_kind, |r| r.kind)
    }

    /// Zeichenhilfe ein-/ausblenden (erscheint waagerecht in der Mitte der Ansicht).
    pub(crate) fn toggle_ruler(&mut self) {
        if let Some(r) = self.ruler.take() {
            self.aid_kind = r.kind;
            self.ruler_drag = None;
            return;
        }
        let canvas = self.last_canvas;
        let center = if canvas.width() > 0.0 {
            self.tab.camera.screen_to_doc(canvas, canvas.center())
        } else {
            pos2(300.0, 400.0)
        };
        self.ruler = Some(Ruler::new(self.aid_kind, center));
    }

    /// Andere Zeichenhilfe an derselben Stelle einblenden.
    pub(crate) fn set_aid_kind(&mut self, kind: AidKind) {
        self.aid_kind = kind;
        self.ruler_drag = None;
        match &mut self.ruler {
            Some(r) => {
                let center = r.center;
                let angle = r.angle;
                let radius = r.radius;
                *r = Ruler::new(kind, center);
                r.angle = angle;
                r.radius = radius;
            }
            None => self.toggle_ruler(),
        }
    }

    /// Inhalt des Popovers am Lineal-Knopf: Auswahl der Zeichenhilfe.
    pub(crate) fn aid_menu(&mut self, ui: &mut egui::Ui) {
        // Feste Breite: Mit dem Hinweistext wanderten sonst die Knöpfe unter dem Finger weg.
        ui.set_max_width(AID_MENU_W);
        ui.set_min_width(AID_MENU_W);
        ui.strong("Zeichenhilfe");
        ui.horizontal_wrapped(|ui| {
            for k in AidKind::ALL {
                let on = self.aid_kind() == k;
                if ui
                    .selectable_label(on, k.label())
                    .on_hover_text(k.hint())
                    .clicked()
                    && !on
                {
                    self.set_aid_kind(k);
                }
            }
        });
        if let Some(r) = &mut self.ruler
            && r.kind == AidKind::Compass
        {
            ui.horizontal(|ui| {
                ui.label("Radius");
                let mut cm = r.radius / PT_PER_CM;
                if ui
                    .add(
                        crate::theme::number(&mut cm)
                            .range(
                                aids::COMPASS_MIN_R / PT_PER_CM..=aids::COMPASS_MAX_R / PT_PER_CM,
                            )
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(" cm"),
                    )
                    .changed()
                {
                    r.radius = cm * PT_PER_CM;
                }
            });
        }
        ui.label(egui::RichText::new(self.aid_kind().hint()).weak());
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Ausblenden").clicked() {
                self.toggle_ruler();
                ui.close();
            }
            let measuring = self.measure_active();
            if ui
                .selectable_label(measuring, "Messen")
                .on_hover_text("Länge, Fläche und Winkel messen, Maßstab kalibrieren")
                .clicked()
            {
                self.toggle_measure();
                ui.close();
            }
        });
    }

    fn ruler_screen(&self, canvas: Rect, p: Pos2) -> Pos2 {
        self.tab.camera.doc_to_screen(canvas, p)
    }

    /// Beginnt ein Verschieben/Drehen, falls `screen` auf der Zeichenhilfe liegt
    /// (aber nicht direkt an einer Kante, dort wird gezeichnet).
    pub(super) fn ruler_down(
        &mut self,
        canvas: Rect,
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) -> bool {
        // Messwerkzeug hat Vorrang (Stift und Maus setzen Messpunkte).
        if self.measure_active() && self.measure_down(canvas, screen, source, pointer_id) {
            return true;
        }
        let Some(r) = self.ruler else {
            return false;
        };
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let start = |kind| RulerDrag {
            source,
            pointer_id,
            kind,
        };
        if let (Some(k), Some((u, v))) = (r.knob(), aids::knob(r.kind))
            && self.ruler_screen(canvas, k).distance(screen) <= KNOB_R + 4.0
        {
            let offset = (-v).atan2(u);
            self.ruler_drag = Some(start(DragKind::Rotate { offset }));
            return true;
        }
        if r.kind == AidKind::Protractor
            && self.ruler_screen(canvas, r.arm_handle()).distance(screen) <= KNOB_R + 4.0
        {
            self.ruler_drag = Some(start(DragKind::Arm));
            return true;
        }
        if r.kind == AidKind::Compass
            && self
                .ruler_screen(canvas, r.radius_handle())
                .distance(screen)
                <= KNOB_R + 4.0
        {
            self.ruler_drag = Some(start(DragKind::Radius));
            return true;
        }
        let d = self.tab.camera.screen_to_doc(canvas, screen);
        if r.kind == AidKind::Compass {
            if self.ruler_screen(canvas, r.center).distance(screen) <= PIN_R {
                self.ruler_drag = Some(start(DragKind::Move { grab: d - r.center }));
                return true;
            }
            return false;
        }
        let (along, across) = r.local(d);
        let snap = SNAP_SCREEN / zoom;
        if aids::body_contains(r.kind, along, across) && r.guide_near(d, snap).is_none() {
            self.ruler_drag = Some(start(DragKind::Move { grab: d - r.center }));
            return true;
        }
        false
    }

    pub(super) fn ruler_dragging(&self, source: InputSource, pointer_id: u64) -> bool {
        self.ruler_drag
            .is_some_and(|d| d.source == source && d.pointer_id == pointer_id)
            || self.measure_dragging(source, pointer_id)
    }

    pub(super) fn ruler_move(&mut self, canvas: Rect, screen: Pos2) {
        if self.ruler_drag.is_none() {
            self.measure_move(canvas, screen);
            return;
        }
        let (Some(drag), Some(r)) = (self.ruler_drag, &mut self.ruler) else {
            return;
        };
        let d = self.tab.camera.screen_to_doc(canvas, screen);
        match drag.kind {
            DragKind::Move { grab } => r.center = d - grab,
            DragKind::Rotate { offset } => {
                let v = d - r.center;
                if v.length() > 1.0 {
                    // In festen Winkelschritten (15°) einrasten.
                    r.angle = super::snap::snap_angle(v.y.atan2(v.x) - offset);
                }
            }
            DragKind::Arm => {
                if (d - r.center).length() > 1.0 {
                    r.arm = r.frame().theta(d).rem_euclid(std::f32::consts::TAU);
                }
            }
            DragKind::Radius => {
                let v = d - r.center;
                if v.length() > 1.0 {
                    r.radius = aids::snap_radius(v.length());
                    r.angle = v.y.atan2(v.x);
                }
            }
        }
    }

    pub(super) fn ruler_up(&mut self) {
        self.ruler_drag = None;
        self.measure_up();
    }

    /// Führung, an der ein Strich einrastet, der bei `p` (Seitenkoordinaten der
    /// Seite `page`) beginnt, in Seitenkoordinaten.
    pub(super) fn ruler_edge_near(&self, page: usize, p: Point) -> Option<Guide> {
        let r = self.ruler?;
        let slots = self.tab.slots();
        let slot = slots.get(page)?;
        let origin = slot.rect.min.to_vec2();
        let d = pos2(p.x, p.y) + origin;
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let snap = SNAP_SCREEN / zoom;
        if r.kind == AidKind::Compass {
            let dist = (d - r.center).length();
            if (dist - r.radius).abs() > snap || dist < f32::EPSILON {
                return None;
            }
            let c = r.center - origin;
            return Some(Guide::Circle {
                center: Point::new(c.x, c.y),
                radius: r.radius,
            });
        }
        let (on, dir, _) = r.guide_near(d, snap)?;
        let on = on - origin;
        Some(Guide::Line {
            on: Point::new(on.x, on.y),
            dir: Point::new(dir.x, dir.y),
        })
    }

    /// Zeichenhilfe zeichnen.
    pub(crate) fn ruler_overlay(&self, painter: &egui::Painter, canvas: Rect) {
        let Some(r) = self.ruler else {
            return;
        };
        let to = |p: Pos2| self.ruler_screen(canvas, p);
        let zoom = self.tab.camera.zoom;
        let look = Look::new();
        let f = r.frame();
        match r.kind {
            AidKind::Ruler => self.paint_ruler(painter, &r, &to, zoom, &look),
            AidKind::SetSquare => {
                let h = aids::SQUARE_HALF;
                let pts = vec![to(f.at(-h, 0.0)), to(f.at(h, 0.0)), to(f.at(0.0, h))];
                painter.add(egui::Shape::convex_polygon(pts, look.fill, look.border));
                // cm-Skala an der langen Kante, 0 in der Mitte.
                aids::paint_cm_scale(
                    painter,
                    &f,
                    &to,
                    zoom,
                    -h + 0.3 * PT_PER_CM,
                    h - 0.3 * PT_PER_CM,
                    0.0,
                    0.0,
                    1.0,
                    &look,
                );
                aids::paint_degree_scale(painter, &f, &to, zoom, h * 0.62, &look);
                // Nullpunkt-Markierung.
                painter.line_segment(
                    [to(f.at(0.0, 0.0)), to(f.at(0.0, h * 0.62))],
                    Stroke::new(1.0, look.ink.gamma_multiply(0.5)),
                );
                angle_label(painter, &r, to(f.at(0.0, h * 0.2)), &look);
            }
            AidKind::Protractor => {
                let rad = aids::PROTRACTOR_R;
                let mut pts = aids::arc_points(&f, &to, rad, 0.0, std::f32::consts::PI, 48);
                pts.push(to(f.at(0.0, 0.0)));
                painter.add(egui::Shape::convex_polygon(pts, look.fill, look.border));
                aids::paint_degree_scale(painter, &f, &to, zoom, rad, &look);
                // Grundlinie und Messarm mit Bogen.
                let accent = Stroke::new(1.5, look.accent);
                painter.line_segment([to(f.at(-rad, 0.0)), to(f.at(rad, 0.0))], accent);
                painter.line_segment([to(f.at(0.0, 0.0)), to(r.arm_handle())], accent);
                let arc = aids::arc_points(&f, &to, rad * 0.25, 0.0, r.arm, 32);
                painter.add(egui::Shape::line(arc, accent));
                let deg = aids::degrees_0_360(r.arm);
                painter.text(
                    to(f.polar(r.arm * 0.5, rad * 0.42)),
                    egui::Align2::CENTER_CENTER,
                    format!("{}°", aids::de_num(deg, 1)),
                    egui::FontId::proportional(15.0),
                    look.accent,
                );
                aids::paint_handle(painter, to(r.arm_handle()), KNOB_R * 0.8, &look);
            }
            AidKind::Compass => {
                let c = to(r.center);
                let rad = r.radius * zoom;
                painter.circle_stroke(c, rad, Stroke::new(1.5, look.accent.gamma_multiply(0.6)));
                let h = to(r.radius_handle());
                painter.line_segment([c, h], Stroke::new(1.0, look.ink));
                painter.circle(c, 6.0, look.fill, Stroke::new(1.5, look.accent));
                painter.circle_filled(c, 2.0, look.accent);
                aids::paint_handle(painter, h, KNOB_R * 0.8, &look);
                let mid = c + (h - c) * 0.5 + (h - c).normalized().rot90() * 12.0;
                painter.text(
                    mid,
                    egui::Align2::CENTER_CENTER,
                    format!("r = {} cm", aids::de_num(r.radius / PT_PER_CM, 1)),
                    egui::FontId::proportional(13.0),
                    look.accent,
                );
            }
        }
        if let Some(k) = r.knob() {
            aids::paint_knob(painter, to(k), KNOB_R, &look);
        }
    }

    fn paint_ruler(
        &self,
        painter: &egui::Painter,
        r: &Ruler,
        to: &dyn Fn(Pos2) -> Pos2,
        zoom: f32,
        look: &Look,
    ) {
        let c = r.corners().map(to);
        painter.add(egui::Shape::convex_polygon(
            c.to_vec(),
            look.fill,
            look.border,
        ));
        // cm- und mm-Striche an beiden Kanten.
        let (l, w) = (aids::RULER_LENGTH, aids::RULER_WIDTH);
        let f = r.frame();
        let mm = PT_PER_CM / 10.0;
        let n = (l / mm) as i32;
        let start = -l * 0.5 + w * 0.25;
        for k in 0..=n {
            let along = k as f32 * mm;
            if along > l - w {
                break;
            }
            let u = start + along;
            let len = if k % 10 == 0 {
                w * 0.28
            } else if k % 5 == 0 {
                w * 0.2
            } else {
                w * 0.12
            };
            if k % 10 != 0 && zoom * mm < 3.0 {
                continue;
            }
            for side in [-1.0f32, 1.0] {
                let edge = f.at(u, w * 0.5 * side);
                let inner = f.at(u, (w * 0.5 - len) * side);
                painter.line_segment([to(edge), to(inner)], Stroke::new(1.0, look.ink));
            }
            let at = to(f.at(u, -w * 0.08));
            // Zahlen, die den Winkel in der Mitte oder den Drehknopf berühren
            // würden, entfallen; ihre Striche bleiben.
            let free = at.distance(to(r.center)) > ANGLE_LABEL_R
                && r.knob().is_none_or(|k| at.distance(to(k)) > KNOB_R + 9.0);
            if k % 10 == 0 && zoom * PT_PER_CM > 25.0 && free {
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    format!("{}", k / 10),
                    egui::FontId::proportional((8.0 * zoom).clamp(8.0, 13.0)),
                    look.ink,
                );
            }
        }
        angle_label(painter, r, to(r.center), look);
    }
}

/// Drehwinkel der Zeichenhilfe als Text (−180° … 180°).
fn angle_label(painter: &egui::Painter, r: &Ruler, at: Pos2, look: &Look) {
    let deg = (-r.angle.to_degrees()).rem_euclid(360.0);
    let deg = if deg > 180.0 { deg - 360.0 } else { deg };
    // Rundung erst, dann Vorzeichen: sonst erscheint „-0°“.
    let deg = deg.round() + 0.0;
    painter.text(
        at,
        egui::Align2::CENTER_CENTER,
        format!("{deg:.0}°"),
        egui::FontId::proportional(13.0),
        look.accent,
    );
}

/// Punkt `p` senkrecht auf die Gerade (`on`, `dir`) legen.
#[must_use]
pub(super) fn project(p: Point, on: Point, dir: Point) -> Point {
    let v = p - on;
    let t = v.x * dir.x + v.y * dir.y;
    on + dir * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_lies_on_edge() {
        let on = Point::new(10.0, 10.0);
        let dir = Point::new(1.0, 0.0);
        assert_eq!(
            project(Point::new(50.0, 13.0), on, dir),
            Point::new(50.0, 10.0)
        );
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let q = project(Point::new(0.0, 2.0), Point::ZERO, Point::new(s, s));
        assert!((q.x - 1.0).abs() < 1e-5 && (q.y - 1.0).abs() < 1e-5);
    }

    #[test]
    fn ruler_geometry() {
        let r = Ruler::new(AidKind::Ruler, pos2(100.0, 100.0));
        assert_eq!(r.local(pos2(110.0, 95.0)), (10.0, 5.0));
        assert_eq!(r.local(pos2(90.0, 107.0)), (-10.0, -7.0));
        let c = r.corners();
        assert!((c[1].x - c[0].x - aids::RULER_LENGTH).abs() < 1e-3);
        assert!(((c[3].y - c[0].y).abs() - aids::RULER_WIDTH).abs() < 1e-3);
        // Kante oben (v = +w/2) rastet ein, Mitte nicht.
        let top = pos2(120.0, 100.0 - aids::RULER_WIDTH * 0.5 + 2.0);
        let (on, dir, _) = r.guide_near(top, 5.0).unwrap();
        assert!((on.y - (100.0 - aids::RULER_WIDTH * 0.5)).abs() < 1e-3);
        assert!((dir.x - 1.0).abs() < 1e-5);
        assert!(r.guide_near(pos2(120.0, 100.0), 5.0).is_none());
    }

    #[test]
    fn set_square_snaps_to_all_three_edges() {
        let r = Ruler::new(AidKind::SetSquare, pos2(0.0, 0.0));
        let h = aids::SQUARE_HALF;
        // Lange Kante.
        assert!(r.guide_near(pos2(10.0, 2.0), 5.0).is_some());
        // Schenkel: Punkt (h/2, h/2) lokal liegt auf der Kante; Richtung 45°.
        let p = r.frame().at(h * 0.5 + 1.0, h * 0.5);
        let (_, dir, _) = r.guide_near(p, 5.0).unwrap();
        assert!((dir.x.abs() - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4);
        // Innen weit weg von den Kanten: keine Führung.
        assert!(r.guide_near(r.frame().at(0.0, h * 0.4), 5.0).is_none());
    }
}
