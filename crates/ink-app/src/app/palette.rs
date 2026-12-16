//! Befehlspalette (Strg+K): alle Befehle durchsuchen und ausführen.

use super::SchreibApp;
use crate::shortcuts::Action;

/// Offene Palette.
#[derive(Default)]
pub(crate) struct Palette {
    query: String,
    selected: usize,
    focused: bool,
}

/// Befehle, die nicht als Tastenkürzel-Aktion existieren.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Act(Action),
    Calc,
    Insert,
    Image,
    Pipette,
    Settings,
    Library,
    PdfImport,
}

fn commands() -> Vec<(Cmd, &'static str, &'static str)> {
    let mut v: Vec<(Cmd, &'static str, &'static str)> = Action::ALL
        .iter()
        .filter(|a| **a != Action::Palette)
        .map(|a| (Cmd::Act(*a), a.label(), ""))
        .collect();
    v.extend([
        (Cmd::Calc, "Rechnen …", "taschenrechner ausdruck ergebnis"),
        (
            Cmd::Insert,
            "Element einfügen …",
            "koordinatensystem funktion plot graph tabelle zahlenstrahl logik wahrheitstabelle kv zeitdiagramm polar log",
        ),
        (Cmd::Image, "Bild einfügen …", "foto grafik"),
        (Cmd::Pipette, "Pipette", "farbe übernehmen"),
        (Cmd::Settings, "Einstellungen …", "optionen design akzent dunkel hell"),
        (Cmd::Library, "Bibliothek", "notizen ordner übersicht"),
        (Cmd::PdfImport, "PDF öffnen …", "importieren datei bearbeiten"),
    ]);
    v
}

/// Trefferwert: Teilwort im Namen > Teilfolge im Namen > Schlagwort; `None` = kein Treffer.
fn score(label: &str, keywords: &str, query: &str) -> Option<u32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let l = label.to_lowercase();
    if l.starts_with(&q) {
        return Some(4);
    }
    if l.contains(&q) {
        return Some(3);
    }
    let mut chars = l.chars();
    if q.chars()
        .filter(|c| !c.is_whitespace())
        .all(|c| chars.any(|d| d == c))
    {
        return Some(2);
    }
    q.split_whitespace()
        .all(|w| keywords.contains(w) || l.contains(w))
        .then_some(1)
}

fn matching(query: &str) -> Vec<(Cmd, &'static str)> {
    let mut hits: Vec<(u32, usize, Cmd, &'static str)> = commands()
        .into_iter()
        .enumerate()
        .filter_map(|(i, (c, l, k))| score(l, k, query).map(|s| (s, i, c, l)))
        .collect();
    hits.sort_by_key(|(s, i, ..)| (std::cmp::Reverse(*s), *i));
    hits.into_iter().map(|(_, _, c, l)| (c, l)).collect()
}

impl SchreibApp {
    pub(crate) fn open_palette(&mut self) {
        self.palette = Some(Palette::default());
    }

    fn run_cmd(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Act(a) => self.run_action(ctx, a),
            Cmd::Calc => self.open_calc_dialog(),
            Cmd::Insert => self.open_template_dialog(),
            Cmd::Image => self.insert_image_dialog(),
            Cmd::Pipette => self.start_color_pick(),
            Cmd::Settings => self.open_settings(),
            Cmd::Library => self.open_library(),
            Cmd::PdfImport => self.open_pdf_dialog(),
        }
    }

    pub(crate) fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.palette.take() else {
            return;
        };
        let hits = matching(&p.query);
        p.selected = p.selected.min(hits.len().saturating_sub(1));
        let (up, down, enter, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if down && p.selected + 1 < hits.len() {
            p.selected += 1;
        }
        if up {
            p.selected = p.selected.saturating_sub(1);
        }
        let mut run = None;
        if enter {
            run = hits.get(p.selected).map(|(c, _)| *c);
        }
        let modal = egui::Modal::new(egui::Id::unique("befehlspalette")).show(ctx, |ui| {
            ui.set_width(440.0);
            let r = ui.add(
                egui::TextEdit::singleline(&mut p.query)
                    .hint_text("Befehl suchen …")
                    .desired_width(f32::INFINITY),
            );
            if !p.focused {
                r.request_focus();
                p.focused = true;
            }
            if r.changed() {
                p.selected = 0;
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .min_scrolled_height(360.0)
                .show(ui, |ui| {
                    if hits.is_empty() {
                        ui.weak("Kein Befehl gefunden");
                    }
                    for (i, (cmd, label)) in hits.iter().enumerate() {
                        let hint = match cmd {
                            Cmd::Act(a) => crate::shortcuts::binding(&self.settings.shortcuts, *a)
                                .map(|b| b.label())
                                .unwrap_or_default(),
                            _ => String::new(),
                        };
                        let resp = ui.add_sized(
                            [ui.available_width(), 34.0],
                            egui::Button::new(*label)
                                .selected(i == p.selected)
                                .frame_when_inactive(i == p.selected)
                                .shortcut_text(hint),
                        );
                        if i == p.selected && (up || down) {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            run = Some(*cmd);
                        }
                    }
                });
        });
        if let Some(cmd) = run {
            self.run_cmd(ctx, cmd);
        } else if !esc && !modal.should_close() {
            self.palette = Some(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_prefix_and_keywords() {
        let first = |q: &str| matching(q).first().map(|(_, l)| *l);
        assert_eq!(first("rech"), Some("Rechnen …"));
        assert_eq!(first("radier"), Some("Radierer"));
        // Schlagwort findet den Dialog.
        assert_eq!(first("wahrheitstabelle"), Some("Element einfügen …"));
        // Leere Suche zeigt alles.
        assert_eq!(matching("").len(), commands().len());
        assert!(matching("xyzxyz").is_empty());
    }
}
