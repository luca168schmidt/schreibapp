//! Seitenschieber am rechten Rand: schnell durch lange Dokumente springen.
//!
//! Der Schieber erscheint bei Dokumenten mit vielen Seiten, sobald gescrollt
//! wird (oder Maus/Stift in seine Nähe kommen), und blendet danach wieder aus.
//! Beim Ziehen zeigt eine Blase die Seitenzahl. Er liegt in einer eigenen
//! schwebenden Ebene: Finger und Maus treffen ihn vor der Schreibfläche, und
//! solange er sichtbar ist, wird seine Fläche aus dem Stift-Capture
//! ausgespart (siehe `menus::capture_holes`), damit der Stift ihn bedient.

use super::SchreibApp;
use crate::canvas::{self, PageSlot};
use egui::{Align2, Color32, FontId, Id, Order, Pos2, Rect, Sense, Vec2, pos2, vec2};

/// Ab so vielen Seiten gibt es den Schieber.
pub(crate) const MIN_PAGES: usize = 5;
/// So lange bleibt der Schieber nach dem letzten Scrollen sichtbar (s).
const SHOW_SECS: f64 = 1.6;
/// Breite des Bereichs, in dem der Schieber greift (Finger-tauglich).
const HIT_W: f32 = 30.0;
/// Abstand des Schiebers zum Rand der Fläche.
const MARGIN: f32 = 6.0;
/// Höhe des Griffs.
const THUMB_H: f32 = 48.0;

/// Zustand zwischen den Frames.
#[derive(Debug, Default)]
pub(crate) struct ScrollerState {
    /// Kameraversatz des letzten Frames (erkennt Scrollen).
    last_offset: Option<Vec2>,
    /// Zeitpunkt der letzten Bewegung.
    last_move: f64,
    /// Griff wird gerade gezogen: Abstand Zeiger–Griffmitte beim Greifen.
    grab: Option<f32>,
}

/// Anteil 0..1 des Scrollwegs aus dem Kameraversatz (`lo` ≤ `offset` ≤ `hi`,
/// `hi` = Dokumentanfang).
#[must_use]
pub(crate) fn fraction_from_offset(offset: f32, lo: f32, hi: f32) -> f32 {
    if hi - lo <= f32::EPSILON {
        return 0.0;
    }
    ((hi - offset) / (hi - lo)).clamp(0.0, 1.0)
}

/// Kameraversatz für einen Anteil des Scrollwegs.
#[must_use]
pub(crate) fn offset_from_fraction(f: f32, lo: f32, hi: f32) -> f32 {
    hi - f.clamp(0.0, 1.0) * (hi - lo)
}

/// Lage der Griffmitte in der Schiene für einen Anteil.
#[must_use]
pub(crate) fn thumb_center(track: Rect, f: f32) -> f32 {
    let span = (track.height() - THUMB_H).max(0.0);
    track.min.y + THUMB_H * 0.5 + f.clamp(0.0, 1.0) * span
}

/// Anteil für eine Griffmitte (Umkehrung von [`thumb_center`]).
#[must_use]
pub(crate) fn fraction_from_thumb(track: Rect, center_y: f32) -> f32 {
    let span = (track.height() - THUMB_H).max(0.0);
    if span <= f32::EPSILON {
        return 0.0;
    }
    ((center_y - track.min.y - THUMB_H * 0.5) / span).clamp(0.0, 1.0)
}

/// Seite in der Mitte der Ansicht, wenn der Scrollweg bei `f` steht.
/// `view` = Höhe der Fläche, `zoom` = Bildschirm- je Dokumentpunkt.
#[must_use]
pub(crate) fn page_at_fraction(
    slots: &[PageSlot],
    f: f32,
    lo: f32,
    hi: f32,
    view: f32,
    zoom: f32,
) -> usize {
    let offset = offset_from_fraction(f, lo, hi);
    let center_y = (view * 0.5 - offset) / zoom.max(f32::EPSILON);
    canvas::nearest_page_y(slots, center_y).unwrap_or(0)
}

/// Anteil, bei dem die Seite `page` oben am Bildschirm beginnt (Prüfung der
/// Umkehrbarkeit von [`page_at_fraction`]).
#[cfg(test)]
#[must_use]
pub(crate) fn fraction_for_page(
    slots: &[PageSlot],
    page: usize,
    lo: f32,
    hi: f32,
    zoom: f32,
) -> f32 {
    let Some(slot) = slots.iter().find(|s| s.index == page) else {
        return 0.0;
    };
    let offset = canvas::PAGE_GAP * 0.5 * zoom - slot.rect.min.y * zoom;
    fraction_from_offset(offset, lo, hi)
}

impl SchreibApp {
    /// Ist eine schwebende Ansichtsfläche (Seitenschieber) sichtbar? Dann wird
    /// sie aus dem Stift-Capture ausgespart.
    pub(super) fn view_overlays_shown(&self, ctx: &egui::Context) -> bool {
        let layer = egui::LayerId::new(Order::Foreground, Id::unique("page_scroller"));
        ctx.memory(|m| m.areas().is_visible(&layer))
    }

    /// Schieber zeichnen und bedienen; einmal pro Frame aus `canvas`.
    pub(super) fn page_scroller_ui(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
    ) {
        let now = ctx.input(|i| i.time);
        let offset = self.tab.camera.offset;
        if self.scroller.last_offset.is_some_and(|o| o != offset) {
            self.scroller.last_move = now;
        }
        self.scroller.last_offset = Some(offset);
        if slots.len() < MIN_PAGES || canvas_rect.height() < THUMB_H * 3.0 {
            self.scroller.grab = None;
            return;
        }
        let doc_size = canvas::document_size(slots);
        let (lo, hi) = self.tab.camera.offset_bounds(canvas_rect, doc_size);
        if hi.y - lo.y <= 1.0 {
            // Alles passt auf den Bildschirm: nichts zu springen.
            self.scroller.grab = None;
            return;
        }
        let hit = Rect::from_min_max(
            pos2(
                canvas_rect.max.x - HIT_W - MARGIN,
                canvas_rect.min.y + MARGIN,
            ),
            pos2(canvas_rect.max.x - MARGIN, canvas_rect.max.y - MARGIN),
        );
        // Maus (oder Stift als Maus) in der Nähe holt den Schieber hervor.
        let near = ctx
            .pointer_hover_pos()
            .is_some_and(|p| hit.expand2(vec2(12.0, 0.0)).contains(p));
        let recent = now - self.scroller.last_move < SHOW_SECS;
        let want = recent || near || self.scroller.grab.is_some();
        let id = Id::unique("page_scroller");
        let t_anim = crate::theme::anim_time(ctx);
        let shown = ctx.animate_bool_with_time(id.with("shown"), want, t_anim * 1.5);
        if recent && !near && self.scroller.grab.is_none() {
            // Ausblenden rechtzeitig anstoßen.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(
                (SHOW_SECS - (now - self.scroller.last_move)).max(0.0) + 0.02,
            ));
        }
        if shown <= 0.0 {
            return;
        }
        let track = hit.shrink2(vec2(0.0, 4.0));
        let zoom = self.tab.camera.zoom;
        let view = canvas_rect.height();
        let p = crate::theme::palette(ctx);
        let accent = crate::theme::accent();
        egui::Area::new(id)
            .order(Order::Foreground)
            .fixed_pos(hit.min)
            .constrain(false)
            .interactable(true)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(hit.size(), Sense::drag());
                let f = fraction_from_offset(offset.y, lo.y, hi.y);
                let cy = thumb_center(track, f);
                if resp.drag_started()
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    // Griff getroffen: relativ ziehen; sonst springt er unter den Zeiger.
                    let grab = if (pos.y - cy).abs() <= THUMB_H * 0.6 {
                        pos.y - cy
                    } else {
                        0.0
                    };
                    self.scroller.grab = Some(grab);
                }
                if let (Some(grab), Some(pos)) = (self.scroller.grab, resp.interact_pointer_pos())
                    && resp.dragged()
                {
                    let f = fraction_from_thumb(track, pos.y - grab);
                    self.tab.camera.offset.y = offset_from_fraction(f, lo.y, hi.y);
                    self.scroller.last_move = now;
                }
                if resp.drag_stopped() || !resp.is_pointer_button_down_on() {
                    self.scroller.grab = None;
                }
                let f = fraction_from_offset(self.tab.camera.offset.y, lo.y, hi.y);
                let cy = thumb_center(track, f);
                let dragging = self.scroller.grab.is_some();
                let hovered = resp.hovered() || dragging;
                let w = if hovered { 8.0 } else { 5.0 };
                let x = rect.max.x - 4.0 - w * 0.5;
                let painter = ui.painter();
                // Schiene (dezent) und Griff.
                painter.rect_filled(
                    Rect::from_center_size(pos2(x, track.center().y), vec2(3.0, track.height())),
                    1.5,
                    p.line.gamma_multiply(0.5 * shown),
                );
                let thumb = Rect::from_center_size(pos2(x, cy), vec2(w, THUMB_H));
                let fill = if dragging { accent } else { p.muted };
                painter.rect_filled(thumb, w * 0.5, fill.gamma_multiply(shown));
                if dragging || hovered {
                    let page = page_at_fraction(slots, f, lo.y, hi.y, view, zoom);
                    paint_bubble(ui, pos2(x - 18.0, cy), page + 1, slots.len(), shown);
                }
            });
    }
}

/// Blase mit „Seite / Anzahl“ links neben dem Griff.
fn paint_bubble(ui: &egui::Ui, anchor: Pos2, page: usize, total: usize, alpha: f32) {
    let p = crate::theme::pal(ui);
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::unique("page_scroller_bubble"),
    ));
    let text = format!("{page} / {total}");
    let galley = painter.layout_no_wrap(text, FontId::proportional(15.0), p.ink);
    let size = galley.size() + vec2(24.0, 14.0);
    let rect = Rect::from_min_size(anchor - vec2(size.x, size.y * 0.5), size);
    let shadow = crate::theme::float_shadow(p);
    painter.add(shadow.as_shape(rect, crate::theme::RADIUS_M));
    painter.rect(
        rect,
        crate::theme::RADIUS_M,
        p.bar.gamma_multiply(alpha),
        egui::Stroke::new(1.0, p.line.gamma_multiply(0.6 * alpha)),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        Align2::CENTER_CENTER
            .align_size_within_rect(galley.size(), rect)
            .min,
        galley,
        Color32::PLACEHOLDER,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::Document;
    use ink_core::document::Page;

    fn doc(n: usize) -> Document {
        let mut d = Document::new("t");
        for _ in 1..n {
            d.pages.push(Page::default().into());
        }
        d
    }

    #[test]
    fn offset_and_fraction_roundtrip() {
        let (lo, hi) = (-9000.0, 0.0);
        assert!((fraction_from_offset(0.0, lo, hi)).abs() < 1e-6);
        assert!((fraction_from_offset(-9000.0, lo, hi) - 1.0).abs() < 1e-6);
        assert!((fraction_from_offset(-4500.0, lo, hi) - 0.5).abs() < 1e-6);
        // Außerhalb (Gummiband) wird begrenzt.
        assert!((fraction_from_offset(300.0, lo, hi)).abs() < 1e-6);
        for f in [0.0, 0.25, 0.7, 1.0] {
            let o = offset_from_fraction(f, lo, hi);
            assert!((fraction_from_offset(o, lo, hi) - f).abs() < 1e-5);
        }
        // Kein Scrollweg: immer Anfang.
        assert!(fraction_from_offset(5.0, 3.0, 3.0).abs() < 1e-6);
    }

    #[test]
    fn thumb_and_fraction_roundtrip() {
        let track = Rect::from_min_size(pos2(0.0, 100.0), vec2(30.0, 600.0));
        assert!((thumb_center(track, 0.0) - (100.0 + THUMB_H * 0.5)).abs() < 1e-4);
        assert!((thumb_center(track, 1.0) - (700.0 - THUMB_H * 0.5)).abs() < 1e-4);
        for f in [0.0, 0.1, 0.5, 0.93, 1.0] {
            let y = thumb_center(track, f);
            assert!((fraction_from_thumb(track, y) - f).abs() < 1e-5);
        }
        assert!(fraction_from_thumb(track, -50.0).abs() < 1e-6);
        assert!((fraction_from_thumb(track, 5000.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn page_and_slider_position_match_for_long_document() {
        let d = doc(500);
        let slots = canvas::layout_pages(&d);
        let size = canvas::document_size(&slots);
        let cam = canvas::Camera {
            offset: Vec2::ZERO,
            zoom: 0.8,
        };
        let c = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 900.0));
        let (lo, hi) = cam.offset_bounds(c, size);
        // Anfang und Ende.
        assert_eq!(page_at_fraction(&slots, 0.0, lo.y, hi.y, 900.0, 0.8), 0);
        assert_eq!(page_at_fraction(&slots, 1.0, lo.y, hi.y, 900.0, 0.8), 499);
        // Springen zu einer Seite und zurück ergibt dieselbe Seite.
        for page in [1, 17, 250, 498] {
            let f = fraction_for_page(&slots, page, lo.y, hi.y, 0.8);
            let got = page_at_fraction(&slots, f, lo.y, hi.y, 900.0, 0.8);
            assert_eq!(got, page, "Seite {page}, Anteil {f}");
        }
        // Monoton: weiter unten nie eine frühere Seite.
        let mut last = 0;
        for k in 0..=100 {
            let page = page_at_fraction(&slots, k as f32 / 100.0, lo.y, hi.y, 900.0, 0.8);
            assert!(page >= last);
            last = page;
        }
    }
}
