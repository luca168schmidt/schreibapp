//! Finger auf der Seite: scrollen mit Schwung und Gummiband, Zwei-Finger-Zoom,
//! Zwei-/Drei-Finger-Tipp für Rückgängig/Wiederholen. Der Finger schreibt nie.
//!
//! Die Erkennung selbst ist die reine Zustandsmaschine in [`super::gestures`];
//! hier werden ihre Aktionen auf Kamera und Dokument angewendet. Pro
//! Touch-Ereignis wird nur die Kamera verändert (keine teure Arbeit), damit
//! auch große PDFs flüssig bleiben.

use super::gestures::{self, Action, Gestures, Kinetic, Phase};
use super::{InputSource, SchreibApp};
use crate::canvas::{self, PageSlot};
use egui::{Pos2, Rect, Vec2};
use ink_input::PenInput;

/// Wohin die laufende Fingergeste wirkt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum TouchTarget {
    /// Ansicht verschieben und zoomen.
    #[default]
    View,
}

/// Zustand der Fingereingabe.
#[derive(Debug, Default)]
pub(super) struct TouchState {
    pub(super) gestures: Gestures,
    pub(super) kinetic: Kinetic,
    pub(super) target: TouchTarget,
    /// Finger, die nicht zur Geste gehören (Lineal, außerhalb der Seite).
    ignored: Vec<u64>,
    last_time: Option<f64>,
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
        _ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        action: Action,
    ) {
        match action {
            Action::Down(_) => {
                self.touch.kinetic.stop();
                self.touch.target = TouchTarget::View;
            }
            Action::Pan(d) => self.touch_pan(canvas_rect, slots, d),
            Action::Pinch {
                center,
                factor,
                pan,
                ..
            } => {
                self.touch_pan(canvas_rect, slots, pan);
                if (factor - 1.0).abs() > f32::EPSILON {
                    self.tab.camera.zoom_around(canvas_rect, center, factor);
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
            Action::LongPress(_) | Action::End => {}
        }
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
