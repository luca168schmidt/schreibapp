//! Lineal: liegt über der Seite, lässt sich verschieben und drehen. Striche,
//! die nahe an einer Längskante beginnen, werden exakt auf diese Kante gelegt.

use super::{InputSource, SchreibApp};
use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2};
use ink_core::Point;

/// Länge und Breite des Lineals in Punkt (Dokumentkoordinaten).
const LENGTH: f32 = 20.0 / 2.54 * 72.0;
const WIDTH: f32 = 1.8 / 2.54 * 72.0;
/// Abstand (Bildschirmpunkte) zur Kante, ab dem ein Strich einrastet.
const SNAP_SCREEN: f32 = 18.0;
/// Radius des Dreh-Knopfs (Bildschirmpunkte).
const KNOB_R: f32 = 14.0;
const PT_PER_CM: f32 = 72.0 / 2.54;

/// Lage des Lineals in Dokumentkoordinaten.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ruler {
    center: Pos2,
    angle: f32,
}

#[derive(Debug, Clone, Copy)]
enum DragKind {
    Move { grab: Vec2 },
    Rotate,
}

/// Laufendes Verschieben/Drehen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RulerDrag {
    source: InputSource,
    pointer_id: u64,
    kind: DragKind,
}

impl Ruler {
    fn dir(&self) -> Vec2 {
        Vec2::angled(self.angle)
    }

    fn normal(&self) -> Vec2 {
        self.dir().rot90()
    }

    /// Ecken in Dokumentkoordinaten (oben links, oben rechts, unten rechts, unten links).
    fn corners(&self) -> [Pos2; 4] {
        let (d, n) = (self.dir() * (LENGTH * 0.5), self.normal() * (WIDTH * 0.5));
        let c = self.center;
        [c - d - n, c + d - n, c + d + n, c - d + n]
    }

    /// Lokale Koordinaten (entlang, quer) eines Dokumentpunkts.
    fn local(&self, p: Pos2) -> (f32, f32) {
        let v = p - self.center;
        (v.dot(self.dir()), v.dot(self.normal()))
    }

    fn knob(&self) -> Pos2 {
        self.center + self.dir() * (LENGTH * 0.5 - WIDTH * 0.5)
    }
}

impl SchreibApp {
    pub(crate) fn ruler_visible(&self) -> bool {
        self.ruler.is_some()
    }

    /// Lineal ein-/ausblenden (erscheint waagerecht in der Mitte der Ansicht).
    pub(crate) fn toggle_ruler(&mut self) {
        if self.ruler.take().is_some() {
            self.ruler_drag = None;
            return;
        }
        let canvas = self.last_canvas;
        let center = if canvas.width() > 0.0 {
            self.tab.camera.screen_to_doc(canvas, canvas.center())
        } else {
            pos2(300.0, 400.0)
        };
        self.ruler = Some(Ruler { center, angle: 0.0 });
    }

    fn ruler_screen(&self, canvas: Rect, p: Pos2) -> Pos2 {
        self.tab.camera.doc_to_screen(canvas, p)
    }

    /// Beginnt ein Verschieben/Drehen, falls `screen` auf dem Lineal liegt
    /// (aber nicht direkt an einer Kante, dort wird gezeichnet).
    pub(super) fn ruler_down(
        &mut self,
        canvas: Rect,
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) -> bool {
        let Some(r) = self.ruler else {
            return false;
        };
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        if self.ruler_screen(canvas, r.knob()).distance(screen) <= KNOB_R + 4.0 {
            self.ruler_drag = Some(RulerDrag {
                source,
                pointer_id,
                kind: DragKind::Rotate,
            });
            return true;
        }
        let d = self.tab.camera.screen_to_doc(canvas, screen);
        let (along, across) = r.local(d);
        let snap = SNAP_SCREEN / zoom;
        if along.abs() <= LENGTH * 0.5 && across.abs() <= WIDTH * 0.5 - snap {
            self.ruler_drag = Some(RulerDrag {
                source,
                pointer_id,
                kind: DragKind::Move { grab: d - r.center },
            });
            return true;
        }
        false
    }

    pub(super) fn ruler_dragging(&self, source: InputSource, pointer_id: u64) -> bool {
        self.ruler_drag
            .is_some_and(|d| d.source == source && d.pointer_id == pointer_id)
    }

    pub(super) fn ruler_move(&mut self, canvas: Rect, screen: Pos2) {
        let (Some(drag), Some(r)) = (self.ruler_drag, &mut self.ruler) else {
            return;
        };
        let d = self.tab.camera.screen_to_doc(canvas, screen);
        match drag.kind {
            DragKind::Move { grab } => r.center = d - grab,
            DragKind::Rotate => {
                let v = d - r.center;
                if v.length() > 1.0 {
                    let mut a = v.y.atan2(v.x);
                    // In der Nähe von Vielfachen von 15° einrasten.
                    let step = 15f32.to_radians();
                    let snapped = (a / step).round() * step;
                    if (a - snapped).abs() < 2f32.to_radians() {
                        a = snapped;
                    }
                    r.angle = a;
                }
            }
        }
    }

    pub(super) fn ruler_up(&mut self) {
        self.ruler_drag = None;
    }

    /// Kante, an der ein Strich einrastet, der bei `p` (Seitenkoordinaten der
    /// Seite `page`) beginnt: Punkt auf der Kante und Richtung, in Seitenkoordinaten.
    pub(super) fn ruler_edge_near(&self, page: usize, p: Point) -> Option<(Point, Point)> {
        let r = self.ruler?;
        let slots = crate::canvas::layout_pages(&self.tab.doc);
        let slot = slots.get(page)?;
        let d = pos2(p.x + slot.rect.min.x, p.y + slot.rect.min.y);
        let (along, across) = r.local(d);
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let snap = SNAP_SCREEN / zoom;
        if along.abs() > LENGTH * 0.5 + snap {
            return None;
        }
        let half = WIDTH * 0.5;
        let side = if (across + half).abs() <= snap {
            -1.0
        } else if (across - half).abs() <= snap {
            1.0
        } else {
            return None;
        };
        let on = r.center + r.normal() * (half * side) - slot.rect.min.to_vec2();
        let dir = r.dir();
        Some((Point::new(on.x, on.y), Point::new(dir.x, dir.y)))
    }

    /// Lineal zeichnen.
    pub(crate) fn ruler_overlay(&self, painter: &egui::Painter, canvas: Rect) {
        let Some(r) = self.ruler else {
            return;
        };
        let to = |p: Pos2| self.ruler_screen(canvas, p);
        let c = r.corners().map(to);
        painter.add(egui::Shape::convex_polygon(
            c.to_vec(),
            Color32::from_rgba_unmultiplied(236, 240, 246, 200),
            Stroke::new(1.0, Color32::from_rgb(0x8A, 0x96, 0xA8)),
        ));
        // cm- und mm-Striche an beiden Kanten.
        let ink = Color32::from_rgb(0x44, 0x4E, 0x5E);
        let zoom = self.tab.camera.zoom;
        let mm = PT_PER_CM / 10.0;
        let n = (LENGTH / mm) as i32;
        let start = r.center - r.dir() * (LENGTH * 0.5);
        for k in 0..=n {
            let along = k as f32 * mm;
            if along > LENGTH - WIDTH {
                break;
            }
            let base = start + r.dir() * (along + WIDTH * 0.25);
            let len = if k % 10 == 0 {
                WIDTH * 0.28
            } else if k % 5 == 0 {
                WIDTH * 0.2
            } else {
                WIDTH * 0.12
            };
            if k % 10 != 0 && zoom * mm < 3.0 {
                continue;
            }
            for side in [-1.0f32, 1.0] {
                let edge = base + r.normal() * (WIDTH * 0.5 * side);
                let inner = edge - r.normal() * (len * side);
                painter.line_segment([to(edge), to(inner)], Stroke::new(1.0, ink));
            }
            if k % 10 == 0 && zoom * PT_PER_CM > 25.0 {
                let label_pos = base - r.normal() * (WIDTH * 0.5 - WIDTH * 0.42);
                painter.text(
                    to(label_pos),
                    egui::Align2::CENTER_CENTER,
                    format!("{}", k / 10),
                    egui::FontId::proportional((8.0 * zoom).clamp(8.0, 13.0)),
                    ink,
                );
            }
        }
        // Winkel in der Mitte.
        let deg = (-r.angle.to_degrees()).rem_euclid(360.0);
        let deg = if deg > 180.0 { deg - 360.0 } else { deg };
        // Rundung erst, dann Vorzeichen: sonst erscheint „-0°“.
        let deg = deg.round() + 0.0;
        painter.text(
            to(r.center),
            egui::Align2::CENTER_CENTER,
            format!("{deg:.0}°"),
            egui::FontId::proportional(13.0),
            crate::theme::accent(),
        );
        // Dreh-Knopf.
        let k = to(r.knob());
        painter.circle(
            k,
            KNOB_R,
            Color32::WHITE,
            Stroke::new(1.5, crate::theme::accent()),
        );
        let arc: Vec<Pos2> = (0..=12)
            .map(|i| k + Vec2::angled(-2.6 + 4.2 * i as f32 / 12.0) * (KNOB_R * 0.55))
            .collect();
        painter.add(egui::Shape::line(
            arc,
            Stroke::new(1.4, crate::theme::accent()),
        ));
    }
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
        let r = Ruler {
            center: pos2(100.0, 100.0),
            angle: 0.0,
        };
        assert_eq!(r.local(pos2(110.0, 95.0)), (10.0, 5.0));
        assert_eq!(r.local(pos2(90.0, 107.0)), (-10.0, -7.0));
        let c = r.corners();
        assert!((c[1].x - c[0].x - LENGTH).abs() < 1e-3);
        assert!(((c[3].y - c[0].y).abs() - WIDTH).abs() < 1e-3);
    }
}
