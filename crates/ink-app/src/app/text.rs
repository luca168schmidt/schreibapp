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
    revealed: Option<&std::collections::HashSet<ItemId>>,
    to_screen: impl Fn(Point) -> Pos2,
) {
    for item in page.visible_items() {
        let Item::Text(t) = item else { continue };
        if Some(t.id) == skip {
            continue;
        }
        let mut bb = Rect::NOTHING;
        for c in t.fill_corners() {
            bb.extend_with(to_screen(c));
        }
        if !bb.intersects(painter.clip_rect()) {
            continue;
        }
        if let Some(fill) = t.fill {
            let pts: Vec<Pos2> = t.fill_corners().iter().map(|&c| to_screen(c)).collect();
            if t.tape {
                let open = revealed.is_some_and(|r| r.contains(&t.id));
                paint_tape(painter, &pts, to_color32(fill), open, zoom);
                continue;
            }
            // Haftnotiz: leichter Schatten, dann die Fläche.
            let shadow: Vec<Pos2> = pts
                .iter()
                .map(|p| *p + vec2(0.0, 2.0 * zoom.min(2.0)))
                .collect();
            painter.add(egui::Shape::convex_polygon(
                shadow,
                Color32::from_black_alpha(28),
                egui::Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                pts,
                to_color32(fill),
                egui::Stroke::NONE,
            ));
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

/// Klebeband: zugedeckt deckend mit Schrägstreifen, aufgedeckt nur als gestrichelter Rahmen.
fn paint_tape(painter: &egui::Painter, pts: &[Pos2], fill: Color32, open: bool, zoom: f32) {
    if pts.len() != 4 {
        return;
    }
    if open {
        painter.add(egui::Shape::convex_polygon(
            pts.to_vec(),
            fill.gamma_multiply(0.12),
            egui::Stroke::NONE,
        ));
        let mut ring = pts.to_vec();
        ring.push(pts[0]);
        painter.extend(egui::Shape::dashed_line(
            &ring,
            egui::Stroke::new(1.2, fill),
            6.0,
            4.0,
        ));
        return;
    }
    painter.add(egui::Shape::convex_polygon(
        pts.to_vec(),
        fill,
        egui::Stroke::NONE,
    ));
    // Streifen entlang der Bandrichtung (Washi-Tape-Optik), auf das Band beschnitten.
    let (a, b, d) = (pts[0], pts[1], pts[3]);
    let along = b - a;
    let across = d - a;
    let len = along.length().max(1.0);
    let step = (10.0 * zoom).clamp(6.0, 40.0);
    let n = ((len + across.length()) / step).ceil() as usize;
    let stripe = Color32::from_white_alpha(70);
    let u = along / len;
    for k in 0..n {
        // Schräge Linie von oben (t0) nach unten (t0 - Breite).
        let t0 = k as f32 * step;
        let t1 = t0 - across.length();
        let (s0, s1) = (t0.clamp(0.0, len), t1.clamp(0.0, len));
        if (s0 - s1).abs() < 0.5 {
            continue;
        }
        // Auf das Rechteck beschneiden: Anteil der Höhe entsprechend der Kappung.
        let h = across.length().max(1.0);
        let f0 = (t0 - s0) / h;
        let f1 = (s1 - t1) / h;
        let p0 = a + u * s0 + across * f0;
        let p1 = a + u * s1 + across * (1.0 - f1);
        painter.line_segment(
            [p0, p1],
            egui::Stroke::new((3.0 * zoom).clamp(1.5, 8.0), stripe),
        );
    }
    painter.add(egui::Shape::closed_line(
        pts.to_vec(),
        egui::Stroke::new(1.0, fill.gamma_multiply(0.8)),
    ));
}

/// Holt den Tastaturfokus, solange `wanted` gesetzt ist.
///
/// Der Tipp, der das Feld öffnet, landet auf der Schreibfläche. Beim Loslassen
/// zählt er für egui als Klick neben das Feld und nähme ihm den Fokus wieder;
/// das Feld verschwände sofort. Deshalb gilt der Wunsch, bis der Klick vorbei ist.
fn hold_focus(field: &egui::Response, wanted: &mut bool) {
    if *wanted {
        field.request_focus();
        *wanted = field
            .ctx
            .input(|i| i.pointer.any_down() || i.pointer.any_released());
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

impl TextEditing {
    /// Vorhandenes Textfeld weiterschreiben.
    fn of(page: usize, t: TextItem) -> Self {
        Self {
            page,
            buffer: t.text.clone(),
            font_size: t.font_size,
            color: t.color,
            width: t.width,
            placement: t.placement,
            lines: t.lines.clone(),
            existing: Some(t),
            focus: true,
        }
    }
}

/// Oberstes Textfeld an dieser Stelle der Seite (Klebeband zählt nicht).
fn text_under(page: &ink_core::document::Page, pt: Point) -> Option<TextItem> {
    page.visible_items()
        .filter_map(|it| match it {
            Item::Text(t) if !t.tape && t.contains(pt) => Some(t.clone()),
            _ => None,
        })
        .last()
}

impl SchreibApp {
    /// ID des Feldes, das gerade bearbeitet wird (wird dann nicht normal gezeichnet).
    pub(crate) fn editing_text_id(&self) -> Option<ItemId> {
        self.text_edit
            .as_ref()
            .and_then(|e| e.existing.as_ref().map(|t| t.id))
    }

    /// Vorhandenes Textfeld `t` der Seite `page` mit leerem Text bearbeiten
    /// (Legende: der Platzhalter wird durch die Eingabe ersetzt, bleibt die
    /// Eingabe leer, verschwindet das Feld).
    pub(crate) fn edit_text_cleared(&mut self, page: usize, t: TextItem) {
        self.commit_text();
        self.text_edit = Some(TextEditing {
            page,
            buffer: String::new(),
            font_size: t.font_size,
            color: t.color,
            width: t.width,
            placement: t.placement,
            lines: Vec::new(),
            existing: Some(t),
            focus: true,
        });
    }

    /// Doppeltipp mit dem Finger: Liegt dort ein Textfeld, geht es zum Bearbeiten
    /// auf, ohne vorher das Text-Werkzeug zu wählen.
    pub(super) fn edit_text_at(&mut self, canvas: Rect, slots: &[PageSlot], at: Pos2) -> bool {
        let Some((page_idx, pt)) = self.tab.camera.hit_page(canvas, slots, at) else {
            return false;
        };
        let Some(t) = self
            .tab
            .doc
            .pages
            .get(page_idx)
            .and_then(|page| text_under(page, pt))
        else {
            return false;
        };
        self.commit_stroke();
        self.end_erase();
        self.commit_text();
        self.tab.selection = None;
        self.text_edit = Some(TextEditing::of(page_idx, t));
        true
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
        let hit = text_under(page, pt);
        let (pw, _) = page.size.dimensions();
        self.text_edit = Some(match hit {
            Some(t) => TextEditing::of(page_idx, t),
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
            fill: e.existing.as_ref().and_then(|o| o.fill),
            tape: false,
            extra: e
                .existing
                .as_ref()
                .map(|o| o.extra.clone())
                .unwrap_or_default(),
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
                // Das Feld liegt auf dem Papier: Schreibmarke und Hinweis in der
                // Textfarbe statt in den Farben der (dunklen) Oberfläche.
                ui.visuals_mut().text_cursor.stroke.color = color;
                ui.visuals_mut().weak_text_color = Some(color.gamma_multiply(0.5));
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
                        .hint_text(egui::RichText::new("Text eingeben …").font(font.clone())),
                );
                let r = resp.rect.expand(4.0);
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    egui::Stroke::new(1.4, accent),
                    egui::StrokeKind::Outside,
                );
                hold_focus(&resp, &mut e.focus);
                resp
            });
        let resp = area.inner;
        e.lines = wrap_lines(ctx, &e.buffer, e.font_size, e.width);
        // Esc oder Klick daneben (Maus) beendet die Bearbeitung.
        if resp.lost_focus() && !e.focus {
            self.commit_text();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tippen auf die Fläche öffnet ein Feld, und es bleibt nach dem Loslassen
    /// bereit zum Schreiben.
    #[test]
    fn a_field_opened_by_a_click_keeps_the_focus() {
        let ctx = egui::Context::default();
        let at = Pos2::new(200.0, 200.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let frames = [
            vec![egui::Event::PointerMoved(at)],
            vec![button(true)],
            vec![],
            vec![button(false)],
            vec![],
            vec![],
        ];
        let (mut open, mut wanted, mut text) = (false, false, String::new());
        let mut focused = Vec::new();
        for events in frames {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let canvas = ui.max_rect();
                ui.allocate_rect(canvas, egui::Sense::click_and_drag());
                if ui.input(|i| i.pointer.any_pressed()) {
                    (open, wanted) = (true, true);
                }
                if open {
                    egui::Area::new(egui::Id::unique("probe"))
                        .fixed_pos(at - vec2(5.0, 5.0))
                        .show(ui.ctx(), |ui| {
                            let field = ui.text_edit_singleline(&mut text);
                            hold_focus(&field, &mut wanted);
                            focused.push(field.has_focus());
                        });
                }
            });
            out.textures_delta.clear();
        }
        assert!(!wanted, "der Wunsch gilt nur bis zum Ende des Klicks");
        assert!(focused.iter().all(|f| *f), "{focused:?}");
    }
}
