//! Abdeckstift: Überstreichen legt ein Klebeband über die Fläche. Beim
//! Lernen wird nach dem Aufdecken Richtig/Falsch gezählt (Statistik je
//! Dokument in `Document::learn`).

use super::{InputSource, SchreibApp};
use crate::canvas::PageSlot;
use crate::settings::Tool;
use egui::{Color32, Pos2, Rect, Stroke, vec2};
use ink_core::document::{Item, TextItem};
use ink_core::{ItemId, Point, Rgba};

/// Farbe der Klebebänder (wie „Abdecken“ in der Auswahlleiste).
pub(super) const TAPE_COLOR: Rgba = Rgba::rgb(0x8E, 0xC5, 0xE8);
/// Bandbreite des Abdeckstifts (Seitenpunkte): Voreinstellung und Grenzen.
const DEFAULT_THICKNESS: f32 = 22.0;
const THICKNESS_RANGE: std::ops::RangeInclusive<f32> = 8.0..=80.0;

/// Laufendes Überstreichen.
pub(super) struct CoverDrag {
    source: InputSource,
    pointer_id: u64,
    page: usize,
    path: Vec<Point>,
}

/// Zustand von Abdeckstift und Abfrage (nur Sitzung).
pub(crate) struct CoverState {
    drag: Option<CoverDrag>,
    /// Bandbreite in Seitenpunkten.
    pub(crate) thickness: f32,
    /// Zuletzt aufgedecktes Klebeband, das noch beantwortet werden kann.
    pending: Option<(usize, ItemId)>,
}

impl Default for CoverState {
    fn default() -> Self {
        Self {
            drag: None,
            thickness: DEFAULT_THICKNESS,
            pending: None,
        }
    }
}

impl SchreibApp {
    /// Abdeckstift setzt auf (`true` = Eingabe verbraucht).
    pub(super) fn cover_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) -> bool {
        // Neben der Seite: Eingabe trotzdem verbrauchen, damit kein Strich entsteht.
        let Some((page, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            return true;
        };
        self.cover.drag = Some(CoverDrag {
            source,
            pointer_id,
            page,
            path: vec![pt],
        });
        true
    }

    pub(super) fn cover_dragging(&self, source: InputSource, pointer_id: u64) -> bool {
        self.cover
            .drag
            .as_ref()
            .is_some_and(|d| d.source == source && d.pointer_id == pointer_id)
    }

    pub(super) fn cover_move(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) {
        let Some(d) = &mut self.cover.drag else {
            return;
        };
        if let Some(slot) = slots.get(d.page) {
            d.path
                .push(self.tab.camera.page_point(canvas, slot, screen));
        }
    }

    /// Absetzen: Klebeband über die überstrichene Fläche legen.
    pub(super) fn cover_up(&mut self) {
        let Some(d) = self.cover.drag.take() else {
            return;
        };
        // Bloßes Antippen legt kein Band.
        if ink_core::learn::is_tap(&d.path) {
            return;
        }
        let Some(r) = ink_core::learn::cover_rect(&d.path, self.cover.thickness) else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(d.page) else {
            return;
        };
        let tape = Item::Text(TextItem::tape_over(r, TAPE_COLOR));
        if let Some((tx, _)) = ink_core::selection::paste_items(page, &[tape], Point::ZERO) {
            self.apply(tx, "Abdecken");
        }
    }

    /// Ein Klebeband wurde aufgedeckt: Richtig/Falsch anbieten.
    pub(super) fn cover_revealed(&mut self, page: usize, id: ItemId) {
        self.cover.pending = Some((page, id));
    }

    /// Richtig/Falsch-Knöpfe sichtbar (werden aus dem Stift-Capture ausgespart).
    pub(super) fn cover_floating(&self) -> bool {
        self.cover.pending.is_some() || self.settings.tool == Tool::Cover
    }

    /// Antwort zählen (kein Undo-Schritt, wird mit dem Dokument gespeichert).
    pub(crate) fn record_answer(&mut self, id: ItemId, right: bool) {
        self.tab
            .doc
            .learn
            .get_or_insert_with(Default::default)
            .record(id, right);
        self.tab.dirty = true;
        self.tab.last_change = std::time::Instant::now();
        self.cover.pending = None;
    }

    pub(crate) fn reset_learn_stats(&mut self) {
        if self.tab.doc.learn.take().is_some() {
            self.tab.dirty = true;
            self.tab.last_change = std::time::Instant::now();
        }
        self.cover.pending = None;
        self.set_status("Lernstatistik zurückgesetzt", false);
    }

    /// Nur die zuletzt falsch beantworteten Klebebänder zudecken.
    pub(crate) fn cover_wrong_tapes(&mut self) {
        self.reveal_all_tapes();
        let wrong: Vec<ItemId> = self
            .tab
            .doc
            .learn
            .as_ref()
            .map(|s| s.last_wrong().collect())
            .unwrap_or_default();
        let mut n = 0;
        for id in wrong {
            if self.revealed_tapes.remove(&id) {
                n += 1;
            }
        }
        self.cover.pending = None;
        self.set_status(
            format!("{n} falsch beantwortete Klebebänder zugedeckt"),
            false,
        );
    }

    pub(super) fn clear_cover_pending(&mut self) {
        self.cover.pending = None;
    }

    /// Vorschau beim Überstreichen, Leiste des Abdeckstifts und Richtig/Falsch-Knöpfe.
    pub(super) fn cover_overlay(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[PageSlot],
    ) {
        if self.settings.tool == Tool::Cover {
            self.cover_bar(ctx);
        }
        let doc_rect = |page: usize, r: ink_core::Rect| -> Option<Rect> {
            let slot = slots.get(page)?;
            let o = slot.rect.min;
            Some(Rect::from_min_max(
                self.tab
                    .camera
                    .doc_to_screen(canvas, o + vec2(r.min.x, r.min.y)),
                self.tab
                    .camera
                    .doc_to_screen(canvas, o + vec2(r.max.x, r.max.y)),
            ))
        };
        if let Some(d) = &self.cover.drag
            && let Some(r) = ink_core::learn::cover_rect(&d.path, self.cover.thickness)
            && let Some(s) = doc_rect(d.page, r)
        {
            let c = crate::toolbar::to_color32(TAPE_COLOR);
            painter.rect_filled(s, 2.0, c.gamma_multiply(0.55));
            painter.rect_stroke(s, 2.0, Stroke::new(1.5, c), egui::StrokeKind::Inside);
        }
        // Richtig/Falsch unter dem zuletzt aufgedeckten Klebeband.
        let Some((page, id)) = self.cover.pending else {
            return;
        };
        let tape = self.tab.doc.pages.get(page).and_then(|p| {
            p.visible_items().find_map(|it| match it {
                Item::Text(t) if t.id == id && t.tape => Some(t.fill_corners()),
                _ => None,
            })
        });
        // Klebeband gelöscht oder wieder zugedeckt: Abfrage beenden.
        let (Some(corners), true) = (tape, self.revealed_tapes.contains(&id)) else {
            self.cover.pending = None;
            return;
        };
        let mut bb = ink_core::Rect::new(corners[0], corners[0]);
        for c in corners {
            bb = ink_core::Rect::new(
                Point::new(bb.min.x.min(c.x), bb.min.y.min(c.y)),
                Point::new(bb.max.x.max(c.x), bb.max.y.max(c.y)),
            );
        }
        let Some(s) = doc_rect(page, bb) else {
            return;
        };
        if !s.intersects(canvas) {
            return;
        }
        let at = Pos2::new(
            s.center().x.clamp(canvas.min.x + 90.0, canvas.max.x - 90.0),
            (s.max.y + 6.0).clamp(canvas.min.y, canvas.max.y - 50.0),
        );
        let p = crate::theme::palette(ctx);
        let mut answer = None;
        egui::Area::new(egui::Id::unique("abdeckstift_antwort"))
            .fixed_pos(at)
            .pivot(egui::Align2::CENTER_TOP)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::theme::float_frame(p)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let green = Color32::from_rgb(0x2E, 0x7D, 0x32);
                            let red = Color32::from_rgb(0xC6, 0x28, 0x28);
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("✔ Gewusst").color(green),
                                    )
                                    .min_size(vec2(84.0, 32.0)),
                                )
                                .clicked()
                            {
                                answer = Some(true);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("× Nicht gewusst").color(red),
                                    )
                                    .min_size(vec2(84.0, 32.0)),
                                )
                                .clicked()
                            {
                                answer = Some(false);
                            }
                        });
                    });
            });
        if let Some(right) = answer {
            self.record_answer(id, right);
        }
    }

    /// Schwebende Leiste, solange der Abdeckstift aktiv ist.
    fn cover_bar(&mut self, ctx: &egui::Context) {
        let p = crate::theme::palette(ctx);
        let mut done = false;
        let bar = egui::Area::new(egui::Id::unique("abdeckstift_leiste"))
            .anchor(egui::Align2::CENTER_BOTTOM, self.bottom.offset(24.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::theme::float_frame(p)
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong("Abdeckstift");
                            ui.label(
                                egui::RichText::new("über Text streichen – Antippen deckt auf")
                                    .small()
                                    .weak(),
                            );
                            ui.separator();
                            ui.label("Breite");
                            ui.add(
                                crate::theme::slider(&mut self.cover.thickness, THICKNESS_RANGE)
                                    .suffix(" pt")
                                    .max_decimals(0),
                            );
                            ui.separator();
                            if ui.button("Fertig").clicked() {
                                done = true;
                            }
                        });
                    });
            });
        self.bottom.add(ctx, bar.response.rect.top());
        if done {
            self.set_tool(Tool::Pen);
        }
    }

    /// Einträge im Untermenü „Lernen“: Abdeckstift und Statistik.
    pub(super) fn cover_menu_items(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        if ui
            .button("Abdeckstift")
            .on_hover_text("Über Text streichen legt ein Klebeband darüber")
            .clicked()
        {
            self.set_tool(Tool::Cover);
            close = true;
        }
        ui.separator();
        let summary = self
            .tab
            .doc
            .learn
            .as_ref()
            .map_or_else(|| "Noch keine Antworten".to_owned(), |s| s.summary());
        ui.label(egui::RichText::new("Statistik dieser Notiz").small().weak());
        ui.label(summary);
        let has = self.tab.doc.learn.as_ref().is_some_and(|s| !s.is_empty());
        if ui
            .add_enabled(has, egui::Button::new("Nicht Gewusstes zudecken"))
            .clicked()
        {
            self.cover_wrong_tapes();
            close = true;
        }
        if ui
            .add_enabled(has, egui::Button::new("Statistik zurücksetzen"))
            .clicked()
        {
            self.reset_learn_stats();
            close = true;
        }
        close
    }
}
