//! Format 4: verlustfreie Strichdaten, alte Dateien, eingebettete Notizen.

use ink_core::asset::{Asset, AssetKind};
use ink_core::document::Item;
use ink_format::sample;
use std::io::Cursor;

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

#[test]
fn strokes_survive_save_and_load_bit_exact() {
    let doc = sample::handwriting(3, 120, 60);
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages.len(), doc.pages.len());
    for (a, b) in doc.pages.iter().zip(&back.pages) {
        assert_eq!(a, b);
        for (x, y) in a.visible_items().zip(b.visible_items()) {
            let (Item::Stroke(x), Item::Stroke(y)) = (x, y) else {
                panic!("Strich erwartet");
            };
            for (p, q) in x.points.iter().zip(&y.points) {
                assert_eq!(
                    (p.x.to_bits(), p.y.to_bits(), p.pressure.to_bits()),
                    (q.x.to_bits(), q.y.to_bits(), q.pressure.to_bits())
                );
                assert_eq!((p.tilt_x, p.tilt_y, p.t_ms), (q.tilt_x, q.tilt_y, q.t_ms));
            }
        }
    }
    // Speichern → Laden → Speichern ergibt dieselben Seitendaten (kein Drift).
    let again = ink_format::to_bytes(&back, None).unwrap();
    let (third, _) = ink_format::read_marked_from(Cursor::new(&again)).unwrap();
    assert_eq!(third.pages, doc.pages);
}

#[test]
fn files_of_format_3_still_load() {
    let doc = ink_format::load(&fixture("format-v3.snote")).unwrap();
    assert_eq!(doc.title, "Altes Format");
    assert_eq!(doc.pages.len(), 3);
    assert_eq!(doc.pages[0].title, "Erste Seite");
    // Lesezeichenfarben gab es noch nicht.
    assert!(doc.pages.iter().all(|p| p.bookmark_color.is_none()));
    // Neuere optionale Felder fehlen in alten Dateien.
    assert!(doc.pages.iter().all(|p| p.scale.is_none()));
    assert!(doc.learn.is_none());
    // Dieselben Striche wie beim Erzeugen (deterministische Beispielschrift).
    let expected = sample::handwriting(2, 30, 40);
    let strokes = |p: &ink_core::document::Page| -> Vec<Vec<ink_core::StrokePoint>> {
        p.visible_items()
            .filter_map(|i| match i {
                Item::Stroke(s) => Some(s.points.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(strokes(&doc.pages[0]), strokes(&expected.pages[0]));
    assert_eq!(strokes(&doc.pages[1]), strokes(&expected.pages[1]));
    let items = &doc.pages[0].layers[0].items;
    assert!(items.iter().any(|i| matches!(i, Item::Image(_))));
    assert!(
        items
            .iter()
            .any(|i| matches!(i, Item::Text(t) if t.text == "Grüße"))
    );
    assert_eq!(doc.assets.len(), 1, "Bild ist dabei");
    // Neu gespeichert ist es Format 4 und wieder ladbar.
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages, doc.pages);
    assert!(bytes.len() < std::fs::metadata(fixture("format-v3.snote")).unwrap().len() as usize);
}

#[test]
fn line_style_survives_save_and_old_strokes_stay_solid() {
    use ink_core::line_style::{LineDash, LineEnds};
    let old = ink_format::load(&fixture("format-v3.snote")).unwrap();
    for item in old.pages[0].visible_items() {
        if let Item::Stroke(s) = item {
            assert_eq!(s.style.dash, LineDash::Solid);
            assert_eq!(s.style.ends, LineEnds::None);
            assert!(s.style.fill.is_none());
            assert!(s.curve.is_none());
        }
    }
    let mut doc = sample::handwriting(1, 4, 20);
    let mut n = 0;
    for layer in &mut doc.pages[0].layers {
        for item in &mut layer.items {
            if let Item::Stroke(s) = item {
                s.style.dash = LineDash::DashDot;
                s.style.ends = LineEnds::DoubleArrow;
                s.style.fill = Some(ink_core::fill::ShapeFill {
                    color: ink_core::Rgba::with_alpha(10, 20, 30, 90),
                    pattern: ink_core::fill::FillPattern::CrossHatch,
                });
                s.curve = Some(vec![
                    ink_core::Point::new(1.0, 2.0),
                    ink_core::Point::new(30.0, 5.0),
                    ink_core::Point::new(60.0, -4.0),
                ]);
                n += 1;
            }
        }
    }
    assert!(n > 0);
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages, doc.pages);
}

#[test]
fn note_embedded_in_host_file_does_not_contain_it_twice() {
    let host = b"%PDF-1.7 Originalinhalt ......................".repeat(500);
    let mut doc = sample::handwriting(1, 10, 30);
    let asset = Asset::new(AssetKind::Pdf, "Skript.pdf", host.clone());
    let id = asset.id.clone();
    doc.add_asset(asset);
    doc.pages[0].background = ink_core::paper::Background::Pdf {
        asset: id.clone(),
        page: 0,
        paper: ink_core::paper::PaperTemplate::blank(),
    };
    let full = ink_format::to_bytes(&doc, None).unwrap();
    let slim = ink_format::to_bytes_in_host(&doc, None, &id).unwrap();
    assert!(
        slim.len() + host.len() / 2 < full.len() + 1,
        "{} vs {}",
        slim.len(),
        full.len()
    );

    // Die fertige Datei: Original + Erweiterung.
    let mut file = host.clone();
    file.extend_from_slice(b"\n% Erweiterung mit Notizen\n");
    let (back, _) = ink_format::read_marked_from_host(Cursor::new(&slim), &file).unwrap();
    assert_eq!(back.pages, doc.pages);
    assert_eq!(
        back.assets.get(&id).map(|a| a.data.to_vec()),
        Some(host.clone())
    );

    // Wurde die PDF von einem anderen Programm umgeschrieben, passt die Prüfsumme nicht.
    let mut changed = file.clone();
    changed[10] = b'X';
    assert!(ink_format::read_marked_from_host(Cursor::new(&slim), &changed).is_err());
    assert!(
        ink_format::read_marked_from(Cursor::new(&slim)).is_err(),
        "ohne Host nicht ladbar"
    );
}

#[test]
fn old_files_have_no_markups_and_markups_survive_saving() {
    use ink_core::annot::{self, AnnotationKind, MarkupKind};
    let doc = ink_format::load(&fixture("format-v3.snote")).unwrap();
    // Alte Datei: nur das Lesezeichen (Seitentitel), keine Markierungen.
    let list = annot::collect(&doc);
    assert!(
        list.iter()
            .all(|a| !matches!(a.kind, AnnotationKind::Markup(_)))
    );
    assert!(list.iter().any(|a| a.kind == AnnotationKind::Bookmark));

    let mut doc = sample::handwriting(1, 5, 30);
    let strokes = annot::markup_strokes(
        MarkupKind::Squiggly,
        &[[10.0, 10.0, 120.0, 22.0], [10.0, 26.0, 60.0, 38.0]],
        ink_core::Rgba::rgb(200, 0, 0),
        "zwei Zeilen",
    );
    for s in strokes {
        doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
    }
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages, doc.pages);
    let marks: Vec<_> = annot::collect(&back)
        .into_iter()
        .filter(|a| a.kind == AnnotationKind::Markup(MarkupKind::Squiggly))
        .collect();
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].text, "zwei Zeilen");
}

#[test]
fn old_files_have_no_redactions_and_redactions_survive_saving() {
    use ink_core::redact;
    let old = ink_format::load(&fixture("format-v3.snote")).unwrap();
    assert!(!old.pages.iter().any(|p| redact::page_has_redaction(p)));

    let mut doc = sample::handwriting(2, 5, 30);
    let r = ink_core::Rect::new(
        ink_core::Point::new(20.0, 30.0),
        ink_core::Point::new(200.0, 50.0),
    );
    doc.pages[1]
        .active_layer_mut()
        .items
        .push(Item::Stroke(redact::redaction(r)));
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages, doc.pages);
    assert!(!redact::page_has_redaction(&back.pages[0]));
    assert!(redact::page_has_redaction(&back.pages[1]));
}
