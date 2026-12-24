//! Tests mit echter pdfium-Bibliothek. Ohne Bibliothek werden sie mit
//! Hinweis übersprungen (Bibliothek holen: tools/pdfium-holen.cmd bzw.
//! vendor/pdfium/<plattform>/).

#![allow(clippy::unwrap_used)] // Testhilfen außerhalb von #[test]

use ink_core::asset::{Asset, AssetKind};
use ink_core::document::{Document, Item, Page, PageSize};
use ink_core::paper::{Background, PaperKind, PaperTemplate};
use ink_core::{PenKind, Rgba, Stroke, StrokePoint, StrokeStyle};
use ink_pdf::{Engine, ExportOptions, Outside, PixelRegion, TILE_PX, TileKey};
use lopdf::dictionary;

fn engine() -> Option<Engine> {
    match Engine::new() {
        Ok(e) => Some(e),
        Err(e) => {
            eprintln!("PDF-Tests übersprungen: {e}");
            None
        }
    }
}

fn asset(bytes: Vec<u8>) -> Asset {
    Asset::new(AssetKind::Pdf, "test.pdf", bytes)
}

fn stroke(points: &[(f32, f32)], pen: PenKind, color: Rgba, width: f32) -> Item {
    let mut s = Stroke::new(StrokeStyle {
        pen,
        color,
        width,
        pressure_sensitivity: 0.0,
        ..StrokeStyle::default()
    });
    for (i, &(x, y)) in points.iter().enumerate() {
        s.push(StrokePoint::new(x, y, 1.0), i as f32);
    }
    Item::Stroke(s)
}

/// Pixel (RGBA) bei Seitenpunkt (x, y) einer gerenderten Seite mit 1 px/pt.
fn pixel(e: &mut Engine, a: &Asset, page: u32, x: f32, y: f32) -> [u8; 4] {
    let rgba = e
        .render_region(
            &a.id,
            page,
            1.0,
            PixelRegion {
                x: x as i32,
                y: y as i32,
                w: 1,
                h: 1,
            },
        )
        .unwrap();
    [rgba[0], rgba[1], rgba[2], rgba[3]]
}

fn dark(p: [u8; 4]) -> bool {
    u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) < 300
}

#[test]
fn open_render_and_search() {
    let Some(mut e) = engine() else { return };
    let a = asset(ink_pdf::sample_pdf(&["Hallo Schreibapp", "Zweite Seite"], false).unwrap());
    let info = e.open(&a).unwrap();
    assert_eq!(info.page_count(), 2);
    let (w, h) = info.page_sizes[0];
    assert!((w - 595.0).abs() < 1.0 && (h - 842.0).abs() < 1.0);

    // Kachel 0/0 bei 1 px/pt: Text oben links ist dunkel, Mitte der Seite weiß.
    let key = TileKey {
        asset: a.id.clone(),
        page: 0,
        level: 0,
        tx: 0,
        ty: 0,
    };
    let (tw, th) = key.size_px(w, h);
    assert_eq!((tw, th), (TILE_PX, TILE_PX));
    let tile = e
        .render_region(
            &a.id,
            0,
            1.0,
            PixelRegion {
                x: 0,
                y: 0,
                w: tw,
                h: th,
            },
        )
        .unwrap();
    assert_eq!(tile.len(), (tw * th * 4) as usize);
    // Textzeile liegt bei y ≈ 842-780 = 62 pt (Grundlinie), Buchstaben darüber.
    let any_dark = (40..64).any(|y| {
        (50..250).any(|x| {
            let i = ((y * tw + x) * 4) as usize;
            dark([tile[i], tile[i + 1], tile[i + 2], tile[i + 3]])
        })
    });
    assert!(any_dark, "Text sollte gerendert sein");
    assert!(!dark(pixel(&mut e, &a, 0, 300.0, 500.0)));

    // Suche: Treffer auf Seite 0, Rechteck oben links in App-Koordinaten.
    let hits = e.search(&a.id, "schreibapp").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 0);
    let r = hits[0].rects[0];
    assert!(r[0] > 50.0 && r[1] > 30.0 && r[3] < 75.0, "{r:?}");
    assert!(e.search(&a.id, "gibtsnicht").unwrap().is_empty());
    assert!(e.page_text(&a.id, 1).unwrap().contains("Zweite"));
}

#[test]
fn export_keeps_pdf_text_and_draws_vector_strokes() {
    let Some(mut e) = engine() else { return };
    let src = asset(ink_pdf::sample_pdf(&["Original"], false).unwrap());
    let mut doc = Document::new("Test");
    let id = doc.add_asset(src.clone());
    *doc.pages[0] = Page::new(
        PageSize::from_dimensions(595.0, 842.0),
        Background::Pdf {
            asset: id,
            page: 0,
            paper: PaperTemplate::blank(),
        },
    );
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(100.0, 400.0), (300.0, 400.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        6.0,
    ));
    let mut grid = Page::new(
        PageSize::A4,
        Background::Paper(PaperTemplate::of_kind(PaperKind::Grid)),
    );
    grid.active_layer_mut().items.push(stroke(
        &[(200.0, 200.0), (200.0, 300.0)],
        PenKind::Fountain,
        Rgba::rgb(200, 0, 0),
        8.0,
    ));
    doc.pages.push(grid.into());

    let bytes = e.export_pdf(&doc, &ExportOptions::default()).unwrap();
    let out = asset(bytes);
    let info = e.open(&out).unwrap();
    assert_eq!(info.page_count(), 2);
    // Originaltext ist noch echter Text.
    assert!(e.page_text(&out.id, 0).unwrap().contains("Original"));
    // Strich auf der PDF-Seite und auf der Rasterseite.
    assert!(dark(pixel(&mut e, &out, 0, 200.0, 400.0)));
    assert!(!dark(pixel(&mut e, &out, 0, 200.0, 420.0)));
    let red = pixel(&mut e, &out, 1, 200.0, 250.0);
    assert!(red[0] > 150 && red[1] < 80, "{red:?}");
    // Rasterlinien sind vorhanden (nicht nur weiß): eine Spalte über eine Rasterweite prüfen.
    let any_line = (0..20).any(|dy| {
        let p = pixel(&mut e, &out, 1, 400.5, 600.0 + dy as f32);
        p[0] < 245
    });
    assert!(any_line);
    // Nur ausgewählte Seiten.
    let only = e
        .export_pdf(
            &doc,
            &ExportOptions {
                pages: Some(vec![1]),
                ..ExportOptions::default()
            },
        )
        .unwrap();
    assert_eq!(e.inspect(&only).unwrap().page_count(), 1);
}

#[test]
fn export_on_rotated_page_lands_where_drawn() {
    let Some(mut e) = engine() else { return };
    let src = asset(ink_pdf::sample_pdf(&["Quer"], true).unwrap());
    let info = e.open(&src).unwrap();
    let (w, h) = info.page_sizes[0];
    assert!(w > h, "gedrehte Seite ist quer: {w}×{h}");
    let mut doc = Document::new("Gedreht");
    let id = doc.add_asset(src);
    *doc.pages[0] = Page::new(
        PageSize::from_dimensions(w, h),
        Background::Pdf {
            asset: id,
            page: 0,
            paper: PaperTemplate::blank(),
        },
    );
    // Kurzer dicker Strich nahe oben links der angezeigten Seite.
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(60.0, 100.0), (120.0, 100.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        10.0,
    ));
    let out = asset(e.export_pdf(&doc, &ExportOptions::default()).unwrap());
    e.open(&out).unwrap();
    assert!(dark(pixel(&mut e, &out, 0, 90.0, 100.0)));
    assert!(!dark(pixel(&mut e, &out, 0, 90.0, 130.0)));
    assert!(!dark(pixel(
        &mut e,
        &out,
        0,
        (w - 90.0).max(0.0),
        (h - 100.0).max(0.0)
    )));
}

#[test]
fn export_draws_dashes_and_arrow_heads() {
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Linien");
    let Item::Stroke(mut s) = stroke(
        &[(100.0, 200.0), (300.0, 200.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    ) else {
        unreachable!()
    };
    s.style.dash = ink_core::line_style::LineDash::Dashed;
    s.style.ends = ink_core::line_style::LineEnds::Arrow;
    doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
    let out = asset(e.export_pdf(&doc, &ExportOptions::default()).unwrap());
    e.open(&out).unwrap();
    // Strich 11 pt, Lücke 7 pt: bei 105 Strich, bei 114,5 Lücke.
    assert!(dark(pixel(&mut e, &out, 0, 105.0, 200.0)));
    assert!(!dark(pixel(&mut e, &out, 0, 114.5, 200.0)));
    // Pfeilspitze ist breiter als die Linie.
    assert!(dark(pixel(&mut e, &out, 0, 292.0, 202.0)));
}

#[test]
fn export_fills_and_hatches_shapes() {
    use ink_core::fill::{FillPattern, ShapeFill};
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Füllung");
    for (x, pattern) in [(100.0, FillPattern::Solid), (300.0, FillPattern::Hatch)] {
        let Item::Stroke(mut s) = stroke(
            &[
                (x, 100.0),
                (x + 120.0, 100.0),
                (x + 120.0, 220.0),
                (x, 220.0),
                (x, 100.0),
            ],
            PenKind::Ballpoint,
            Rgba::BLACK,
            1.0,
        ) else {
            unreachable!()
        };
        s.style.fill = Some(ShapeFill {
            color: Rgba::rgb(220, 0, 0),
            pattern,
        });
        doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
    }
    let out = asset(e.export_pdf(&doc, &ExportOptions::default()).unwrap());
    e.open(&out).unwrap();
    let red = |p: [u8; 4]| p[0] > 150 && p[1] < 80;
    assert!(red(pixel(&mut e, &out, 0, 160.0, 160.0)));
    // Schraffur: rote Linien, dazwischen weiß.
    let row: Vec<bool> = (0..12)
        .map(|i| {
            let p = pixel(&mut e, &out, 0, 340.0 + i as f32, 160.0);
            u32::from(p[0]) > u32::from(p[1]) + 40
        })
        .collect();
    assert!(row.iter().any(|&r| r) && row.iter().any(|&r| !r), "{row:?}");
}

#[test]
fn png_export_has_png_signature() {
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("PNG");
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(10.0, 10.0), (100.0, 100.0)],
        PenKind::Highlighter,
        Rgba {
            a: 100,
            ..Rgba::rgb(255, 230, 0)
        },
        12.0,
    ));
    let png = e.export_png(&doc, 0, 72.0).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let jpg = e.export_jpg(&doc, 0, 72.0, 85).unwrap();
    assert_eq!(&jpg[..3], b"\xFF\xD8\xFF");
    let img = image::load_from_memory(&jpg).unwrap();
    assert!(img.width() > 500);
}

#[test]
fn thumbnail_shows_strokes_and_is_cached() {
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Vorschau");
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(20.0, 100.0), (580.0, 100.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        8.0,
    ));
    let img = e.thumbnail(&doc, 0, 200).unwrap();
    assert_eq!(img.width(), 200);
    let a4_ratio = PageSize::A4.dimensions().1 / PageSize::A4.dimensions().0;
    assert!((img.height() as f32 / 200.0 - a4_ratio).abs() < 0.02);
    // Strich bei y = 100 pt → 100 * 200/595 ≈ 34 px.
    let y = (100.0 * 200.0 / PageSize::A4.dimensions().0) as u32;
    let p = img.get_pixel(100, y).0;
    assert!(dark(p), "Strich fehlt im Vorschaubild: {p:?}");
    assert!(!dark(img.get_pixel(100, y + 30).0));

    // Über den Dienst: Datei rendern, zwischenspeichern, beim zweiten Mal aus dem Cache.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("v.snote");
    let cache = dir.path().join("cache").join("v.png");
    ink_format::save(&doc, &file).unwrap();
    let service = ink_pdf::PdfService::start(|| {}).unwrap();
    for _ in 0..2 {
        service
            .thumbnail(file.clone(), Some(cache.clone()), 120)
            .unwrap();
        let ev = loop {
            if let Some(ev) = service.poll().into_iter().next() {
                break ev;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        match ev {
            ink_pdf::ServiceEvent::Thumbnail { result, .. } => {
                assert_eq!(result.unwrap().width, 120);
            }
            other => panic!("unerwartet: {other:?}"),
        }
        assert!(cache.exists());
    }
}

#[test]
fn export_places_images_with_crop_and_orientation() {
    use ink_core::document::ImageItem;
    let Some(mut e) = engine() else { return };
    // 2×2: oben rot | blau, unten grün | schwarz.
    let mut img = image::RgbaImage::new(2, 2);
    img.put_pixel(0, 0, image::Rgba([255, 0, 0, 255]));
    img.put_pixel(1, 0, image::Rgba([0, 0, 255, 255]));
    img.put_pixel(0, 1, image::Rgba([0, 255, 0, 255]));
    img.put_pixel(1, 1, image::Rgba([0, 0, 0, 255]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let mut doc = Document::default();
    let id = doc.add_asset(Asset::new(AssetKind::Png, "q.png", png));
    let full = ImageItem::new(
        id.clone(),
        [2, 2],
        ink_core::Point::new(150.0, 150.0),
        100.0,
    );
    // Zweites Bild: nur die rechte Hälfte.
    let half = ImageItem::new(id, [2, 2], ink_core::Point::new(400.0, 150.0), 100.0)
        .with_crop([0.5, 0.0, 1.0, 1.0]);
    let layer = doc.pages[0].active_layer_mut();
    layer.items.push(Item::Image(full));
    layer.items.push(Item::Image(half));
    let bytes = e.export_png(&doc, 0, 72.0).unwrap();
    let out = image::load_from_memory(&bytes).unwrap().to_rgba8();
    let at = |x: u32, y: u32| out.get_pixel(x, y).0;
    let near = |p: [u8; 4], c: [u8; 3]| {
        p[..3]
            .iter()
            .zip(c)
            .all(|(a, b)| (i32::from(*a) - i32::from(b)).abs() < 60)
    };
    assert!(
        near(at(120, 120), [255, 0, 0]),
        "oben links {:?}",
        at(120, 120)
    );
    assert!(
        near(at(180, 120), [0, 0, 255]),
        "oben rechts {:?}",
        at(180, 120)
    );
    assert!(
        near(at(120, 180), [0, 255, 0]),
        "unten links {:?}",
        at(120, 180)
    );
    assert!(
        near(at(180, 180), [0, 0, 0]),
        "unten rechts {:?}",
        at(180, 180)
    );
    // Zugeschnitten: Die rechte Hälfte bleibt an ihrer Stelle (x 400–450), links ist leer.
    assert!(
        near(at(425, 120), [0, 0, 255]),
        "Ausschnitt {:?}",
        at(425, 120)
    );
    assert!(
        near(at(375, 120), [255, 255, 255]),
        "abgeschnitten {:?}",
        at(375, 120)
    );
    assert!(near(at(150, 400), [255, 255, 255]), "Rest weiß");
}

#[test]
fn export_writes_text_fields_as_real_text() {
    use ink_core::document::TextItem;
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Text");
    doc.pages[0]
        .active_layer_mut()
        .items
        .push(Item::Text(TextItem::new(
            "Grüße aus Köln\nZweite Zeile".into(),
            vec!["Grüße aus Köln".into(), "Zweite Zeile".into()],
            24.0,
            Rgba::BLACK,
            300.0,
            ink_core::Point::new(100.0, 100.0),
        )));
    let bytes = e.export_pdf(&doc, &ExportOptions::default()).unwrap();
    let out = asset(bytes);
    e.open(&out).unwrap();
    let text = e.page_text(&out.id, 0).unwrap();
    assert!(text.contains("Grüße aus Köln"), "{text:?}");
    assert!(text.contains("Zweite Zeile"), "{text:?}");
    // Erste Zeile oben (y ≈ 100–131), zweite darunter; Text ist dunkel gerendert.
    let first = (100..135).any(|y| dark(pixel(&mut e, &out, 0, 108.0, y as f32)));
    let second = (131..166).any(|y| dark(pixel(&mut e, &out, 0, 108.0, y as f32)));
    assert!(first && second);
    assert!(!(170..200).any(|y| dark(pixel(&mut e, &out, 0, 108.0, y as f32))));
}

#[test]
fn pdf_with_notes_is_visible_and_reloads_editable() {
    let Some(mut e) = engine() else { return };
    let original = ink_pdf::sample_pdf(&["Seite eins", "Seite zwei"], false).unwrap();
    // Frisch öffnen: keine eingebettete Notiz, feste IDs.
    let a = e
        .load_pdf_document(original.clone(), "Übung", "Übung.pdf")
        .unwrap();
    assert!(!a.embedded);
    let b = e
        .load_pdf_document(original.clone(), "Übung", "Übung.pdf")
        .unwrap();
    assert_eq!(a.doc.pages[1].id, b.doc.pages[1].id);
    assert_eq!(a.doc.pages.len(), 2);

    let mut doc = a.doc;
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(100.0, 400.0), (300.0, 400.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        6.0,
    ));
    let saved = e.pdf_with_notes(&doc, None).unwrap();

    // Andere Programme sehen die Striche; der Originaltext bleibt Text.
    let out = asset(saved.clone());
    assert_eq!(e.open(&out).unwrap().page_count(), 2);
    assert!(e.page_text(&out.id, 1).unwrap().contains("zwei"));
    assert!(dark(pixel(&mut e, &out, 0, 200.0, 400.0)));

    // Wieder öffnen: Striche sind bearbeitbar, Hintergrund ist das Original
    // (ohne eingebrannte Striche, sonst würden sie doppelt gezeichnet).
    let re = e
        .load_pdf_document(saved.clone(), "Übung", "Übung.pdf")
        .unwrap();
    assert!(re.embedded);
    assert_eq!(re.doc.pages[0].item_count(), 1);
    assert_eq!(re.doc.pages[0].id, doc.pages[0].id);
    let bg = re.doc.assets.values().next().unwrap();
    assert_eq!(&*bg.data, original.as_slice());

    // Erneut speichern ersetzt die eingebettete Notiz (nicht zwei Anhänge).
    let again = e.pdf_with_notes(&re.doc, None).unwrap();
    let re2 = e.load_pdf_document(again, "Übung", "Übung.pdf").unwrap();
    assert!(re2.embedded);
    assert_eq!(re2.doc.pages[0].item_count(), 1);
}

#[test]
fn pdf_with_notes_keeps_original_bytes_and_does_not_embed_it_twice() {
    let Some(mut e) = engine() else { return };
    let original = ink_pdf::sample_pdf(&["Eins", "Zwei", "Quer"], true).unwrap();
    let loaded = e
        .load_pdf_document(original.clone(), "Skript", "Skript.pdf")
        .unwrap();
    let mut doc = loaded.doc;
    let (w, h) = doc.pages[2].size.dimensions();
    assert!(w > h);
    // Gedrehte Seite: Strich oben links der angezeigten Seite.
    doc.pages[2].active_layer_mut().items.push(stroke(
        &[(60.0, 100.0), (120.0, 100.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        10.0,
    ));
    doc.pages[0].active_layer_mut().items.push(stroke(
        &[(100.0, 400.0), (300.0, 400.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        6.0,
    ));
    let saved = e.pdf_with_notes(&doc, None).unwrap();
    // Original Byte für Byte am Anfang; dahinter nur Notizen (die eingebettete
    // Notiz enthält das Original nicht noch einmal).
    assert!(saved.starts_with(&original));
    assert!(saved.len() - original.len() < original.len() / 2 + 20_000);

    let out = asset(saved.clone());
    assert_eq!(e.open(&out).unwrap().page_count(), 3);
    assert!(
        e.page_text(&out.id, 1).unwrap().contains("Zwei"),
        "Originaltext bleibt"
    );
    assert!(dark(pixel(&mut e, &out, 0, 200.0, 400.0)));
    assert!(
        !dark(pixel(&mut e, &out, 1, 200.0, 400.0)),
        "Seite ohne Notizen unverändert"
    );
    assert!(
        dark(pixel(&mut e, &out, 2, 90.0, 100.0)),
        "gedrehte Seite: dort, wo gezeichnet"
    );
    assert!(!dark(pixel(&mut e, &out, 2, 90.0, 130.0)));

    let re = e
        .load_pdf_document(saved.clone(), "Skript", "Skript.pdf")
        .unwrap();
    assert!(re.embedded && !re.notes_lost);
    assert_eq!(re.doc.pages, doc.pages, "Striche verlustfrei bearbeitbar");
    let bg = re.doc.assets.values().next().unwrap();
    assert_eq!(
        &*bg.data,
        original.as_slice(),
        "Hintergrund ist das saubere Original"
    );

    assert_eq!(re.outside, Outside::Unchanged);
}

/// Setzt eine Markierung auf Seite 1, wie es Edge oder Acrobat tun.
fn highlight(pdf: &mut lopdf::Document) {
    let page = *pdf.get_pages().get(&1).unwrap();
    let annot = pdf.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Square",
        "Rect" => vec![400.into(), 100.into(), 500.into(), 200.into()],
        "IC" => vec![0.into(), 0.into(), 0.into()],
        "C" => vec![0.into(), 0.into(), 0.into()],
        "F" => 4,
    });
    let form = pdf.add_object(lopdf::Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        },
        b"0 g 0 0 100 100 re f".to_vec(),
    ));
    pdf.get_dictionary_mut(annot)
        .unwrap()
        .set("AP", dictionary! { "N" => form });
    pdf.get_dictionary_mut(page)
        .unwrap()
        .set("Annots", vec![lopdf::Object::Reference(annot)]);
}

/// PDF mit einem Strich auf jeder Seite, gespeichert von der App.
fn saved_with_strokes(e: &mut Engine, original: Vec<u8>) -> (Document, Vec<u8>) {
    let mut doc = e
        .load_pdf_document(original, "Skript", "Skript.pdf")
        .unwrap()
        .doc;
    for (i, page) in doc.pages.iter_mut().enumerate() {
        let y = 300.0 + 100.0 * i as f32;
        page.active_layer_mut().items.push(stroke(
            &[(100.0, y), (300.0, y)],
            PenKind::Ballpoint,
            Rgba::BLACK,
            6.0,
        ));
    }
    let saved = e.pdf_with_notes(&doc, None).unwrap();
    (doc, saved)
}

fn assert_merged(e: &mut Engine, changed: Vec<u8>, before: &Document) {
    let got = e
        .load_pdf_document(changed, "Skript", "Skript.pdf")
        .unwrap();
    assert_eq!(got.outside, Outside::Merged);
    assert!(got.embedded && !got.notes_lost);
    for (a, b) in got.doc.pages.iter().zip(&before.pages) {
        assert_eq!(a.id, b.id);
        assert_eq!(a.layers, b.layers, "Striche bleiben bearbeitbar");
    }
    // Hintergrund: fremde Markierung ja, eigene Striche nein (sonst doppelt).
    let bg = got.doc.used_assets()[0].clone();
    assert_eq!(e.open(&bg).unwrap().page_count(), before.pages.len());
    assert!(dark(pixel(e, &bg, 0, 450.0, 692.0)), "fremde Markierung");
    assert!(!dark(pixel(e, &bg, 0, 200.0, 300.0)), "Strich doppelt");
    assert!(e.page_text(&bg.id, 0).unwrap().contains("Eins"));

    // Speichern in dieselbe Datei behält beides, auch beim nächsten Öffnen.
    let again = e.pdf_with_notes(&got.doc, None).unwrap();
    let out = asset(again.clone());
    e.open(&out).unwrap();
    assert!(dark(pixel(e, &out, 0, 450.0, 692.0)));
    assert!(dark(pixel(e, &out, 0, 200.0, 300.0)));
    let re = e.load_pdf_document(again, "Skript", "Skript.pdf").unwrap();
    assert_eq!(re.outside, Outside::Unchanged);
    assert_eq!(re.doc.pages, got.doc.pages);
}

#[test]
fn changes_by_other_programs_are_merged_and_strokes_stay_editable() {
    let Some(mut e) = engine() else { return };
    let original = ink_pdf::sample_pdf(&["Eins", "Zwei"], false).unwrap();
    let (doc, saved) = saved_with_strokes(&mut e, original);

    // Angehängt (inkrementell gespeichert, wie Acrobat).
    let prev = lopdf::Document::load_mem(&saved).unwrap();
    let page = *prev.get_pages().get(&1).unwrap();
    let mut inc = lopdf::IncrementalDocument::create_from(saved.clone(), prev);
    inc.opt_clone_object_to_new_document(page).unwrap();
    let mut whole = lopdf::Document::load_mem(&saved).unwrap();
    highlight(&mut whole);
    for (id, obj) in &whole.objects {
        if *id == page || !inc.get_prev_documents().has_object(*id) {
            inc.new_document.objects.insert(*id, obj.clone());
        }
    }
    inc.new_document.max_id = whole.max_id;
    let mut appended = Vec::new();
    inc.save_to(&mut appended).unwrap();
    assert!(appended.starts_with(&saved));
    assert_merged(&mut e, appended, &doc);

    // Komplett neu geschrieben (wie Edge).
    let mut rewritten = Vec::new();
    whole.save_to(&mut rewritten).unwrap();
    assert!(!rewritten.starts_with(&saved[..saved.len() / 2]));
    assert_merged(&mut e, rewritten, &doc);
}

#[test]
fn burned_in_notes_are_reported_and_never_drawn_twice() {
    let Some(mut e) = engine() else { return };
    let original = ink_pdf::sample_pdf(&["Eins", "Zwei"], false).unwrap();
    let (_, saved) = saved_with_strokes(&mut e, original);
    // Ein Programm erzeugt den Seiteninhalt neu: Die Notizen sind nicht mehr trennbar.
    let mut other = lopdf::Document::load_mem(&saved).unwrap();
    let page = *other.get_pages().get(&1).unwrap();
    let id = other.add_object(lopdf::Stream::new(
        lopdf::Dictionary::new(),
        b"0 g 100 400 200 20 re f".to_vec(),
    ));
    other
        .get_dictionary_mut(page)
        .unwrap()
        .set("Contents", lopdf::Object::Reference(id));
    let mut rewritten = Vec::new();
    other.save_to(&mut rewritten).unwrap();
    let lost = e
        .load_pdf_document(rewritten, "Skript", "Skript.pdf")
        .unwrap();
    assert!(!lost.embedded && lost.notes_lost);
    assert!(lost.doc.pages.iter().all(|p| p.item_count() == 0));
}

#[test]
fn pages_sharing_resources_show_their_own_notes() {
    let Some(mut e) = engine() else { return };
    // Word, LaTeX und viele andere: ein Ressourcen-Objekt für alle Seiten.
    let original = ink_pdf::sample_pdf(&["Eins", "Zwei"], false).unwrap();
    let mut pdf = lopdf::Document::load_mem(&original).unwrap();
    let pages: Vec<_> = pdf.get_pages().into_values().collect();
    let shared = pdf
        .get_dictionary(pages[0])
        .unwrap()
        .get(b"Resources")
        .unwrap()
        .clone();
    let shared = match shared {
        lopdf::Object::Reference(id) => id,
        direct => pdf.add_object(direct),
    };
    for p in pages {
        pdf.get_dictionary_mut(p)
            .unwrap()
            .set("Resources", lopdf::Object::Reference(shared));
    }
    let mut original = Vec::new();
    pdf.save_to(&mut original).unwrap();

    let (_, saved) = saved_with_strokes(&mut e, original);
    let out = asset(saved);
    e.open(&out).unwrap();
    // Strich auf Seite 1 bei y = 300, auf Seite 2 bei y = 400.
    assert!(dark(pixel(&mut e, &out, 0, 200.0, 300.0)));
    assert!(!dark(pixel(&mut e, &out, 0, 200.0, 400.0)));
    assert!(dark(pixel(&mut e, &out, 1, 200.0, 400.0)));
}

fn noisy_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let v = ((x * 7 + y * 13) ^ (x * y)) as u8;
        image::Rgb([v, v.wrapping_mul(3), 255 - v])
    });
    let mut out = Vec::new();
    img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
        &mut out, 90,
    ))
    .unwrap();
    out
}

#[test]
fn export_keeps_jpegs_unchanged_and_shrinks_only_on_request() {
    let Some(mut e) = engine() else { return };
    let jpeg = noisy_jpeg(2400, 1600);
    let mut doc = Document::new("Foto");
    let a = Asset::new(ink_core::asset::AssetKind::Jpeg, "foto.jpg", jpeg.clone());
    let id = doc.add_asset(a);
    doc.pages[0]
        .active_layer_mut()
        .items
        .push(Item::Image(ink_core::document::ImageItem::new(
            id,
            [2400, 1600],
            ink_core::geom::Point::new(300.0, 300.0),
            200.0,
        )));
    let normal = e.export_pdf(&doc, &ExportOptions::default()).unwrap();
    assert!(
        normal.windows(jpeg.len()).any(|w| w == jpeg.as_slice()),
        "JPEG-Daten unverändert eingebettet"
    );
    let small = e
        .export_pdf(
            &doc,
            &ExportOptions {
                pages: None,
                shrink_images: true,
                ..ExportOptions::default()
            },
        )
        .unwrap();
    assert!(
        small.len() * 4 < normal.len(),
        "{} vs {}",
        small.len(),
        normal.len()
    );
    // Die Notiz selbst bleibt unverändert.
    assert_eq!(doc.assets.values().next().unwrap().data.len(), jpeg.len());
    let out = asset(small);
    assert_eq!(e.open(&out).unwrap().page_count(), 1);
}

#[test]
fn page_chars_select_text_like_the_search() {
    let Some(mut e) = engine() else { return };
    let a = asset(ink_pdf::sample_pdf(&["Hallo Schreibapp"], true).unwrap());
    e.open(&a).unwrap();
    let a0 = asset(ink_pdf::sample_pdf(&["Hallo Schreibapp"], false).unwrap());
    e.open(&a0).unwrap();
    let chars = e.page_chars(&a0.id, 0).unwrap();
    assert!(chars.len() >= 16, "{}", chars.len());
    // Boxen liegen wie die Suchtreffer (App-Koordinaten).
    let hit = e.search(&a0.id, "schreibapp").unwrap()[0].rects[0];
    let s_idx = chars.iter().position(|c| c.ch == 'S').unwrap();
    let s = chars[s_idx].rect;
    assert!(
        (s[0] - hit[0]).abs() < 3.0 && s[1] < hit[3] && s[3] > hit[1],
        "{s:?} {hit:?}"
    );
    // Von „S“ bis zum letzten Buchstaben ziehen ergibt das Wort und eine Zeile.
    let (mx, my) = ((s[0] + s[2]) * 0.5, (s[1] + s[3]) * 0.5);
    let start = ink_pdf::text::char_at(&chars, mx, my, 4.0).unwrap();
    let end = ink_pdf::text::char_at(&chars, hit[2] + 30.0, my, 40.0).unwrap();
    let range = ink_pdf::text::ordered(end, start);
    assert_eq!(ink_pdf::text::text_of(&chars, range.clone()), "Schreibapp");
    assert_eq!(ink_pdf::text::line_rects(&chars, range).len(), 1);
    // Gedrehte Seite liefert ebenfalls Zeichen (Boxen auf der gedrehten Seite).
    let rot = e.page_chars(&a.id, 0).unwrap();
    assert!(rot.iter().any(|c| c.ch == 'H' && c.has_box()));
}

#[test]
fn area_image_contains_pdf_and_notes() {
    let Some(mut e) = engine() else { return };
    let a = asset(ink_pdf::sample_pdf(&["Hallo"], false).unwrap());
    let info = e.open(&a).unwrap();
    let (w, h) = info.page_sizes[0];
    let mut doc = Document::default();
    let mut page = Page::new(
        PageSize::from_dimensions(w, h),
        Background::Pdf {
            asset: a.id.clone(),
            page: 0,
            paper: PaperTemplate::blank(),
        },
    );
    page.active_layer_mut().items.push(stroke(
        &[(300.0, 300.0), (400.0, 300.0)],
        PenKind::Ballpoint,
        Rgba::rgb(0, 0, 0),
        6.0,
    ));
    doc.pages = vec![page.into()];
    doc.add_asset(a.clone());
    let img = e
        .render_area(&doc, 0, [280.0, 280.0, 420.0, 320.0], 560)
        .unwrap();
    // 140 × 40 pt mit 4 px/pt.
    assert_eq!((img.width(), img.height()), (560, 160));
    // Strich in der Mitte dunkel, Rand weiß.
    let mid = img.get_pixel(280, 80).0;
    assert!(dark(mid), "{mid:?}");
    assert!(!dark(img.get_pixel(5, 5).0));
    // Bereich mit dem PDF-Text oben links ist nicht leer.
    let txt = e
        .render_area(&doc, 0, [40.0, 30.0, 200.0, 75.0], 400)
        .unwrap();
    assert!(txt.pixels().any(|p| dark(p.0)));
    assert!(
        e.render_area(&doc, 0, [10.0, 10.0, 10.0, 10.0], 100)
            .is_err()
    );
}

/// Alle Anmerkungs-Wörterbücher einer Seite (lopdf).
fn page_annots(pdf: &lopdf::Document, page: u32) -> Vec<lopdf::Dictionary> {
    let id = pdf.get_pages()[&page];
    let Ok(arr) = pdf.get_dictionary(id).unwrap().get(b"Annots") else {
        return Vec::new();
    };
    let arr = match arr {
        lopdf::Object::Reference(r) => pdf.get_object(*r).unwrap().as_array().unwrap().clone(),
        o => o.as_array().unwrap().clone(),
    };
    arr.iter()
        .map(|o| {
            pdf.get_dictionary(o.as_reference().unwrap())
                .unwrap()
                .clone()
        })
        .collect()
}

fn rect_of(d: &lopdf::Dictionary) -> [f32; 4] {
    let r = d.get(b"Rect").unwrap().as_array().unwrap();
    let v: Vec<f32> = r.iter().map(|o| o.as_float().unwrap()).collect();
    [v[0], v[1], v[2], v[3]]
}

#[test]
fn export_writes_links_as_pdf_link_annotations() {
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Links");
    let paper = || Background::Paper(PaperTemplate::blank());
    doc.pages = vec![
        Page::new(PageSize::A4, paper()).into(),
        Page::new(PageSize::A4, paper()).into(),
    ];
    let mut web = stroke(
        &[(100.0, 100.0), (200.0, 120.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    );
    web.extra_mut().set_link(Some("example.org".into()));
    let mut jump = stroke(
        &[(100.0, 300.0), (150.0, 300.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    );
    jump.extra_mut().set_link(Some("Seite 2".into()));
    let plain = stroke(
        &[(50.0, 500.0), (90.0, 500.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    );
    doc.pages[0]
        .active_layer_mut()
        .items
        .extend([web, jump, plain]);

    let bytes = e.export_pdf(&doc, &ExportOptions::default()).unwrap();
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    let annots = page_annots(&pdf, 1);
    assert_eq!(
        annots.len(),
        2,
        "nur verlinkte Elemente bekommen einen Link"
    );
    let uri = annots
        .iter()
        .find(|d| d.get(b"A").is_ok())
        .expect("Webadresse als /URI");
    assert_eq!(uri.get(b"Subtype").unwrap().as_name().unwrap(), b"Link");
    let action = uri.get(b"A").unwrap().as_dict().unwrap();
    assert_eq!(action.get(b"S").unwrap().as_name().unwrap(), b"URI");
    assert_eq!(
        action.get(b"URI").unwrap().as_str().unwrap(),
        b"https://example.org"
    );
    // Über dem Strich (App y nach unten → PDF y nach oben, Seite 842 pt hoch).
    let [x0, y0, x1, y1] = rect_of(uri);
    assert!(x0 <= 100.0 && x1 >= 200.0, "{x0} {x1}");
    assert!(y0 <= 842.0 - 120.0 && y1 >= 842.0 - 100.0, "{y0} {y1}");
    // Seitenlink springt auf die zweite Seite.
    let dest = annots
        .iter()
        .find_map(|d| d.get(b"Dest").ok())
        .expect("Seitenlink als /Dest");
    let target = dest.as_array().unwrap()[0].as_reference().unwrap();
    assert_eq!(target, pdf.get_pages()[&2]);
    // pdfium liest den Link ebenfalls.
    let check = ink_pdf::pdfium()
        .unwrap()
        .load_pdf_from_byte_vec(bytes, None)
        .unwrap();
    let page = check.pages().get(0).unwrap();
    assert_eq!(page.links().len(), 2);

    // Nur Seite 1 exportiert: Seitenlink fällt weg, Webadresse bleibt.
    let one = e
        .export_pdf(
            &doc,
            &ExportOptions {
                pages: Some(vec![0]),
                ..ExportOptions::default()
            },
        )
        .unwrap();
    let pdf = lopdf::Document::load_mem(&one).unwrap();
    assert_eq!(page_annots(&pdf, 1).len(), 1);
}

fn subtypes(annots: &[lopdf::Dictionary]) -> Vec<String> {
    let mut v: Vec<String> = annots
        .iter()
        .map(|d| String::from_utf8_lossy(d.get(b"Subtype").unwrap().as_name().unwrap()).into())
        .collect();
    v.sort();
    v
}

#[test]
fn export_editable_writes_ink_highlight_and_freetext() {
    let Some(mut e) = engine() else { return };
    let mut doc = Document::new("Anmerkungen");
    doc.pages = vec![Page::new(PageSize::A4, Background::Paper(PaperTemplate::blank())).into()];
    let ink = stroke(
        &[(100.0, 100.0), (200.0, 140.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    );
    let marks = ink_core::annot::markup_strokes(
        ink_core::annot::MarkupKind::Highlight,
        &[[100.0, 300.0, 250.0, 314.0]],
        Rgba::rgb(255, 230, 0),
        "markierter Text",
    );
    let text = ink_core::document::TextItem::new(
        "Grüße".into(),
        Vec::new(),
        14.0,
        Rgba::BLACK,
        120.0,
        ink_core::geom::Point::new(100.0, 500.0),
    );
    let layer = doc.pages[0].active_layer_mut();
    layer.items.push(ink);
    layer.items.extend(marks.into_iter().map(Item::Stroke));
    layer.items.push(Item::Text(text));

    // Standard: alles eingebrannt, keine Anmerkungen (unverändert wie bisher).
    let burnt = e.export_pdf(&doc, &ExportOptions::default()).unwrap();
    let pdf = lopdf::Document::load_mem(&burnt).unwrap();
    assert!(page_annots(&pdf, 1).is_empty());

    let editable = e
        .export_pdf(
            &doc,
            &ExportOptions {
                editable_annots: true,
                ..ExportOptions::default()
            },
        )
        .unwrap();
    let pdf = lopdf::Document::load_mem(&editable).unwrap();
    let annots = page_annots(&pdf, 1);
    assert_eq!(subtypes(&annots), ["FreeText", "Highlight", "Ink"]);
    let hl = annots
        .iter()
        .find(|d| d.get(b"QuadPoints").is_ok())
        .unwrap();
    assert_eq!(
        hl.get(b"Contents").unwrap().as_str().unwrap(),
        b"markierter Text"
    );
    let ft = annots.iter().find(|d| d.get(b"DA").is_ok()).unwrap();
    assert!(ft.get(b"Contents").is_ok());
    for a in &annots {
        assert!(a.get(b"AP").is_ok(), "jede Anmerkung hat eine Darstellung");
    }
    // Die Seite selbst enthält keine Handschrift mehr, pdfium liest die Anmerkungen.
    let check = ink_pdf::pdfium()
        .unwrap()
        .load_pdf_from_byte_vec(editable.clone(), None)
        .unwrap();
    let page = check.pages().get(0).unwrap();
    use pdfium_render::prelude::PdfPageObjectsCommon;
    assert_eq!(page.annotations().len(), 3);
    assert_eq!(page.objects().len(), 0, "nichts eingebrannt");
    // Sichtbar: Darstellung wird gerendert (dunkle Pixel am Strich).
    let img = page
        .render_with_config(
            &pdfium_render::prelude::PdfRenderConfig::new()
                .scale_page_by_factor(1.0)
                .render_annotations(true),
        )
        .unwrap()
        .as_image()
        .unwrap()
        .to_rgba8();
    let p = img.get_pixel(150, 120);
    assert!(p.0[0] < 100, "Strich sichtbar: {p:?}");
}

#[test]
fn redacted_text_is_gone_from_export() {
    let Some(mut e) = engine() else { return };
    let original = ink_pdf::sample_pdf(&["Geheim 4711", "Offen 0815"], false).unwrap();
    let mut doc = e
        .load_pdf_document(original, "Akte", "Akte.pdf")
        .unwrap()
        .doc;
    // Text der ersten Seite steht bei PDF-y 780 (24 pt) → App-y ≈ 40–68.
    let r = ink_core::Rect::new(
        ink_core::Point::new(40.0, 30.0),
        ink_core::Point::new(400.0, 80.0),
    );
    let layer = doc.pages[0].active_layer_mut();
    layer
        .items
        .push(Item::Stroke(ink_core::redact::redaction(r)));
    let mut link = stroke(
        &[(60.0, 50.0), (90.0, 50.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        2.0,
    );
    link.extra_mut().set_link(Some("example.org/geheim".into()));
    layer.items.push(link);
    layer.items.push(stroke(
        &[(100.0, 400.0), (300.0, 400.0)],
        PenKind::Ballpoint,
        Rgba::BLACK,
        6.0,
    ));

    for editable_annots in [false, true] {
        let bytes = e
            .export_pdf(
                &doc,
                &ExportOptions {
                    editable_annots,
                    ..ExportOptions::default()
                },
            )
            .unwrap();
        assert!(
            !bytes.windows(6).any(|w| w == b"Geheim"),
            "kein Klartext in der Datei"
        );
        let out = asset(bytes.clone());
        assert_eq!(e.open(&out).unwrap().page_count(), 2);
        let first = e.page_text(&out.id, 0).unwrap();
        assert!(
            !first.contains("Geheim") && !first.contains("4711"),
            "{first}"
        );
        assert!(e.page_text(&out.id, 1).unwrap().contains("Offen"));
        // Schwarz über dem Text, Handschrift bleibt sichtbar, Rest weiß.
        assert!(dark(pixel(&mut e, &out, 0, 200.0, 55.0)));
        assert!(dark(pixel(&mut e, &out, 0, 200.0, 400.0)));
        assert!(!dark(pixel(&mut e, &out, 0, 200.0, 600.0)));
        // Keine Anmerkungen (auch kein Link) auf der geschwärzten Seite.
        let pdf = lopdf::Document::load_mem(&bytes).unwrap();
        assert!(page_annots(&pdf, 1).is_empty());
    }

    // Ohne Schwärzung bleibt der Text Text (Standard-Export unverändert).
    doc.pages[0]
        .active_layer_mut()
        .items
        .retain(|it| !ink_core::redact::is_redaction(it));
    let out = asset(e.export_pdf(&doc, &ExportOptions::default()).unwrap());
    e.open(&out).unwrap();
    assert!(e.page_text(&out.id, 0).unwrap().contains("Geheim"));
}
