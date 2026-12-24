//! Eigene Papiervorlagen: Abstand, Farben und Ränder frei einstellen und die
//! aktuelle Vorlage unter einem Namen speichern.
//!
//! Die Liste liegt als kleine JSON-Datei in `<Speicherordner>\.schreibapp`
//! (wie die Sticker) und wird beim ersten Öffnen des Seiten-Menüs gelesen.

use super::SchreibApp;
use super::take_back::TakeBack;
use ink_core::PaperTemplate;
use ink_core::paper::Margins;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Höchstzahl gespeicherter Vorlagen.
const MAX_PRESETS: usize = 50;
/// Grenzen für den frei eingestellten Abstand in mm.
pub(crate) const SPACING_MM: std::ops::RangeInclusive<f32> = 0.5..=50.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CustomPaper {
    pub(crate) name: String,
    pub(crate) template: PaperTemplate,
}

#[derive(Debug, Default)]
pub(crate) struct PaperPresets {
    /// `None`: noch nicht vom Datenträger gelesen.
    list: Option<Vec<CustomPaper>>,
    /// Eingabefeld für den Namen beim Speichern.
    name_buf: String,
    /// Löschen-Knöpfe sichtbar.
    editing: bool,
}

/// Was das Seiten-Menü mit der Vorlage tun soll.
pub(crate) enum Change {
    /// Sofort als eigener Undo-Schritt anwenden.
    Apply(PaperTemplate),
    /// Live-Vorschau beim Ziehen (ein Undo-Schritt am Ende).
    Preview(PaperTemplate),
}

fn file(library: &Path) -> PathBuf {
    crate::library::app_dir(library).join("papiervorlagen.json")
}

/// Liest die Liste; fehlende oder unlesbare Dateien ergeben eine leere Liste.
fn parse(text: &str) -> Vec<CustomPaper> {
    let mut list: Vec<CustomPaper> = serde_json::from_str(text).unwrap_or_default();
    list.truncate(MAX_PRESETS);
    list
}

fn load(path: &Path) -> Vec<CustomPaper> {
    std::fs::read_to_string(path)
        .map(|t| parse(&t))
        .unwrap_or_default()
}

fn save(path: &Path, list: &[CustomPaper]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    crate::docfile::write_atomic(path, text.as_bytes()).map_err(|e| e.to_string())
}

/// Fügt eine Vorlage hinzu; ein gleichnamiger Eintrag wird ersetzt (neu vorn).
fn upsert(list: &mut Vec<CustomPaper>, name: &str, template: &PaperTemplate) {
    let name = name.trim();
    list.retain(|p| p.name != name);
    list.insert(
        0,
        CustomPaper {
            name: name.to_owned(),
            template: template.clone(),
        },
    );
    list.truncate(MAX_PRESETS);
}

impl SchreibApp {
    fn ensure_paper_presets(&mut self) {
        if self.paper_presets.list.is_none() {
            let list = self
                .library_root()
                .map(|root| load(&file(&root)))
                .unwrap_or_default();
            self.paper_presets.list = Some(list);
        }
    }

    /// Legt eine gelöschte Vorlage an ihre alte Stelle zurück.
    pub(super) fn restore_paper_preset(&mut self, at: usize, preset: CustomPaper) {
        let list = self.paper_presets.list.get_or_insert_with(Vec::new);
        list.insert(at.min(list.len()), preset);
        self.store_paper_presets();
    }

    fn store_paper_presets(&mut self) {
        let Some(root) = self.library_root() else {
            self.set_status("Kein Speicherordner für Vorlagen", true);
            return;
        };
        let list = self.paper_presets.list.clone().unwrap_or_default();
        if let Err(e) = save(&file(&root), &list) {
            self.set_status(format!("Vorlagen nicht gespeichert: {e}"), true);
        }
    }

    /// Abschnitt „Eigene Vorlage“ im Seiten-Menü: Abstand und Ränder frei
    /// einstellen, gespeicherte Vorlagen anwenden, aktuelle speichern.
    pub(crate) fn paper_presets_ui(
        &mut self,
        ui: &mut egui::Ui,
        tpl: &PaperTemplate,
    ) -> Option<Change> {
        self.ensure_paper_presets();
        let mut change = None;
        ui.collapsing("Abstand und Ränder …", |ui| {
            if tpl.kind.uses_spacing() {
                ui.horizontal(|ui| {
                    ui.label("Abstand");
                    let mut mm = tpl.spacing_mm;
                    let r = ui.add(
                        crate::theme::number(&mut mm)
                            .range(SPACING_MM)
                            .speed(0.05)
                            .max_decimals(2)
                            .suffix(" mm"),
                    );
                    if r.changed() {
                        change = Some(Change::Preview(PaperTemplate {
                            spacing_mm: mm,
                            ..tpl.clone()
                        }));
                    }
                });
            }
            let mut on = tpl.margins_mm.is_some();
            if ui.checkbox(&mut on, "Ränder freilassen").changed() {
                let margins = on.then_some(Margins {
                    left: 15.0,
                    top: 15.0,
                    right: 15.0,
                    bottom: 15.0,
                });
                change = Some(Change::Apply(PaperTemplate {
                    margins_mm: margins,
                    ..tpl.clone()
                }));
            }
            if let Some(mut m) = tpl.margins_mm {
                let mut edited = false;
                egui::Grid::new("papier-raender").show(ui, |ui| {
                    for pair in [
                        [("Links", &mut m.left), ("Rechts", &mut m.right)],
                        [("Oben", &mut m.top), ("Unten", &mut m.bottom)],
                    ] {
                        for (label, v) in pair {
                            ui.label(label);
                            edited |= ui
                                .add(
                                    crate::theme::number(v)
                                        .range(0.0..=Margins::MAX_MM)
                                        .speed(0.2)
                                        .max_decimals(1)
                                        .suffix(" mm"),
                                )
                                .changed();
                        }
                        ui.end_row();
                    }
                });
                if edited {
                    change = Some(Change::Preview(PaperTemplate {
                        margins_mm: Some(m),
                        ..tpl.clone()
                    }));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Eigene");
            let list = self.paper_presets.list.clone().unwrap_or_default();
            let mut remove = None;
            for (i, p) in list.iter().enumerate() {
                let label = if self.paper_presets.editing {
                    format!("× {}", p.name)
                } else {
                    p.name.clone()
                };
                let r = ui
                    .selectable_label(&p.template == tpl, label)
                    .on_hover_text(format!(
                        "{} · {} mm – lange drücken löscht",
                        p.template.kind.label(),
                        p.template.spacing_mm
                    ));
                let tap = r.clicked();
                if crate::press::held_in(&r, crate::toolbar::REMOVE)
                    || (tap && self.paper_presets.editing)
                {
                    remove = Some(i);
                } else if tap {
                    change = Some(Change::Apply(p.template.clone()));
                }
            }
            if !list.is_empty()
                && ui
                    .selectable_label(self.paper_presets.editing, "Bearbeiten")
                    .clicked()
            {
                self.paper_presets.editing = !self.paper_presets.editing;
            }
            if let Some(i) = remove {
                let gone = self
                    .paper_presets
                    .list
                    .as_mut()
                    .filter(|l| i < l.len())
                    .map(|l| l.remove(i));
                self.store_paper_presets();
                if let Some(p) = gone {
                    let msg = format!("Vorlage „{}“ gelöscht", p.name);
                    let preset = Box::new(p);
                    self.set_status_with(msg, TakeBack::Paper { at: i, preset });
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(
                crate::theme::text_field(&mut self.paper_presets.name_buf)
                    .id_salt("vorlagenname")
                    .hint_text("Name der Vorlage")
                    .desired_width(170.0),
            );
            let name = self.paper_presets.name_buf.trim().to_owned();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("Speichern"))
                .on_hover_text("Aktuelle Vorlage (Art, Abstand, Farben, Ränder) merken")
                .clicked()
            {
                let list = self.paper_presets.list.get_or_insert_with(Vec::new);
                upsert(list, &name, tpl);
                self.paper_presets.name_buf.clear();
                self.paper_presets.editing = false;
                self.store_paper_presets();
            }
        });
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::paper::PaperKind;

    #[test]
    fn presets_round_trip_through_file() {
        let dir = std::env::temp_dir().join(format!("papiervorlagen-{}", std::process::id()));
        let path = dir.join(".schreibapp").join("papiervorlagen.json");
        let mut list = Vec::new();
        let mut t = PaperTemplate::of_kind(PaperKind::Hexagonal);
        t.spacing_mm = 3.3;
        t.margins_mm = Some(Margins {
            left: 10.0,
            ..Margins::default()
        });
        upsert(&mut list, " Waben ", &t);
        upsert(
            &mut list,
            "Liniert",
            &PaperTemplate::of_kind(PaperKind::Lined),
        );
        // Gleicher Name ersetzt und rückt nach vorn.
        upsert(&mut list, "Waben", &t);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "Waben");
        save(&path, &list).unwrap();
        assert_eq!(load(&path), list);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_or_missing_file_gives_empty_list() {
        assert!(parse("kein json").is_empty());
        assert!(load(Path::new("/gibt/es/nicht.json")).is_empty());
        // Ältere Einträge ohne Ränder laden.
        let l = parse(r#"[{"name":"A","template":{"kind":"grid","spacing_mm":4.0}}]"#);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].template.margins_mm, None);
    }
}
