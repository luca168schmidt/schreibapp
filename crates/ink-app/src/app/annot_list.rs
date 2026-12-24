//! Annotationsliste in der Seitenleiste: alle Lesezeichen (Seitentitel),
//! Seitenmarkierungen, markierten PDF-Texte und Haftnotizen eines Dokuments,
//! anklickbar. Die Liste selbst sammelt `ink_core::annot::collect`.

use super::SchreibApp;
use ink_core::annot::{self, Annotation, AnnotationKind, ExportFormat};
use std::time::{Duration, Instant};

/// Wie oft die Liste bei offener Leiste höchstens neu gesammelt wird.
const REFRESH: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(crate) struct AnnotList {
    /// Leiste zeigt die Anmerkungen statt der Seiten.
    pub(crate) open: bool,
    cache: Vec<Annotation>,
    collected: Option<Instant>,
}

impl AnnotList {
    /// Liste beim nächsten Zeigen neu sammeln (Dokument gewechselt …).
    pub(crate) fn invalidate(&mut self) {
        self.collected = None;
    }
}

impl SchreibApp {
    /// Annotationsliste (anstelle der Seiten-Miniaturen).
    pub(crate) fn annotation_list_ui(&mut self, ui: &mut egui::Ui) {
        let now = Instant::now();
        if self
            .annot_list
            .collected
            .is_none_or(|t| now.duration_since(t) >= REFRESH)
        {
            self.annot_list.cache = annot::collect(&self.tab.doc);
            self.annot_list.collected = Some(now);
        }
        // Solange die Leiste offen ist, Änderungen am Dokument nachziehen.
        ui.ctx().request_repaint_after(REFRESH);
        let mut jump: Option<usize> = None;
        let mut export: Option<ExportFormat> = None;
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(super::count(
                    self.annot_list.cache.len(),
                    "Eintrag",
                    "Einträge",
                ))
                .small(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                crate::menu_ui::menu_button(ui, egui::RichText::new("Exportieren").small(), |ui| {
                    for f in ExportFormat::ALL {
                        if ui.button(f.label()).clicked() {
                            export = Some(f);
                            ui.close();
                        }
                    }
                })
                .on_hover_text("Anmerkungen und markierte Texte als Datei speichern");
            });
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.annot_list.cache.is_empty() {
                    ui.add_space(8.0);
                    ui.weak(
                        "Noch keine Anmerkungen.\nPDF-Text markieren, Haftnotizen oder \
                         Seitentitel erscheinen hier.",
                    );
                    return;
                }
                let mut last_page = None;
                for (idx, a) in self.annot_list.cache.iter().enumerate() {
                    if last_page != Some(a.page) {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(format!("Seite {}", a.page + 1)).small());
                        last_page = Some(a.page);
                    }
                    if entry(ui, idx, a).clicked() {
                        jump = Some(a.page);
                    }
                }
            });
        if let Some(page) = jump {
            self.scroll_to_page(page);
        }
        if let Some(f) = export {
            self.export_annotations(f);
        }
    }

    /// Anmerkungen als TXT/CSV/Markdown speichern (Dateidialog).
    pub(crate) fn export_annotations(&mut self, format: ExportFormat) {
        let list = annot::collect_for_export(&self.tab.doc);
        if list.is_empty() {
            self.set_status("Dieses Dokument hat noch keine Anmerkungen", false);
            return;
        }
        let ext = format.extension();
        let Some(mut path) = self
            .file_dialog()
            .add_filter(format.label(), &[ext])
            .set_file_name(format!("{} – Anmerkungen.{ext}", self.tab.doc.title))
            .save_file()
        else {
            return;
        };
        self.remember_dir(&path);
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        let text = annot::export(&self.tab.doc.title, &list, format);
        match std::fs::write(&path, text) {
            Ok(()) => self.set_status(
                format!("{} Anmerkungen exportiert: {}", list.len(), path.display()),
                false,
            ),
            Err(e) => self.set_status(format!("Export fehlgeschlagen: {e}"), true),
        }
    }
}

/// Ein Eintrag: Farbpunkt, Art (klein) und Text (höchstens drei Zeilen).
fn entry(ui: &mut egui::Ui, idx: usize, a: &Annotation) -> egui::Response {
    let pal = crate::theme::pal(ui);
    let text = preview(&a.text, 140);
    let width = ui.available_width();
    let bg = ui.painter().add(egui::Shape::Noop);
    let inner = ui.allocate_ui_with_layout(
        egui::vec2(width, 0.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                let c = egui::Color32::from_rgb(a.color.r, a.color.g, a.color.b);
                match a.kind {
                    AnnotationKind::Bookmark | AnnotationKind::PageMark(_) => {
                        ui.painter().rect_filled(r.shrink(1.0), 2.0, c);
                    }
                    _ => {
                        ui.painter().circle_filled(r.center(), 4.5, c);
                    }
                }
                ui.add(
                    egui::Label::new(egui::RichText::new(a.kind.label()).small().weak())
                        .selectable(false),
                );
            });
            if !text.is_empty() {
                ui.add(egui::Label::new(text).wrap().selectable(false));
            }
        },
    );
    let rect = inner.response.rect.expand2(egui::vec2(2.0, 2.0));
    let resp = ui.interact(
        rect,
        ui.scope_id().with(("anmerkung", idx)),
        egui::Sense::click(),
    );
    if resp.hovered() {
        ui.painter().set(
            bg,
            egui::Shape::rect_filled(rect, crate::theme::RADIUS_S / 2, pal.hover_tint),
        );
    }
    ui.add_space(2.0);
    resp.on_hover_text(format!("Zu Seite {} springen", a.page + 1))
}

/// Text in einer Zeile, gekürzt auf `max` Zeichen.
fn preview(s: &str, max: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > max {
        format!("{} …", one.chars().take(max).collect::<String>())
    } else {
        one
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_shortens_and_joins_lines() {
        assert_eq!(preview("eins\nzwei  drei", 50), "eins zwei drei");
        assert_eq!(preview("abcdef", 3), "abc …");
        assert_eq!(preview("", 3), "");
    }
}
