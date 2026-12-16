//! Handschrift-Hilfslinie: Während des Schreibens erscheint unter der aktuellen
//! Zeile eine dezente Linie (geschätzte Grundlinie), an der die weitere Schrift
//! ausgerichtet werden kann. Abschaltbar im Stift-Popover.

use super::SchreibApp;
use egui::{Pos2, Rect, Stroke};
use ink_core::writing_guide::{self, MAX_SAMPLES};
use ink_core::{PenKind, StrokePoint};
use std::time::{Duration, Instant};

/// Nach dem letzten Strich bleibt die Linie so lange stehen, dann blendet sie aus.
const HOLD: Duration = Duration::from_millis(1800);
const FADE: Duration = Duration::from_millis(500);
/// Striche, die länger zurückliegen, gehören nicht mehr zur laufenden Zeile.
const MAX_AGE: Duration = Duration::from_secs(20);

/// Zuletzt geschriebene Striche einer Seite (nur Umriss ohne Strichbreite).
#[derive(Default)]
pub(crate) struct WritingGuide {
    page: Option<usize>,
    recent: Vec<(ink_core::Rect, Instant)>,
    last: Option<Instant>,
}

fn point_bounds(points: &[StrokePoint]) -> ink_core::Rect {
    let mut r = ink_core::Rect::EMPTY;
    for p in points {
        r.include_point(p.pos());
    }
    r
}

impl WritingGuide {
    /// Merkt sich einen fertigen Strich (Schrift, nicht Textmarker/Formen).
    pub(crate) fn push(&mut self, page: usize, points: &[StrokePoint]) {
        let now = Instant::now();
        if self.page != Some(page) {
            self.recent.clear();
            self.page = Some(page);
        }
        let r = point_bounds(points);
        if r.is_empty() {
            return;
        }
        self.recent
            .retain(|(_, t)| now.duration_since(*t) < MAX_AGE);
        self.recent.push((r, now));
        if self.recent.len() > MAX_SAMPLES {
            self.recent.remove(0);
        }
        self.last = Some(now);
    }
}

impl SchreibApp {
    /// Nach dem Übernehmen eines Strichs aufrufen.
    pub(super) fn guide_note_stroke(&mut self, page: usize, pen: PenKind, points: &[StrokePoint]) {
        if self.settings.writing_guide && pen != PenKind::Highlighter {
            self.guide.push(page, points);
        }
    }

    /// Zeichnet die Hilfslinie (während des Schreibens und kurz danach).
    pub(super) fn writing_guide_overlay(
        &self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[crate::canvas::PageSlot],
    ) {
        if !self.settings.writing_guide {
            return;
        }
        let Some(page) = self.guide.page else {
            return;
        };
        let writing = self
            .active
            .as_ref()
            .filter(|a| a.page == page && a.shape.is_none() && a.straight.is_none());
        let alpha = if writing.is_some() {
            1.0
        } else {
            let Some(last) = self.guide.last else {
                return;
            };
            let age = last.elapsed();
            if age >= HOLD + FADE {
                return;
            }
            ctx.request_repaint_after(Duration::from_millis(30));
            if age <= HOLD {
                1.0
            } else {
                1.0 - (age - HOLD).as_secs_f32() / FADE.as_secs_f32()
            }
        };
        let current = writing
            .map(|a| point_bounds(&a.stroke.points))
            .filter(|r| !r.is_empty());
        let rects: Vec<ink_core::Rect> = self.guide.recent.iter().map(|(r, _)| *r).collect();
        let Some(g) = writing_guide::estimate(&rects, current) else {
            return;
        };
        let Some(slot) = slots.iter().find(|s| s.index == page) else {
            return;
        };
        let cam = self.tab.camera;
        let to = |x: f32, y: f32| {
            cam.doc_to_screen(canvas, Pos2::new(slot.rect.min.x + x, slot.rect.min.y + y))
        };
        let (a, b) = (to(g.x0, g.y), to(g.x1, g.y));
        let color = crate::theme::accent().gamma_multiply(0.55 * alpha.clamp(0.0, 1.0));
        painter.line_segment([a, b], Stroke::new(1.2, color));
    }
}
