//! Finger auf der Seite: scrollen mit Schwung und Gummiband, Zwei-Finger-Zoom,
//! Zwei-/Drei-Finger-Tipp für Rückgängig/Wiederholen. Der Finger schreibt nie.
//!
//! Setzt der erste Finger auf einer Lasso-Auswahl auf, bewegt die Geste die
//! Auswahl statt der Ansicht: ein Finger verschiebt, zwei skalieren und drehen
//! um ihren Mittelpunkt – als ein Undo-Schritt pro Geste.
//!
//! Die Erkennung selbst ist die reine Zustandsmaschine in [`super::gestures`];
//! hier werden ihre Aktionen auf Kamera und Dokument angewendet. Pro
//! Touch-Ereignis wird nur die Kamera verändert (keine teure Arbeit), damit
//! auch große PDFs flüssig bleiben.

use super::gestures::{self, Action, Gestures, Kinetic, Phase};
use super::{InputSource, SchreibApp};
use crate::canvas::{self, PageSlot};
use egui::{Pos2, Rect, Vec2};
use ink_core::Point;
use ink_core::selection::Affine;
use ink_input::PenInput;

/// Zusätzlicher Trefferrand der Auswahl für Finger (Bildschirmpunkte).
const SELECTION_TOUCH_MARGIN: f32 = 8.0;

/// Trifft ein Finger bei `pos` die Auswahl (Rahmen auf dem Bildschirm)?
pub(super) fn touch_hits_selection(selection: Option<Rect>, pos: Pos2) -> bool {
    selection.is_some_and(|r| r.expand(SELECTION_TOUCH_MARGIN).contains(pos))
}

/// Ein Zwei-Finger-Schritt in Seitenkoordinaten: Mittelpunkt von `before`
/// nach `now` verschieben, dann um `now` skalieren und drehen.
pub(super) fn pinch_step(before: Point, now: Point, factor: f32, rotation: f32) -> Affine {
    let factor = if factor.is_finite() && factor > 0.0 {
        factor
    } else {
        1.0
    };
    Affine::translate(now - before)
        .then(Affine::scale_about(now, factor, factor))
        .then(Affine::rotate_about(now, rotation))
}

/// Wohin die laufende Fingergeste wirkt.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) enum TouchTarget {
    /// Ansicht verschieben und zoomen.
    #[default]
    View,
    /// Auswahl bewegen: bisherige Gesamtabbildung in Seitenkoordinaten und
    /// Einrasten der Drehung in 15°-Schritten.
    Selection {
        total: Affine,
        rotation: super::snap::RotationSnap,
    },
}

/// Zustand der Fingereingabe.
#[derive(Debug, Default)]
pub(super) struct TouchState {
    pub(super) gestures: Gestures,
    pub(super) kinetic: Kinetic,
    pub(super) target: TouchTarget,
    /// Offenes Kontextmenü (langer Druck).
    pub(super) menu: Option<super::touch_menu::TouchMenu>,
    /// Der nächste Ein-Finger-Tipp schließt nur das Menü (hebt nichts auf).
    swallow_tap: bool,
    /// Finger, die nicht zur Geste gehören (Lineal, außerhalb der Seite).
    ignored: Vec<u64>,
    last_time: Option<f64>,
    /// Zeit und Ort des letzten Ein-Finger-Tipps (für den Doppeltipp).
    last_tap: Option<(f64, Pos2)>,
}

/// Gehört ein Tipp mit dem vorigen zusammen?
fn is_double_tap(last: Option<(f64, Pos2)>, now: f64, pos: Pos2) -> bool {
    /// Längster Abstand der beiden Tipps in Sekunden und in Punkten.
    const GAP: (f64, f32) = (0.4, 30.0);
    last.is_some_and(|(t, p)| now - t <= GAP.0 && p.distance(pos) <= GAP.1)
}

impl TouchState {
    /// Liegt gerade ein Finger auf (auch einer, der das Lineal hält)?
    pub(super) fn any_down(&self) -> bool {
        self.gestures.active() || !self.ignored.is_empty()
    }
}

impl SchreibApp {
    /// Ein Touch-Ereignis von egui.
    pub(super) fn touch_event(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        response: &egui::Response,
        (id, phase, pos): (u64, egui::TouchPhase, Pos2),
    ) {
        let now = ctx.input(|i| i.time);
        let phase = Phase::from(phase);
        if phase == Phase::Start {
            let over_canvas = canvas_rect.contains(pos)
                && ctx.layer_id_at(pos).is_none_or(|l| l == response.layer_id);
            // Handballen beim Schreiben: Finger ignorieren, solange der Stift arbeitet.
            let pen_busy = self.active.is_some()
                || self.erasing.is_some()
                || self.pen.as_ref().is_some_and(PenInput::pen_in_range);
            if !over_canvas || pen_busy {
                self.touch.ignored.push(id);
                return;
            }
            if self.ruler_drag.is_none()
                && self.ruler_down(canvas_rect, pos, InputSource::Touch, id)
            {
                self.touch.ignored.push(id);
                return;
            }
        }
        if self.touch.ignored.contains(&id) {
            if self.ruler_dragging(InputSource::Touch, id) {
                match phase {
                    Phase::Move => self.ruler_move(canvas_rect, pos),
                    Phase::End | Phase::Cancel => self.ruler_up(),
                    Phase::Start => {}
                }
            }
            if matches!(phase, Phase::End | Phase::Cancel) {
                self.touch.ignored.retain(|i| *i != id);
            }
            return;
        }
        let actions = self.touch.gestures.touch(id, phase, pos, now);
        for a in actions {
            self.touch_action(ctx, canvas_rect, slots, a);
        }
    }

    fn touch_action(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        action: Action,
    ) {
        match action {
            Action::Down(pos) => {
                self.touch.kinetic.stop();
                self.touch.swallow_tap = self.touch.menu.is_some();
                self.close_touch_menu();
                self.touch.target = TouchTarget::View;
                let on_selection = self.has_selection()
                    && touch_hits_selection(self.selection_screen_rect(canvas_rect, slots), pos);
                if on_selection && self.begin_touch_drag(u32::MAX) {
                    self.touch.target = TouchTarget::Selection {
                        total: Affine::IDENTITY,
                        rotation: super::snap::RotationSnap::default(),
                    };
                }
            }
            Action::Pan(d) => {
                if let TouchTarget::Selection { total, rotation } = self.touch.target {
                    let z = self.tab.camera.zoom.max(f32::EPSILON);
                    let t = total.then(Affine::translate(Point::new(d.x / z, d.y / z)));
                    self.touch_drag_selection(t, rotation);
                } else {
                    self.touch_pan(canvas_rect, slots, d);
                }
            }
            Action::Pinch {
                center,
                factor,
                rotation,
                pan,
            } => {
                if let TouchTarget::Selection {
                    total,
                    rotation: mut snap,
                } = self.touch.target
                {
                    let rotation = snap.step(rotation);
                    if let Some(step) =
                        self.pinch_affine(canvas_rect, slots, center, factor, rotation, pan)
                    {
                        self.touch_drag_selection(total.then(step), snap);
                    }
                } else {
                    self.touch_pan(canvas_rect, slots, pan);
                    if (factor - 1.0).abs() > f32::EPSILON {
                        self.tab.camera.zoom_around(canvas_rect, center, factor);
                    }
                }
            }
            Action::Tap { fingers: 1, pos } => {
                let swallowed = std::mem::take(&mut self.touch.swallow_tap);
                let now = ctx.input(|i| i.time);
                let last = self.touch.last_tap.replace((now, pos));
                if !swallowed
                    && is_double_tap(last, now, pos)
                    && self.edit_text_at(canvas_rect, slots, pos)
                {
                    self.touch.last_tap = None;
                    return;
                }
                // Antippen eines verlinkten Elements öffnet den Link.
                if !swallowed && let Some(link) = self.link_at(canvas_rect, slots, pos) {
                    self.open_link(ctx, &link);
                    return;
                }
                // Antippen außerhalb hebt die Auswahl auf.
                if !swallowed
                    && self.has_selection()
                    && !touch_hits_selection(self.selection_screen_rect(canvas_rect, slots), pos)
                {
                    self.lasso_up();
                    self.tab.selection = None;
                    self.crop_mode = false;
                }
            }
            Action::Tap { fingers, .. } => {
                if self.settings.touch_tap_gestures {
                    match fingers {
                        2 => self.undo(),
                        3 => self.redo(),
                        _ => {}
                    }
                }
            }
            Action::Fling(v) => {
                if self.touch.target == TouchTarget::View {
                    self.touch.kinetic.fling(v);
                }
            }
            Action::End => {
                if matches!(self.touch.target, TouchTarget::Selection { .. }) {
                    // Ein Undo-Schritt für die ganze Geste.
                    self.lasso_up();
                    self.touch.target = TouchTarget::View;
                }
            }
            Action::LongPress(pos) => self.open_touch_menu(ctx, canvas_rect, slots, pos),
        }
    }

    fn touch_drag_selection(&mut self, total: Affine, rotation: super::snap::RotationSnap) {
        self.apply_drag(&total);
        self.touch.target = TouchTarget::Selection { total, rotation };
    }

    /// Zwei-Finger-Schritt als Abbildung in Seitenkoordinaten der Auswahl:
    /// Mittelpunkt verschieben, dann um ihn skalieren und drehen.
    fn pinch_affine(
        &self,
        canvas_rect: Rect,
        slots: &[PageSlot],
        center: Pos2,
        factor: f32,
        rotation: f32,
        pan: Vec2,
    ) -> Option<Affine> {
        let page = self.tab.selection.as_ref()?.page;
        let slot = slots.get(page)?;
        let cam = &self.tab.camera;
        let now = cam.page_point(canvas_rect, slot, center);
        let before = cam.page_point(canvas_rect, slot, center - pan);
        Some(pinch_step(before, now, factor, rotation))
    }

    /// Ansicht mit dem Finger verschieben (Gummiband am Dokumentanfang/-ende).
    fn touch_pan(&mut self, canvas_rect: Rect, slots: &[PageSlot], d: Vec2) {
        let doc_size = canvas::document_size(slots);
        let (lo, hi) = self.tab.camera.offset_bounds(canvas_rect, doc_size);
        let cam = &mut self.tab.camera;
        cam.offset.x += d.x;
        cam.offset.y = gestures::rubber_pan(cam.offset.y, d.y, lo.y, hi.y);
        self.touch.kinetic.touching();
    }

    /// Einmal pro Frame statt [`crate::canvas::Camera::clamp`]: langes Drücken
    /// erkennen, Schwung und Zurückfedern weiterrechnen, Ansicht begrenzen.
    pub(super) fn touch_frame(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
    ) {
        let now = ctx.input(|i| i.time);
        let dt = self.touch.last_time.map_or(0.0, |t| (now - t) as f32);
        self.touch.last_time = Some(now);
        if let Some(a) = self.touch.gestures.tick(now) {
            self.touch_action(ctx, canvas_rect, slots, a);
        }
        let doc_size = canvas::document_size(slots);
        let (lo, hi) = self.tab.camera.offset_bounds(canvas_rect, doc_size);
        let (offset, animating) = self.touch.kinetic.step(
            self.tab.camera.offset,
            lo,
            hi,
            dt,
            self.touch.gestures.active(),
        );
        self.tab.camera.offset = offset;
        if animating || self.touch.gestures.wants_tick() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn two_quick_taps_at_the_same_place_are_a_double_tap() {
        let at = pos2(100.0, 100.0);
        assert!(!is_double_tap(None, 1.0, at));
        assert!(is_double_tap(Some((0.8, pos2(110.0, 95.0))), 1.0, at));
        assert!(!is_double_tap(Some((0.4, at)), 1.0, at));
        assert!(!is_double_tap(Some((0.8, pos2(160.0, 100.0))), 1.0, at));
    }

    #[test]
    fn touch_on_selection_vs_outside() {
        let r = Some(Rect::from_min_max(pos2(100.0, 100.0), pos2(200.0, 160.0)));
        assert!(touch_hits_selection(r, pos2(150.0, 130.0)));
        // Knapp daneben zählt für Finger noch (dicke Fingerkuppe).
        assert!(touch_hits_selection(r, pos2(205.0, 130.0)));
        assert!(!touch_hits_selection(r, pos2(230.0, 130.0)));
        assert!(!touch_hits_selection(r, pos2(150.0, 40.0)));
        assert!(!touch_hits_selection(None, pos2(150.0, 130.0)));
    }

    #[test]
    fn pinch_on_selection_scales_and_rotates_about_finger_center() {
        let before = Point::new(10.0, 10.0);
        let now = Point::new(20.0, 10.0);
        let t = pinch_step(before, now, 2.0, std::f32::consts::FRAC_PI_2);
        // Der alte Mittelpunkt wandert mit den Fingern.
        let c = t.apply(before);
        assert!((c.x - 20.0).abs() < 1e-4 && (c.y - 10.0).abs() < 1e-4);
        // Ein Punkt 5 rechts davon: doppelt so weit, um 90° gedreht (nach unten).
        let p = t.apply(Point::new(15.0, 10.0));
        assert!(
            (p.x - 20.0).abs() < 1e-3 && (p.y - 20.0).abs() < 1e-3,
            "{p:?}"
        );
        assert!((t.mean_scale() - 2.0).abs() < 1e-4);
        // Unsinnige Faktoren werden ignoriert.
        assert!((pinch_step(now, now, f32::NAN, 0.0).mean_scale() - 1.0).abs() < 1e-6);
    }
}
