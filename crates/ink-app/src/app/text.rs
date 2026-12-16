//! Textfelder: mit dem Text-Werkzeug auf die Seite tippen, schreiben, fertig.
//!
//! Bearbeitet wird in einem egui-Textfeld über der Seite. Beim Abschließen
//! werden die umbrochenen Zeilen mitgespeichert, damit Anzeige und Export
//! dieselben Zeilen haben. Verschieben, Skalieren, Drehen und Umfärben
//! übernimmt das Lasso.

use super::SchreibApp;
use crate::canvas::PageSlot;
use egui::{Color32, FontId, Pos2, Rect, vec2};
use ink_core::document::{Item, Page, TextItem};
use ink_core::geom::Affine;
use ink_core::history::{Change, Transaction};
use ink_core::{ItemId, Point, Rgba};

/// Umbruchbreite neuer Textfelder (Punkt).
const DEFAULT_WIDTH: f32 = 260.0;
/// Höhe einer egui-Textzeile relativ zur Schriftgröße (Ubuntu Light).
const ROW_FACTOR: f32 = 1.17;

/// Textfeld in Bearbeitung.
pub(crate) struct TextEditing {
    page: usize,
    /// Bearbeitetes vorhandenes Feld (`None` = neues Feld).
    existing: Option<TextItem>,
    pub(crate) buffer: String,
    pub(crate) font_size: f32,
    pub(crate) color: Rgba,
    width: f32,
    placement: Affine,
    lines: Vec<String>,
    focus: bool,
}

fn to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Zeichnet die Textfelder einer Seite (außer `skip`). `to_screen` bildet
/// Seitenpunkte auf den Bildschirm ab, `zoom` ist Bildschirmpunkte pro Seitenpunkt.
pub(crate) fn paint_page_text(
    painter: &egui::Painter,
    page: &Page,
    zoom: f32,
    skip: Option<ItemId>,
    to_screen: impl Fn(Point) -> Pos2,
) {
    for item in page.visible_items() {
        let Item::Text(t) = item else { continue };
        if Some(t.id) == skip {
            continue;
        }
        let mut bb = Rect::NOTHING;
        for c in t.corners() {
            bb.extend_with(to_screen(c));
        }
        if !bb.intersects(painter.clip_rect()) {
            continue;
        }
        let scale = t.placement.mean_scale() * zoom;
        let size = t.font_size * scale;
        if size < 1.0 {
            continue;
        }
        let angle = t.placement.b.atan2(t.placement.a);
        let color = to_color32(t.color);
        let lh = t.line_height();
        let offset = (lh - t.font_size * ROW_FACTOR) * 0.5;
        let lines: Vec<&str> = if t.lines.is_empty() {
            t.text.lines().collect()
        } else {
            t.lines.iter().map(String::as_str).collect()
        };
        for (i, line) in lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let pos = to_screen(t.placement.apply(Point::new(0.0, i as f32 * lh + offset)));
            let galley =
                painter.layout_no_wrap((*line).to_owned(), FontId::proportional(size), color);
            painter.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(angle));
        }
    }
}

/// Zeilen, wie egui den Text bei `width` umbricht.
fn wrap_lines(ctx: &egui::Context, text: &str, font_size: f32, width: f32) -> Vec<String> {
    let galley = ctx.fonts_mut(|f| {
        f.layout(
            text.to_owned(),
            FontId::proportional(font_size),
            Color32::BLACK,
            width,
        )
    });
    galley
        .rows
        .iter()
        .map(|r| r.glyphs.iter().map(|g| g.chr).collect::<String>())
        .collect()
}

impl SchreibApp {
    /// ID des Feldes, das gerade bearbeitet wird (wird dann nicht normal gezeichnet).
    pub(crate) fn editing_text_id(&self) -> Option<ItemId> {
        self.text_edit
            .as_ref()
            .and_then(|e| e.existing.as_ref().map(|t| t.id))
    }

    /// Tippen mit dem Text-Werkzeug: vorhandenes Feld bearbeiten oder neues anlegen.
    pub(crate) fn text_down(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) {
        self.commit_stroke();
        self.end_erase();
        let Some((page_idx, pt)) = self.tab.camera.hit_page(canvas, slots, screen) else {
            self.commit_text();
            return;
        };
        // Tippen in das gerade bearbeitete Feld: weiter schreiben.
        if let Some(e) = &self.text_edit
            && e.page == page_idx
        {
            let mut current = TextItem::new(
                String::new(),
                e.lines.clone(),
                e.font_size,
                e.color,
                e.width,
                Point::ZERO,
            );
            current.placement = e.placement;
            if current.contains(pt) {
                if let Some(e) = &mut self.text_edit {
                    e.focus = true;
                }
                return;
            }
        }
        self.commit_text();
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let hit = page
            .visible_items()
            .filter_map(|it| match it {
                Item::Text(t) if t.contains(pt) => Some(t.clone()),
                _ => None,
            })
            .last();
        let (pw, _) = page.size.dimensions();
        self.text_edit = Some(match hit {
            Some(t) => TextEditing {
                page: page_idx,
                buffer: t.text.clone(),
                font_size: t.font_size,
                color: t.color,
                width: t.width,
                placement: t.placement,
                lines: t.lines.clone(),
                existing: Some(t),
                focus: true,
            },
            None => {
                let size = self.settings.text_size;
                let width = DEFAULT_WIDTH.min(pw - pt.x - 12.0).max(60.0);
                TextEditing {
                    page: page_idx,
                    existing: None,
                    buffer: String::new(),
                    font_size: size,
                    color: self.settings.text_color,
                    width,
                    // Tippen = Mitte der ersten Zeile.
                    placement: Affine::translate(Point::new(
                        pt.x,
                        pt.y - size * TextItem::LINE_HEIGHT * 0.5,
                    )),
                    lines: Vec::new(),
                    focus: true,
                }
            }
        });
    }

    /// Bearbeitung abschließen: einfügen, ändern oder (leer) löschen – ein Undo-Schritt.
    pub(crate) fn commit_text(&mut self) {
        let Some(e) = self.text_edit.take() else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(e.page) else {
            return;
        };
        let text = e.buffer.trim_end().to_owned();
        let mut lines = e.lines.clone();
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
        let new = TextItem {
            id: ItemId::new(),
            text: text.clone(),
            lines,
            font_size: e.font_size,
            color: e.color,
            width: e.width,
            placement: e.placement,
        };
        // Position des vorhandenen Feldes suchen.
        let place = e.existing.as_ref().and_then(|old| {
            page.layers.iter().find_map(|l| {
                l.items
                    .iter()
                    .position(|it| it.id() == old.id)
                    .map(|at| (l.id, at))
            })
        });
        let change = match (&e.existing, place) {
            (Some(old), Some((layer, at))) => {
                if text.trim().is_empty() {
                    Change::RemoveItems {
                        page: page.id,
                        layer,
                        at,
                        items: vec![Item::Text(old.clone())],
                    }
                } else if old.text == text && old.color == e.color && old.font_size == e.font_size {
                    return;
                } else {
                    Change::ReplaceItem {
                        page: page.id,
                        layer,
                        at,
                        old: Item::Text(old.clone()),
                        new: Item::Text(new.clone()),
                    }
                }
            }
            _ => {
                if text.trim().is_empty() {
                    return;
                }
                let Some(layer) = page.layers.last() else {
                    return;
                };
                Change::InsertItems {
                    page: page.id,
                    layer: layer.id,
                    at: layer.items.len(),
                    items: vec![Item::Text(new.clone())],
                }
            }
        };
        match self
            .tab
            .history
            .execute(&mut self.tab.doc, Transaction::new(vec![change]))
        {
            Ok(pages) => {
                self.invalidate(&pages);
                self.tab.dirty = true;
            }
            Err(err) => {
                self.set_status(format!("Text konnte nicht gespeichert werden: {err}"), true)
            }
        }
    }

    /// Farbe aus der Farbleiste: neues/bearbeitetes Textfeld.
    pub(crate) fn set_text_color(&mut self, c: Rgba) {
        self.settings.text_color = c;
        self.settings_changed();
        if let Some(e) = &mut self.text_edit {
            e.color = c;
        }
    }

    pub(crate) fn set_text_size(&mut self, size: f32) {
        self.settings.text_size = size;
        self.settings_changed();
        if let Some(e) = &mut self.text_edit {
            e.font_size = size;
        }
    }

    /// Eingabefeld über der Seite (unverdreht), solange ein Text bearbeitet wird.
    pub(crate) fn text_overlay(&mut self, ctx: &egui::Context, canvas: Rect, slots: &[PageSlot]) {
        let Some(e) = &mut self.text_edit else {
            return;
        };
        let Some(slot) = slots.get(e.page) else {
            return;
        };
        let zoom = self.tab.camera.zoom;
        let scale = e.placement.mean_scale() * zoom;
        let origin = e.placement.apply(Point::ZERO);
        let pos = self
            .tab
            .camera
            .doc_to_screen(canvas, slot.rect.min + vec2(origin.x, origin.y));
        let width = (e.width * scale).max(40.0);
        let font = FontId::proportional((e.font_size * scale).max(4.0));
        let color = to_color32(e.color);
        let lh = e.font_size * TextItem::LINE_HEIGHT * scale;
        let accent = crate::theme::accent();
        let area = egui::Area::new(egui::Id::unique("textfeld"))
            .fixed_pos(pos)
            .order(egui::Order::Foreground)
            .constrain(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // Zeilenabstand wie in der Anzeige (Ubuntu-Zeilen sind niedriger).
                ui.style_mut().spacing.interact_size.y = 0.0;
                let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                    let mut job = egui::text::LayoutJob::simple(
                        buf.as_str().to_owned(),
                        font.clone(),
                        color,
                        wrap,
                    );
                    job.sections.iter_mut().for_each(|s| {
                        s.format.line_height = Some(lh);
                    });
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let resp = ui.add(
                    egui::TextEdit::multiline(&mut e.buffer)
                        .font(font.clone())
                        .text_color(color)
                        .desired_width(width)
                        .desired_rows(1)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .layouter(&mut layouter)
                        .hint_text("Text eingeben …"),
                );
                let r = resp.rect.expand(4.0);
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    egui::Stroke::new(1.4, accent),
                    egui::StrokeKind::Outside,
                );
                if e.focus {
                    resp.request_focus();
                    e.focus = false;
                }
                resp
            });
        let resp = area.inner;
        e.lines = wrap_lines(ctx, &e.buffer, e.font_size, e.width);
        // Esc oder Klick daneben (Maus) beendet die Bearbeitung.
        if resp.lost_focus() {
            self.commit_text();
        }
    }
}
