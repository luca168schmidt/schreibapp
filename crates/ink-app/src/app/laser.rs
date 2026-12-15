//! Laserpointer und Präsentationsmodus.
//!
//! Der Laser zeichnet eine leuchtende Spur, die kurz nach dem Absetzen
//! verblasst. Sie gehört nicht zum Dokument: kein Speichern, kein Undo.
//! Der Präsentationsmodus schaltet auf Vollbild, blendet Tabs, Seitenleiste
//! und große Werkzeugleiste aus und zeigt immer eine ganze Seite.

use super::{InputSource, SchreibApp};
use crate::settings::Tool;
use egui::{Color32, Pos2, Rect, Stroke};
use std::time::{Duration, Instant};

/// So lange bleibt eine Spur nach dem Absetzen voll sichtbar.
const HOLD: Duration = Duration::from_millis(700);
/// Danach blendet sie über diese Zeit aus.
const FADE: Duration = Duration::from_millis(600);
/// Höchstzahl Punkte pro Spur (ältere fallen vorne weg).
const MAX_POINTS: usize = 4000;

const LASER: Color32 = Color32::from_rgb(0xFF, 0x2D, 0x2D);

/// Eine Laserspur in Dokumentkoordinaten (folgt so Zoom und Scrollen).
#[derive(Debug, Clone)]
struct Trail {
    points: Vec<Pos2>,
    /// Zeitpunkt des Absetzens; `None`, solange noch gezeichnet wird.
    ended: Option<Instant>,
}

#[derive(Debug, Default)]
pub(crate) struct Laser {
    trails: Vec<Trail>,
    /// Quelle der gerade gezeichneten Spur.
    active: Option<(InputSource, u64)>,
    /// Zeigerposition beim Schweben (Bildschirm), für den Laserpunkt.
    pub(crate) hover: Option<Pos2>,
}

/// Deckkraft einer Spur zum Zeitpunkt `now` (1 = voll, 0 = weg).
fn opacity(ended: Option<Instant>, now: Instant) -> f32 {
    let Some(end) = ended else { return 1.0 };
    let age = now.saturating_duration_since(end);
    if age <= HOLD {
        1.0
    } else {
        1.0 - ((age - HOLD).as_secs_f32() / FADE.as_secs_f32()).min(1.0)
    }
}

/// Zustand des Präsentationsmodus (zum Wiederherstellen beim Beenden).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Presentation {
    tool: Tool,
    /// Ansicht vor dem Start; beim Beenden wiederhergestellt.
    camera: crate::canvas::Camera,
    /// Seite, die beim nächsten Frame ganz eingepasst werden soll.
    pub(crate) fit_page: Option<usize>,
    /// Flächengröße der letzten Einpassung; ändert sie sich (Vollbild kommt
    /// erst ein paar Frames später an), wird neu eingepasst.
    fitted_size: egui::Vec2,
}

impl SchreibApp {
    pub(super) fn laser_active(&self, source: InputSource, pointer_id: u64) -> bool {
        self.laser.active == Some((source, pointer_id))
    }

    pub(super) fn laser_down(
        &mut self,
        canvas_rect: Rect,
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) {
        let p = self.tab.camera.screen_to_doc(canvas_rect, screen);
        self.laser.trails.push(Trail {
            points: vec![p],
            ended: None,
        });
        self.laser.active = Some((source, pointer_id));
        self.laser.hover = None;
    }

    pub(crate) fn laser_move(&mut self, canvas_rect: Rect, screen: Pos2) {
        let p = self.tab.camera.screen_to_doc(canvas_rect, screen);
        if let Some(t) = self.laser.trails.last_mut() {
            if t.points.last().is_some_and(|q| q.distance(p) < 0.3) {
                return;
            }
            t.points.push(p);
            if t.points.len() > MAX_POINTS {
                t.points.drain(..t.points.len() - MAX_POINTS);
            }
        }
    }

    pub(crate) fn laser_up(&mut self) {
        if self.laser.active.take().is_some()
            && let Some(t) = self.laser.trails.last_mut()
        {
            t.ended = Some(Instant::now());
        }
    }

    /// Zeichnet Spuren und Laserpunkt und hält die Ausblend-Animation am Laufen.
    pub(crate) fn laser_overlay(&mut self, ctx: &egui::Context, painter: &egui::Painter, canvas_rect: Rect) {
        let now = Instant::now();
        self.laser
            .trails
            .retain(|t| opacity(t.ended, now) > 0.0);
        let cam = self.tab.camera;
        for t in &self.laser.trails {
            let a = opacity(t.ended, now);
            let pts: Vec<Pos2> = t
                .points
                .iter()
                .map(|p| cam.doc_to_screen(canvas_rect, *p))
                .collect();
            if pts.len() == 1 {
                dot(painter, pts[0], a);
                continue;
            }
            for (w, color) in [
                (12.0, LASER.gamma_multiply(0.18 * a)),
                (6.0, LASER.gamma_multiply(0.45 * a)),
                (3.0, LASER.gamma_multiply(a)),
                (1.2, Color32::WHITE.gamma_multiply(0.9 * a)),
            ] {
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(w, color)));
            }
        }
        if self.settings.tool == Tool::Laser
            && self.laser.active.is_none()
            && let Some(h) = self.laser.hover.filter(|h| canvas_rect.contains(*h))
        {
            dot(painter, h, 1.0);
        }
        if !self.laser.trails.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }

    // ------------------------------------------------------------ Präsentation

    pub(crate) fn presenting(&self) -> bool {
        self.presentation.is_some()
    }

    pub(crate) fn toggle_presentation(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.presentation.take() {
            self.settings.tool = p.tool;
            self.laser = Laser::default();
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            self.tab.camera = p.camera;
        } else {
            self.commit_stroke();
            self.end_erase();
            self.lasso_up();
            self.commit_text();
            self.lasso = None;
            self.presentation = Some(Presentation {
                tool: self.settings.tool,
                camera: self.tab.camera,
                fit_page: Some(self.tab.current_page),
                fitted_size: egui::Vec2::ZERO,
            });
            self.settings.tool = Tool::Laser;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
        }
    }

    /// Blättert im Präsentationsmodus eine Seite vor/zurück.
    pub(crate) fn present_step(&mut self, delta: isize) {
        let n = self.tab.doc.pages.len();
        if n == 0 {
            return;
        }
        let cur = self.tab.current_page.min(n - 1);
        let next = cur.saturating_add_signed(delta).min(n - 1);
        self.tab.current_page = next;
        if let Some(p) = &mut self.presentation {
            p.fit_page = Some(next);
        }
        self.laser = Laser::default();
    }

    /// Tasten im Präsentationsmodus: Pfeile/Bild/Leertaste blättern, Esc beendet.
    pub(crate) fn presentation_keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if !self.presenting() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let (fwd, back, esc) = ctx.input_mut(|i| {
            // Alle passenden Tasten verbrauchen (kein Kurzschluss).
            let mut take = |keys: &[Key]| {
                let mut hit = false;
                for k in keys {
                    hit |= i.consume_key(egui::Modifiers::NONE, *k);
                }
                hit
            };
            (
                take(&[Key::ArrowRight, Key::ArrowDown, Key::PageDown, Key::Space]),
                take(&[Key::ArrowLeft, Key::ArrowUp, Key::PageUp]),
                take(&[Key::Escape, Key::F5]),
            )
        });
        if esc {
            self.toggle_presentation(ctx);
        } else if fwd {
            self.present_step(1);
        } else if back {
            self.present_step(-1);
        }
    }

    /// Passt die gewünschte Seite ganz in die Fläche ein (zentriert).
    pub(crate) fn present_fit(&mut self, canvas_rect: Rect, slots: &[crate::canvas::PageSlot]) {
        let current = self.tab.current_page;
        let Some(index) = self.presentation.as_mut().and_then(|p| {
            if p.fitted_size != canvas_rect.size() {
                p.fitted_size = canvas_rect.size();
                p.fit_page.get_or_insert(current);
            }
            p.fit_page.take()
        }) else {
            return;
        };
        let Some(slot) = slots.get(index) else { return };
        let size = slot.rect.size();
        if size.x <= 0.0 || size.y <= 0.0 || canvas_rect.width() <= 0.0 {
            return;
        }
        let margin = 0.97;
        let zoom = (canvas_rect.width() / size.x)
            .min(canvas_rect.height() / size.y)
            * margin;
        let cam = &mut self.tab.camera;
        cam.zoom = zoom.clamp(crate::canvas::MIN_ZOOM, crate::canvas::MAX_ZOOM);
        cam.offset = canvas_rect.size() * 0.5 - slot.rect.center().to_vec2() * cam.zoom;
    }
}

fn dot(painter: &egui::Painter, at: Pos2, a: f32) {
    painter.circle_filled(at, 9.0, LASER.gamma_multiply(0.2 * a));
    painter.circle_filled(at, 5.0, LASER.gamma_multiply(0.6 * a));
    painter.circle_filled(at, 3.0, LASER.gamma_multiply(a));
    painter.circle_filled(at, 1.2, Color32::WHITE.gamma_multiply(0.9 * a));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trail_fades_after_hold() {
        let t0 = Instant::now();
        assert!((opacity(None, t0 + Duration::from_secs(9)) - 1.0).abs() < 1e-6);
        assert!((opacity(Some(t0), t0 + HOLD) - 1.0).abs() < 1e-6);
        let mid = opacity(Some(t0), t0 + HOLD + FADE / 2);
        assert!(mid > 0.3 && mid < 0.7);
        assert!(opacity(Some(t0), t0 + HOLD + FADE) <= 0.0);
    }
}
