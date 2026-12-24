//! Stempel („Erledigt“, „Geprüft“, „Entwurf“, Datum) und die eigene,
//! einmal gespeicherte Unterschrift.
//!
//! Ein Stempel ist ein gewöhnliches Textfeld mit Rahmen (Strich), beide in
//! einer Gruppe – so bleibt er verschieb-, umfärb- und löschbar und braucht
//! kein neues Dateiformat. Die Unterschrift liegt wie ein Sticker als kleine
//! Notiz-Datei `<Speicherordner>\.schreibapp\unterschrift.snote`.

use super::SchreibApp;
use ink_core::document::{Item, ItemExtra, TextItem};
use ink_core::{ItemId, PenKind, Point, Rgba, Stroke, StrokePoint, StrokeStyle};
use std::path::{Path, PathBuf};

/// Schriftgröße der Stempel (Punkt).
const FONT: f32 = 16.0;
/// Abstand Text ↔ Rahmen (Punkt).
const PAD: f32 = 6.0;
/// Rahmenstärke (Punkt).
const FRAME: f32 = 2.0;

/// Ein Stempel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StampKind {
    Done,
    Checked,
    Draft,
    Date,
}

/// Was im Stempel-Menü gewählt wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StampChoice {
    Signature,
    Stamp(StampKind),
}

impl StampKind {
    pub(crate) const ALL: [Self; 4] = [Self::Done, Self::Checked, Self::Draft, Self::Date];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Done => "Erledigt",
            Self::Checked => "Geprüft",
            Self::Draft => "Entwurf",
            Self::Date => "Datum",
        }
    }

    pub(crate) const fn color(self) -> Rgba {
        match self {
            Self::Done => Rgba::rgb(0x2E, 0x7D, 0x32),
            Self::Checked => Rgba::rgb(0x15, 0x65, 0xC0),
            Self::Draft => Rgba::rgb(0xC6, 0x28, 0x28),
            Self::Date => Rgba::rgb(0x37, 0x47, 0x4F),
        }
    }

    /// Textzeilen des Stempels; `date` wie „19.12.2026“.
    pub(crate) fn lines(self, date: &str) -> Vec<String> {
        match self {
            Self::Done => vec!["ERLEDIGT".to_owned(), date.to_owned()],
            Self::Checked => vec!["GEPRÜFT".to_owned(), date.to_owned()],
            Self::Draft => vec!["ENTWURF".to_owned()],
            Self::Date => vec![date.to_owned()],
        }
    }
}

/// Heutiges Datum für Stempel.
pub(crate) fn today() -> String {
    chrono::Local::now().format("%d.%m.%Y").to_string()
}

/// Stempel als Elemente (Rahmen + Textfeld, gruppiert), oben links bei (0, 0).
/// `measure(text, schriftgröße)` liefert die Breite einer Zeile in Punkt.
pub(crate) fn stamp_items(
    kind: StampKind,
    date: &str,
    measure: impl Fn(&str, f32) -> f32,
) -> Vec<Item> {
    let lines = kind.lines(date);
    let color = kind.color();
    let text_w = lines
        .iter()
        .map(|l| measure(l, FONT))
        .fold(0.0_f32, f32::max)
        .max(FONT)
        + 2.0;
    let group = ItemId::new();
    let mut text = TextItem::new(
        lines.join("\n"),
        lines,
        FONT,
        color,
        text_w,
        Point::new(PAD, PAD),
    );
    text.extra = ItemExtra::new(Some(group), None);
    let (w, h) = (text_w + 2.0 * PAD, text.height() + 2.0 * PAD);
    let mut frame = Stroke::new(StrokeStyle {
        pen: PenKind::Ballpoint,
        color,
        width: FRAME,
        pressure_sensitivity: 0.0,
        ..StrokeStyle::default()
    });
    frame.points = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)]
        .into_iter()
        .map(|(x, y)| StrokePoint::new(x, y, 1.0))
        .collect();
    frame.extra = ItemExtra::new(Some(group), None);
    vec![Item::Stroke(frame), Item::Text(text)]
}

/// Datei der gespeicherten Unterschrift.
pub(crate) fn signature_path(library: &Path) -> PathBuf {
    crate::library::app_dir(library).join("unterschrift.snote")
}

impl SchreibApp {
    /// Gibt es eine gespeicherte Unterschrift? (Nur beim Öffnen von Menüs gefragt.)
    pub(crate) fn has_signature(&self) -> bool {
        self.library_root()
            .is_some_and(|r| signature_path(&r).is_file())
    }

    /// Lasso-Auswahl als eigene Unterschrift speichern (ersetzt eine frühere).
    pub(crate) fn save_selection_as_signature(&mut self) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            self.set_status("Zuerst die Unterschrift mit dem Lasso auswählen", true);
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        let items = ink_core::selection::collect_items(page, &sel.ids);
        let assets = super::stickers::assets_for(&items, &self.tab.doc);
        let Some(doc) = super::stickers::build_document(&items, &assets) else {
            return;
        };
        let Some(root) = self.library_root() else {
            self.set_status("Kein Speicherordner für die Unterschrift", true);
            return;
        };
        let path = signature_path(&root);
        let saved = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(ink_format::FormatError::from)
            .and_then(|()| ink_format::save(&doc, &path));
        match saved {
            Ok(()) => self.set_status(
                "Unterschrift gespeichert – einsetzen per langem Druck → Stempel/Unterschrift",
                false,
            ),
            Err(e) => self.set_status(format!("Unterschrift nicht gespeichert: {e}"), true),
        }
    }

    /// Stempel oder Unterschrift einfügen; `at`: Seite und Punkt (langer Druck),
    /// sonst Mitte der Ansicht.
    pub(crate) fn insert_stamp(
        &mut self,
        ctx: &egui::Context,
        at: Option<(usize, Point)>,
        choice: StampChoice,
    ) {
        if self.tab.is_placeholder() || self.show_library {
            self.set_status("Zum Einfügen zuerst eine Notiz öffnen", true);
            return;
        }
        let (items, assets, what) = match choice {
            StampChoice::Stamp(kind) => {
                let measure = |s: &str, size: f32| {
                    ctx.fonts_mut(|f| {
                        f.layout_no_wrap(
                            s.to_owned(),
                            egui::FontId::proportional(size),
                            egui::Color32::BLACK,
                        )
                        .size()
                        .x
                    })
                };
                (stamp_items(kind, &today(), measure), Vec::new(), "Stempel")
            }
            StampChoice::Signature => {
                let Some(root) = self.library_root() else {
                    self.set_status("Kein Speicherordner für die Unterschrift", true);
                    return;
                };
                let loaded = ink_format::load(&signature_path(&root))
                    .ok()
                    .and_then(|doc| super::stickers::from_document(PathBuf::new(), doc));
                let Some(s) = loaded else {
                    self.set_status(
                        "Noch keine Unterschrift gespeichert: schreiben, mit dem Lasso auswählen, \
                         lange drücken → „Als Unterschrift speichern“",
                        true,
                    );
                    return;
                };
                (s.items, s.assets, "Unterschrift")
            }
        };
        self.insert_at = at;
        self.insert_items_centered(&items, assets, &format!("{what} einfügen"));
    }
}

/// Einträge im Menü „Einfügen“ der Leiste.
pub(crate) fn insert_menu(app: &mut SchreibApp, ui: &mut egui::Ui, close: &mut bool) {
    let ctx = ui.ctx().clone();
    crate::menu_ui::menu_button(ui, "Stempel und Unterschrift", |ui| {
        let has = app.has_signature();
        let resp = ui
            .add_enabled(has, egui::Button::new("Unterschrift"))
            .on_disabled_hover_text(
                "Unterschrift schreiben, mit dem Lasso auswählen, lange drücken → \
                 „Als Unterschrift speichern“",
            );
        if resp.clicked() {
            app.insert_stamp(&ctx, None, StampChoice::Signature);
            *close = true;
        }
        for k in StampKind::ALL {
            if ui.button(format!("Stempel „{}“", k.label())).clicked() {
                app.insert_stamp(&ctx, None, StampChoice::Stamp(k));
                *close = true;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(s: &str, size: f32) -> f32 {
        s.chars().count() as f32 * size * 0.6
    }

    #[test]
    fn stamp_is_grouped_frame_around_text() {
        let items = stamp_items(StampKind::Done, "19.12.2026", measure);
        assert_eq!(items.len(), 2);
        let (Item::Stroke(frame), Item::Text(text)) = (&items[0], &items[1]) else {
            panic!("Rahmen und Text erwartet");
        };
        assert_eq!(text.lines, ["ERLEDIGT", "19.12.2026"]);
        assert_eq!(text.color, StampKind::Done.color());
        assert_eq!(frame.style.color, StampKind::Done.color());
        // Beide in derselben Gruppe.
        assert!(frame.extra.group().is_some());
        assert_eq!(frame.extra.group(), text.extra.group());
        // Rahmen umschließt den Text.
        let (fb, tb) = (frame.bounds(), text.bounds());
        assert!(fb.min.x < tb.min.x && fb.min.y < tb.min.y);
        assert!(fb.max.x > tb.max.x && fb.max.y > tb.max.y);
        // Rahmen ist geschlossen.
        let (a, b) = (frame.points[0], frame.points[frame.points.len() - 1]);
        assert!((a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01);
    }

    #[test]
    fn every_stamp_has_text_and_date_stamp_shows_date() {
        for k in StampKind::ALL {
            assert!(!k.lines("1.1.2027").is_empty(), "{k:?}");
        }
        assert_eq!(StampKind::Date.lines("01.01.2027"), ["01.01.2027"]);
        assert_eq!(StampKind::Draft.lines("x"), ["ENTWURF"]);
        let d = today();
        assert_eq!(d.len(), 10, "{d}");
        assert_eq!(&d[2..3], ".");
    }

    #[test]
    fn signature_roundtrips_through_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Stroke::new(StrokeStyle::default());
        for i in 0..10 {
            s.push(
                StrokePoint::new(100.0 + i as f32 * 5.0, 200.0, 0.5),
                i as f32,
            );
        }
        let items = vec![Item::Stroke(s)];
        let doc = super::super::stickers::build_document(&items, &[]).unwrap();
        let path = signature_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        ink_format::save(&doc, &path).unwrap();
        let back = ink_format::load(&path).unwrap();
        let st = super::super::stickers::from_document(PathBuf::new(), back).unwrap();
        assert_eq!(st.items.len(), 1);
        let b = st.items[0].bounds();
        assert!(
            b.min.x < 10.0 && b.min.y < 10.0,
            "nach links oben verschoben"
        );
    }
}
