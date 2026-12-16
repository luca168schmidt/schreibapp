//! Text im PDF auswählen, kopieren und markieren (Werkzeug „PDF-Text“).
//!
//! Die Zeichen einer PDF-Seite (mit Boxen) holt der PDF-Dienst einmal im
//! Hintergrund (`PdfView::page_chars`). Der Stift zieht die Auswahl von
//! Zeichen zu Zeichen; danach erscheint über der Auswahl eine kleine Leiste
//! (Popover-Optik): Kopieren, Markieren, Unterstreichen, Durchstreichen,
//! Wellig, Farbe. Markierungen werden als Striche mit Zusatzangabe angelegt
//! (siehe `ink_core::annot`), ein Undo-Schritt je Markierung.

use super::{InputSource, SchreibApp};
use crate::canvas::PageSlot;
use crate::settings::Tool;
use egui::{Pos2, Rect, vec2};
use ink_core::Rgba;
use ink_core::annot::{self, MarkupKind};
use ink_core::document::Item;
use ink_core::history::{Change, Transaction};
use ink_pdf::text;

/// Farben für Markierungen (Textmarker halbtransparent, Linien deckend).
pub(crate) const MARKUP_COLORS: [Rgba; 5] = [
    Rgba::rgb(0xFF, 0xD6, 0x00),
    Rgba::rgb(0x4C, 0xD9, 0x64),
    Rgba::rgb(0x4F, 0xA3, 0xFF),
    Rgba::rgb(0xFF, 0x6B, 0xC1),
    Rgba::rgb(0xE5, 0x39, 0x35),
];

/// Größte Entfernung (Seitenpunkte), in der ein Aufsetzen noch ein Zeichen trifft.
const START_TOLERANCE: f32 = 10.0;

/// Laufendes Ziehen einer Textauswahl.
struct TextDrag {
    source: InputSource,
    pointer_id: u32,
    page: usize,
    anchor: usize,
}

/// Ausgewählter PDF-Text: Seite und Zeichen `a..=b` (beliebige Reihenfolge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TextSel {
    pub(crate) page: usize,
    pub(crate) a: usize,
    pub(crate) b: usize,
}

#[derive(Default)]
pub(crate) struct PdfTextState {
    drag: Option<TextDrag>,
    pub(crate) sel: Option<TextSel>,
    /// Gewählte Markierungsfarbe (Index in [`MARKUP_COLORS`]).
    pub(crate) color: usize,
    /// Zuletzt als Bild kopierter Bereich (Geste), zum Einfügen in Originalgröße.
    pub(crate) area: Option<super::pdf_gesture::AreaCopy>,
    /// Breite (Punkte) des Bereichs, der gerade gerendert wird.
    pub(crate) area_width_pt: Option<f32>,
}

impl SchreibApp {
    /// Stift/Maus setzt mit dem Werkzeug „PDF-Text“ auf.
    pub(super) fn pdf_text_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u32,
    ) {
        self.pdf_text.sel = None;
        self.pdf_text.drag = None;
        let Some((page, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            return;
        };
        if self
            .tab
            .doc
            .pages
            .get(page)
            .is_none_or(|p| p.background.pdf().is_none())
        {
            self.set_status("Diese Seite hat keinen PDF-Text", false);
            return;
        }
        let Some(chars) = self.pdf.page_chars(&self.tab.doc, page) else {
            self.set_status("PDF-Text wird gelesen … gleich nochmal versuchen", false);
            return;
        };
        if chars.is_empty() {
            self.set_status(
                "Auf dieser Seite gibt es keinen auswählbaren Text (eingescannt?)",
                false,
            );
            return;
        }
        let tol = START_TOLERANCE.max(6.0 / self.tab.camera.zoom.max(0.05));
        let Some(i) = text::char_at(&chars, pt.x, pt.y, tol) else {
            return;
        };
        self.pdf_text.drag = Some(TextDrag {
            source,
            pointer_id,
            page,
            anchor: i,
        });
        self.pdf_text.sel = Some(TextSel { page, a: i, b: i });
    }

    /// Gehört die Eingabe zur laufenden Textauswahl?
    pub(super) fn pdf_text_dragging(&self, source: InputSource, pointer_id: u32) -> bool {
        self.pdf_text
            .drag
            .as_ref()
            .is_some_and(|d| d.source == source && d.pointer_id == pointer_id)
    }

    pub(crate) fn pdf_text_move(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) {
        let Some(d) = &self.pdf_text.drag else {
            return;
        };
        let (page, anchor) = (d.page, d.anchor);
        let Some(slot) = slots.get(page) else {
            return;
        };
        let pt = self.tab.camera.page_point(canvas, slot, screen);
        let Some(chars) = self.pdf.page_chars(&self.tab.doc, page) else {
            return;
        };
        if let Some(i) = text::char_at(&chars, pt.x, pt.y, f32::INFINITY) {
            self.pdf_text.sel = Some(TextSel {
                page,
                a: anchor,
                b: i,
            });
        }
    }

    pub(crate) fn pdf_text_up(&mut self) {
        self.pdf_text.drag = None;
    }

    /// Text und Zeilenrechtecke der Auswahl.
    fn selection_parts(&mut self) -> Option<(usize, String, Vec<[f32; 4]>)> {
        let sel = self.pdf_text.sel?;
        let chars = self.pdf.page_chars(&self.tab.doc, sel.page)?;
        let range = text::ordered(sel.a, sel.b);
        let s = text::text_of(&chars, range.clone());
        let rects = text::line_rects(&chars, range);
        Some((sel.page, s, rects))
    }

    /// Ausgewählten Text in die Zwischenablage.
    pub(crate) fn copy_pdf_text(&mut self, ctx: &egui::Context) {
        let Some((_, s, _)) = self.selection_parts() else {
            return;
        };
        if s.is_empty() {
            self.set_status("Kein Text ausgewählt", false);
            return;
        }
        let n = s.chars().count();
        ctx.copy_text(s);
        self.clip_watch.last_own_copy = Some(std::time::Instant::now());
        self.set_status(format!("Text kopiert ({n} Zeichen)"), false);
    }

    /// Auswahl markieren/unterstreichen/… (ein Undo-Schritt).
    pub(crate) fn markup_selection(&mut self, kind: MarkupKind) {
        let Some((page, s, rects)) = self.selection_parts() else {
            return;
        };
        if self.add_markup(page, kind, &rects, &s) {
            self.pdf_text.sel = None;
        }
    }

    /// Legt die Striche einer Markierung über `rects` an. `true` bei Erfolg.
    pub(crate) fn add_markup(
        &mut self,
        page: usize,
        kind: MarkupKind,
        rects: &[[f32; 4]],
        s: &str,
    ) -> bool {
        let color = MARKUP_COLORS
            .get(self.pdf_text.color)
            .copied()
            .unwrap_or(MARKUP_COLORS[0]);
        let strokes = annot::markup_strokes(kind, rects, color, s);
        if strokes.is_empty() {
            self.set_status("Kein Text ausgewählt", false);
            return false;
        }
        let Some(p) = self.tab.doc.pages.get(page) else {
            return false;
        };
        let (page_id, layer) = match p.layers.last() {
            Some(l) => (p.id, l),
            None => return false,
        };
        let change = Change::InsertItems {
            page: page_id,
            layer: layer.id,
            at: layer.items.len(),
            items: strokes.into_iter().map(Item::Stroke).collect(),
        };
        self.apply(Transaction::new(vec![change]), kind.verb());
        self.set_status(format!("{}: „{}“", kind.label(), short(s)), false);
        true
    }

    /// Auswahl hervorheben, Leiste zeigen; Zeichen sichtbarer PDF-Seiten
    /// vorab anfordern, solange Werkzeug oder Gesten aktiv sind.
    pub(crate) fn pdf_text_overlay(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[PageSlot],
    ) {
        let wants_text = self.settings.tool == Tool::PdfText || self.settings.pdf_gestures;
        if wants_text && self.pdf.available() {
            for slot in slots {
                let r = Rect::from_min_max(
                    self.tab.camera.doc_to_screen(canvas, slot.rect.min),
                    self.tab.camera.doc_to_screen(canvas, slot.rect.max),
                );
                if r.intersects(canvas) {
                    let _ = self.pdf.page_chars(&self.tab.doc, slot.index);
                }
            }
        }
        if self.settings.tool != Tool::PdfText && self.pdf_text.drag.is_none() {
            self.pdf_text.sel = None;
        }
        if self.pdf_text.sel.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.pdf_text.sel = None;
            self.pdf_text.drag = None;
        }
        let Some(sel) = self.pdf_text.sel else {
            return;
        };
        let Some(slot) = slots.get(sel.page) else {
            self.pdf_text.sel = None;
            return;
        };
        let Some(chars) = self.pdf.page_chars(&self.tab.doc, sel.page) else {
            return;
        };
        let rects = text::line_rects(&chars, text::ordered(sel.a, sel.b));
        let z = self.tab.camera.zoom;
        let origin = self.tab.camera.doc_to_screen(canvas, slot.rect.min);
        let to_screen = |r: &[f32; 4]| {
            Rect::from_min_max(
                Pos2::new(origin.x + r[0] * z, origin.y + r[1] * z),
                Pos2::new(origin.x + r[2] * z, origin.y + r[3] * z),
            )
        };
        let fill = crate::theme::accent().gamma_multiply(0.28);
        let mut bounds = Rect::NOTHING;
        for r in &rects {
            let sr = to_screen(r);
            painter.rect_filled(sr, 1.5, fill);
            bounds = bounds.union(sr);
        }
        if self.pdf_text.drag.is_none() && bounds.is_positive() {
            self.pdf_text_bar(ctx, canvas, bounds);
        }
    }

    /// Leiste über der Auswahl (bzw. darunter, wenn oben kein Platz ist).
    fn pdf_text_bar(&mut self, ctx: &egui::Context, canvas: Rect, sel: Rect) {
        const BAR_H: f32 = 44.0;
        let above = sel.min.y - BAR_H - 10.0 > canvas.min.y;
        let (pivot, y) = if above {
            (egui::Align2::CENTER_BOTTOM, sel.min.y - 10.0)
        } else {
            (egui::Align2::CENTER_TOP, sel.max.y + 10.0)
        };
        let pos = Pos2::new(sel.center().x, y);
        let pal = crate::theme::palette(ctx);
        let mut action: Option<Option<MarkupKind>> = None;
        let mut color = self.pdf_text.color;
        egui::Area::new(egui::Id::unique("pdf_text_leiste"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain_to(canvas.shrink(8.0))
            .show(ctx, |ui| {
                crate::theme::float_frame(pal)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if crate::theme::icon_button(ui, crate::theme::Icon::Copy, false)
                                .on_hover_text("Text kopieren")
                                .clicked()
                            {
                                action = Some(None);
                            }
                            crate::theme::divider(ui);
                            for kind in MarkupKind::ALL {
                                if markup_button(ui, kind, MARKUP_COLORS[color])
                                    .on_hover_text(kind.verb())
                                    .clicked()
                                {
                                    action = Some(Some(kind));
                                }
                            }
                            crate::theme::divider(ui);
                            for (i, c) in MARKUP_COLORS.iter().enumerate() {
                                if crate::theme::color_dot(ui, to_color32(*c), i == color, 26.0)
                                    .clicked()
                                {
                                    color = i;
                                }
                            }
                        });
                    });
            });
        self.pdf_text.color = color;
        match action {
            Some(None) => self.copy_pdf_text(ctx),
            Some(Some(kind)) => self.markup_selection(kind),
            None => {}
        }
    }
}

fn to_color32(c: Rgba) -> egui::Color32 {
    egui::Color32::from_rgb(c.r, c.g, c.b)
}

/// Knopf mit einem gezeichneten „ab“ und der Markierungsart darüber/darunter.
fn markup_button(ui: &mut egui::Ui, kind: MarkupKind, color: Rgba) -> egui::Response {
    let size = vec2(36.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let pal = crate::theme::pal(ui);
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, crate::theme::RADIUS_S, pal.hover_tint);
    }
    let c = rect.center();
    let fg = pal.ink;
    let font = egui::FontId::proportional(15.0);
    let galley = ui.painter().layout_no_wrap("ab".to_owned(), font, fg);
    let text_rect = Rect::from_center_size(c, galley.size());
    let col = to_color32(color);
    let p = ui.painter();
    match kind {
        MarkupKind::Highlight => {
            p.rect_filled(
                text_rect.expand2(vec2(3.0, 0.0)),
                2.0,
                col.gamma_multiply(0.55),
            );
        }
        MarkupKind::Underline => {
            let y = text_rect.max.y;
            p.line_segment(
                [Pos2::new(text_rect.min.x, y), Pos2::new(text_rect.max.x, y)],
                egui::Stroke::new(1.8, col),
            );
        }
        MarkupKind::Strikeout => {
            let y = text_rect.center().y + 1.0;
            p.line_segment(
                [
                    Pos2::new(text_rect.min.x - 2.0, y),
                    Pos2::new(text_rect.max.x + 2.0, y),
                ],
                egui::Stroke::new(1.8, col),
            );
        }
        MarkupKind::Squiggly => {
            let y = text_rect.max.y;
            let mut pts = Vec::new();
            let mut x = text_rect.min.x;
            let mut up = true;
            while x <= text_rect.max.x {
                pts.push(Pos2::new(x, if up { y - 1.5 } else { y + 1.5 }));
                x += 3.0;
                up = !up;
            }
            p.add(egui::Shape::line(pts, egui::Stroke::new(1.5, col)));
        }
    }
    p.galley(text_rect.min, galley, fg);
    resp
}

/// Gekürzter Text für Meldungen.
fn short(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > 40 {
        format!("{} …", one.chars().take(40).collect::<String>())
    } else {
        one
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_for_status() {
        assert_eq!(short("  Hallo\n Welt "), "Hallo Welt");
        let long = "a".repeat(60);
        assert_eq!(short(&long).chars().count(), 42);
    }
}
