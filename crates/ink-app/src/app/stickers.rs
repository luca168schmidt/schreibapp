//! Sticker: eine Lasso-Auswahl als wiederverwendbares Element ablegen.
//!
//! Jeder Sticker ist eine kleine Notiz-Datei (`.snote`, eine Seite in
//! Stickergröße) im Ordner `<Speicherordner>\.schreibapp\sticker`. So
//! gelten Dateiformat, Bilddaten und Versionierung unverändert, und die
//! Sticker liegen lokal neben den Notizen (werden mitgesichert).

use super::SchreibApp;
use super::take_back::TakeBack;
use ink_core::asset::Asset;
use ink_core::selection::{self, Affine};
use ink_core::{Document, Item, Page, PageSize, Point};
use std::path::{Path, PathBuf};

/// Rand um den Inhalt eines Stickers (Punkt).
const PAD: f32 = 4.0;
/// Höchstzahl geladener Sticker (ältere Dateien werden ignoriert).
const MAX_STICKERS: usize = 200;

#[derive(Debug, Clone)]
pub(crate) struct Sticker {
    pub(crate) path: PathBuf,
    pub(crate) items: Vec<Item>,
    pub(crate) assets: Vec<Asset>,
    /// Größe in Punkt (Seitengröße der Sticker-Datei).
    pub(crate) size: [f32; 2],
}

/// Sticker vor dem Speichern (Vorschau-Dialog).
#[derive(Debug)]
pub(crate) struct StickerDraft {
    doc: Document,
    preview: Sticker,
}

/// Bilddaten der Bilder unter `items` (jedes Bild einmal).
pub(crate) fn assets_for(items: &[Item], doc: &Document) -> Vec<Asset> {
    let mut out: Vec<Asset> = Vec::new();
    for it in items {
        if let Item::Image(img) = it
            && !out.iter().any(|a| a.id == img.asset)
            && let Some(a) = doc.assets.get(&img.asset)
        {
            out.push(a.clone());
        }
    }
    out
}

#[derive(Debug, Default)]
pub(crate) struct StickerShelf {
    /// `None`: noch nicht vom Datenträger gelesen.
    pub(crate) list: Option<Vec<Sticker>>,
    /// Löschen-Knöpfe sichtbar.
    pub(crate) editing: bool,
}

pub(crate) fn sticker_dir(library: &Path) -> PathBuf {
    crate::library::app_dir(library).join("sticker")
}

/// Baut aus Elementen ein Sticker-Dokument: Inhalt nach links oben verschoben,
/// Seite genau so groß wie der Inhalt plus Rand.
pub(crate) fn build_document(items: &[Item], assets: &[Asset]) -> Option<Document> {
    let mut b = ink_core::Rect::EMPTY;
    for it in items {
        let r = it.bounds();
        b.include_point(r.min);
        b.include_point(r.max);
    }
    if items.is_empty() || !b.width().is_finite() || !b.height().is_finite() {
        return None;
    }
    let shift = Affine::translate(Point::new(PAD - b.min.x, PAD - b.min.y));
    let mut doc = Document::new("Sticker");
    let mut page = Page::new(
        PageSize::Custom {
            width: (b.width() + 2.0 * PAD).max(1.0),
            height: (b.height() + 2.0 * PAD).max(1.0),
        },
        ink_core::Background::Paper(ink_core::PaperTemplate::blank()),
    );
    page.active_layer_mut()
        .items
        .extend(items.iter().map(|it| it.transformed(&shift)));
    doc.pages = vec![page.into()];
    for a in assets {
        doc.add_asset(a.clone());
    }
    Some(doc)
}

pub(crate) fn from_document(path: PathBuf, doc: Document) -> Option<Sticker> {
    let page = doc.pages.first()?;
    let items: Vec<Item> = page.visible_items().cloned().collect();
    if items.is_empty() {
        return None;
    }
    let (w, h) = page.size.dimensions();
    let assets = assets_for(&items, &doc);
    Some(Sticker {
        path,
        items,
        assets,
        size: [w, h],
    })
}

/// Liest alle Sticker (neueste zuerst); unlesbare Dateien werden übersprungen.
fn load_all(dir: &Path) -> Vec<Sticker> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = rd
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ink_format::EXTENSION))
        .map(|p| {
            let t = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            (t, p)
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .into_iter()
        .take(MAX_STICKERS)
        .filter_map(|(_, p)| match ink_format::load(&p) {
            Ok(doc) => from_document(p, doc),
            Err(e) => {
                tracing::warn!("Sticker {} unlesbar: {e}", p.display());
                None
            }
        })
        .collect()
}

impl SchreibApp {
    /// Lädt die Sticker beim ersten Öffnen der Ablage.
    pub(crate) fn ensure_stickers(&mut self) {
        if self.stickers.list.is_some() {
            return;
        }
        let list = self
            .library_root()
            .map(|root| load_all(&sticker_dir(&root)))
            .unwrap_or_default();
        self.stickers.list = Some(list);
    }

    /// Baut aus der aktuellen Lasso-Auswahl einen Sticker und zeigt ihn zur
    /// Kontrolle in einer Vorschau ([`Self::sticker_draft_ui`]); gespeichert
    /// wird erst mit „Speichern“.
    pub(crate) fn save_selection_as_sticker(&mut self) {
        self.lasso_up();
        let Some(sel) = &self.tab.selection else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(sel.page) else {
            return;
        };
        // Alles Ausgewählte: Striche, Formen, Text, Haftnotizen, Bilder und die
        // Teile von Vorlagen-Elementen (die selbst Striche und Textfelder sind).
        let items = selection::collect_items(page, &sel.ids);
        let assets = assets_for(&items, &self.tab.doc);
        let Some(doc) = build_document(&items, &assets) else {
            return;
        };
        if self.library_root().is_none() {
            self.set_status("Kein Speicherordner für Sticker", true);
            return;
        }
        let Some(preview) = from_document(PathBuf::new(), doc.clone()) else {
            return;
        };
        self.sticker_draft = Some(StickerDraft { doc, preview });
    }

    /// Kleiner Dialog mit der Vorschau des Stickers: Speichern oder Abbrechen.
    pub(crate) fn sticker_draft_ui(&mut self, ctx: &egui::Context) {
        let Some(draft) = self.sticker_draft.take() else {
            return;
        };
        let mut save = false;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("sticker-vorschau")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Als Sticker speichern");
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(380.0, 240.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 6.0, egui::Color32::WHITE);
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.0, crate::theme::pal(ui).line),
                egui::StrokeKind::Inside,
            );
            paint_preview(
                &painter,
                rect.shrink(14.0),
                &draft.preview,
                &mut self.images,
            );
            ui.add_space(4.0);
            let n = draft.preview.items.len();
            ui.weak(if n == 1 {
                "1 Element".to_owned()
            } else {
                format!("{n} Elemente")
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new("Speichern")
                            .fill(crate::theme::accent().gamma_multiply(0.2)),
                    )
                    .clicked()
                {
                    save = true;
                }
                if ui.button("Abbrechen").clicked() {
                    close = true;
                }
            });
        });
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                close = true;
            } else if i.key_pressed(egui::Key::Enter) {
                save = true;
            }
        });
        if save {
            self.write_sticker(draft.doc);
        } else if !close {
            self.sticker_draft = Some(draft);
        }
    }

    /// Schreibt das Sticker-Dokument in den Sticker-Ordner.
    fn write_sticker(&mut self, doc: Document) {
        let Some(root) = self.library_root() else {
            self.set_status("Kein Speicherordner für Sticker", true);
            return;
        };
        let dir = sticker_dir(&root);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.set_status(format!("Sticker-Ordner nicht anlegbar: {e}"), true);
            return;
        }
        let path = crate::library::unique_path(&dir, "Sticker", ink_format::EXTENSION);
        match ink_format::save(&doc, &path) {
            Ok(()) => {
                // Schon geladen: vorne einreihen; sonst liest das erste Öffnen ihn mit ein.
                if let (Some(list), Some(s)) = (&mut self.stickers.list, from_document(path, doc)) {
                    list.insert(0, s);
                }
                self.set_status("Als Sticker gespeichert", false);
            }
            Err(e) => self.set_status(format!("Sticker nicht gespeichert: {e}"), true),
        }
    }

    pub(crate) fn insert_sticker(&mut self, index: usize) {
        let Some(s) = self
            .stickers
            .list
            .as_ref()
            .and_then(|l| l.get(index))
            .cloned()
        else {
            return;
        };
        self.insert_items_centered(&s.items, s.assets, "Sticker einfügen");
    }

    /// Legt die Sticker-Datei in den Papierkorb der Bibliothek (nicht endgültig).
    pub(crate) fn delete_sticker(&mut self, index: usize) {
        let Some(list) = &mut self.stickers.list else {
            return;
        };
        if index >= list.len() {
            return;
        }
        let s = list.remove(index);
        let Some(root) = self.library_root() else {
            return;
        };
        match crate::library::move_to_trash(&root, &s.path) {
            Ok(now) => {
                let before = s.path.clone();
                self.set_status_with("Sticker gelöscht", TakeBack::File { now, before });
            }
            Err(e) => {
                self.set_status(format!("Sticker nicht gelöscht: {e}"), true);
                self.stickers.list = None;
            }
        }
    }
}

/// Zeichnet eine Sticker-Vorschau in `rect`: alle Striche (auch Textmarker),
/// Textfelder mit allen Zeilen und Haftnotiz-/Klebeband-Fläche, Bilder.
pub(crate) fn paint_preview(
    painter: &egui::Painter,
    rect: egui::Rect,
    s: &Sticker,
    images: &mut crate::images::ImageCache,
) {
    let [w, h] = s.size;
    let k = (rect.width() / w).min(rect.height() / h).min(2.0);
    let off = rect.center() - egui::vec2(w, h) * k * 0.5;
    let to = |p: Point| egui::pos2(off.x + p.x * k, off.y + p.y * k);
    let color = |c: ink_core::Rgba| egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
    for it in &s.items {
        match it {
            Item::Stroke(st) => {
                if let Some(f) = &st.style.fill {
                    paint_fill(painter, st, f, color(f.color), &to);
                }
                let c = color(st.style.color);
                let width = (st.style.width * k).clamp(0.6, 12.0);
                let line = |pts: &[ink_core::StrokePoint]| {
                    let pts: Vec<egui::Pos2> = pts.iter().map(|p| to(p.pos())).collect();
                    if pts.len() == 1 {
                        painter.circle_filled(pts[0], width * 0.5, c);
                    } else {
                        painter.add(egui::Shape::line(pts, egui::Stroke::new(width, c)));
                    }
                };
                if ink_core::line_style::is_plain(&st.style) {
                    line(&st.points);
                    continue;
                }
                // Strichart und Linienenden wie auf der Seite.
                let styled = ink_core::line_style::layout(&st.points, &st.style);
                for run in &styled.runs {
                    line(run);
                }
                for d in &styled.decor {
                    match d {
                        ink_core::line_style::Decor::Disc { center, radius } => {
                            painter.circle_filled(to(*center), (radius * k).max(0.5), c);
                        }
                        ink_core::line_style::Decor::Poly(p) => {
                            painter.add(egui::Shape::convex_polygon(
                                p.iter().map(|&q| to(q)).collect(),
                                c,
                                egui::Stroke::NONE,
                            ));
                        }
                    }
                }
            }
            Item::Image(img) => {
                let asset = s.assets.iter().find(|a| a.id == img.asset);
                images.paint_image(painter, asset, img, img.corners().map(to));
            }
            Item::Text(t) => {
                if let Some(fill) = t.fill {
                    painter.add(egui::Shape::convex_polygon(
                        t.fill_corners().map(to).to_vec(),
                        color(fill),
                        egui::Stroke::NONE,
                    ));
                }
                if t.tape {
                    continue;
                }
                let scale = t.placement.mean_scale();
                let size = t.font_size * scale * k;
                if !size.is_finite() || size < 2.0 {
                    continue;
                }
                let font = egui::FontId::proportional(size.min(64.0));
                let lines: Vec<&str> = if t.lines.is_empty() {
                    t.text.lines().collect()
                } else {
                    t.lines.iter().map(String::as_str).collect()
                };
                for (i, line) in lines.into_iter().enumerate() {
                    let at = to(t
                        .placement
                        .apply(Point::new(0.0, i as f32 * t.line_height())));
                    painter.text(
                        at,
                        egui::Align2::LEFT_TOP,
                        line,
                        font.clone(),
                        color(t.color),
                    );
                }
            }
        }
    }
}

/// Füllung einer Form in der Vorschau (gleiche Geometrie wie auf der Seite).
fn paint_fill(
    painter: &egui::Painter,
    st: &ink_core::Stroke,
    f: &ink_core::fill::ShapeFill,
    c: egui::Color32,
    to: &dyn Fn(Point) -> egui::Pos2,
) {
    let g = ink_core::fill::geometry(&st.points, f, st.style.width);
    let mut mesh = egui::Mesh::default();
    for &p in &g.polygon {
        mesh.colored_vertex(to(p), c);
    }
    for t in &g.triangles {
        let idx = |i: usize| u32::try_from(i).unwrap_or(0);
        mesh.add_triangle(idx(t[0]), idx(t[1]), idx(t[2]));
    }
    for q in &g.quads {
        let b = u32::try_from(mesh.vertices.len()).unwrap_or(0);
        for &p in q {
            mesh.colored_vertex(to(p), c);
        }
        mesh.add_triangle(b, b + 1, b + 2);
        mesh.add_triangle(b, b + 2, b + 3);
    }
    if !mesh.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ink_core::{Stroke, StrokePoint, StrokeStyle};

    fn stroke(points: &[(f32, f32)]) -> Item {
        let mut s = Stroke::new(StrokeStyle::default());
        for &(x, y) in points {
            s.points.push(StrokePoint::new(x, y, 0.5));
        }
        Item::Stroke(s)
    }

    #[test]
    fn sticker_document_is_cropped_to_content() {
        let items = vec![stroke(&[(100.0, 200.0), (150.0, 260.0)])];
        let doc = build_document(&items, &[]);
        let Some(doc) = doc else {
            panic!("Sticker-Dokument fehlt");
        };
        let page = &doc.pages[0];
        let (w, h) = page.size.dimensions();
        let b = items[0].bounds();
        assert!((w - (b.width() + 2.0 * PAD)).abs() < 1e-3);
        assert!((h - (b.height() + 2.0 * PAD)).abs() < 1e-3);
        let moved = page.visible_items().next().map(Item::bounds);
        assert!(
            moved.is_some_and(|m| (m.min.x - PAD).abs() < 1e-3 && (m.min.y - PAD).abs() < 1e-3)
        );
    }

    #[test]
    fn sticker_roundtrips_through_file() {
        let dir = std::env::temp_dir().join(format!("sticker-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let items = vec![stroke(&[(10.0, 10.0), (40.0, 30.0)])];
        let doc = build_document(&items, &[]);
        let path = dir.join("Sticker.snote");
        assert!(doc.is_some_and(|d| ink_format::save(&d, &path).is_ok()));
        let all = load_all(&dir);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].items.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn page_rect_holds_all(doc: &Document) -> bool {
        let page = &doc.pages[0];
        let (w, h) = page.size.dimensions();
        page.visible_items().all(|it| {
            let b = it.bounds();
            b.min.x >= -1e-3 && b.min.y >= -1e-3 && b.max.x <= w + 1e-3 && b.max.y <= h + 1e-3
        })
    }

    #[test]
    fn sticker_keeps_whole_coordinate_system_with_labels() {
        use ink_core::templates::{CoordSystem, Template};
        // Wie in der App: Vorlage einfügen, mit dem Lasso auswählen, speichern.
        let items = Template::Coord(CoordSystem::default()).build();
        let mut b = ink_core::Rect::EMPTY;
        for it in &items {
            b.include_point(it.bounds().min);
            b.include_point(it.bounds().max);
        }
        // Von Hand gezogenes Lasso: etwas schief, Ecken knapp abgeschnitten.
        let (x0, y0, x1, y1) = (b.min.x - 4.0, b.min.y - 4.0, b.max.x + 4.0, b.max.y + 4.0);
        let lasso = vec![
            Point::new(x0 + 35.0, y0),
            Point::new(x1 - 35.0, y0 + 2.0),
            Point::new(x1, y0 + 35.0),
            Point::new(x1 - 1.0, y1 - 35.0),
            Point::new(x1 - 35.0, y1),
            Point::new(x0 + 35.0, y1 - 1.0),
            Point::new(x0, y1 - 35.0),
            Point::new(x0 + 1.0, y0 + 35.0),
        ];
        let mut page = Page::default();
        page.active_layer_mut().items = items.clone();
        let ids: std::collections::HashSet<_> =
            selection::lasso_hits(&page, &lasso).into_iter().collect();
        let picked = selection::collect_items(&page, &ids);
        assert_eq!(picked.len(), items.len(), "nur ein Teil ausgewählt");
        let doc = build_document(&picked, &[]);
        let Some(doc) = doc else {
            panic!("Sticker-Dokument fehlt");
        };
        assert!(page_rect_holds_all(&doc), "Inhalt abgeschnitten");
        let texts = doc.pages[0]
            .visible_items()
            .filter(|i| matches!(i, Item::Text(_)))
            .count();
        let want = items.iter().filter(|i| matches!(i, Item::Text(_))).count();
        assert_eq!(texts, want, "Beschriftung fehlt");
    }

    #[test]
    fn sticker_keeps_mixed_item_types_through_file() {
        use ink_core::asset::AssetKind;
        use ink_core::document::{ImageItem, TextItem};
        let bild = Asset::new(AssetKind::Png, "bild.png", b"\x89PNG-Testdaten".to_vec());
        let mut hl = stroke(&[(0.0, 80.0), (120.0, 80.0)]);
        if let Item::Stroke(s) = &mut hl {
            s.style.pen = ink_core::PenKind::Highlighter;
        }
        let items = vec![
            stroke(&[(10.0, 10.0), (60.0, 40.0), (90.0, 20.0)]),
            hl,
            Item::Text(TextItem::new(
                "Zeile 1 Zeile 2".into(),
                vec!["Zeile 1".into(), "Zeile 2".into()],
                14.0,
                ink_core::Rgba::rgb(0, 0, 0),
                70.0,
                Point::new(20.0, 100.0),
            )),
            Item::Text(TextItem::sticky_note(
                "Notiz".into(),
                12.0,
                60.0,
                ink_core::Rgba::rgb(0xFF, 0xF1, 0x76),
                Point::new(150.0, 10.0),
            )),
            Item::Image(ImageItem::new(
                bild.id.clone(),
                [40, 20],
                Point::new(200.0, 140.0),
                80.0,
            )),
        ];
        let mut src = Document::new("Quelle");
        src.add_asset(bild.clone());
        let assets = assets_for(&items, &src);
        assert_eq!(assets.len(), 1);
        let Some(doc) = build_document(&items, &assets) else {
            panic!("Sticker-Dokument fehlt");
        };
        assert!(page_rect_holds_all(&doc));
        let dir = std::env::temp_dir().join(format!("sticker-mix-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("Sticker.snote");
        assert!(ink_format::save(&doc, &path).is_ok());
        let all = load_all(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(all.len(), 1);
        let s = &all[0];
        assert_eq!(s.items.len(), items.len());
        let kinds = |v: &[Item]| -> Vec<u8> {
            v.iter()
                .map(|i| match i {
                    Item::Stroke(_) => 0,
                    Item::Text(t) if t.fill.is_some() => 2,
                    Item::Text(_) => 1,
                    Item::Image(_) => 3,
                })
                .collect()
        };
        assert_eq!(kinds(&s.items), kinds(&items));
        assert_eq!(s.assets.len(), 1, "Bilddaten fehlen");
        // Mehrzeiliger Text bleibt mehrzeilig.
        assert!(
            s.items
                .iter()
                .any(|i| matches!(i, Item::Text(t) if t.lines.len() == 2))
        );
    }
}
