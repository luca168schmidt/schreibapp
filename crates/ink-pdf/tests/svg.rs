//! SVG-Export mit echter pdfium-Bibliothek (PDF-Hintergrund gerastert).
//! Ohne Bibliothek wird der Test mit Hinweis übersprungen.

use ink_core::asset::{Asset, AssetKind};
use ink_core::document::{Document, Item, Page, PageSize};
use ink_core::paper::{Background, PaperTemplate};
use ink_core::{PenKind, Rgba, Stroke, StrokePoint, StrokeStyle};
use ink_pdf::Engine;

fn line(y: f32) -> Item {
    let mut s = Stroke::new(StrokeStyle {
        pen: PenKind::Ballpoint,
        color: Rgba::BLACK,
        width: 4.0,
        ..StrokeStyle::default()
    });
    for (i, x) in [100.0, 200.0, 300.0].into_iter().enumerate() {
        s.push(StrokePoint::new(x, y, 1.0), i as f32);
    }
    Item::Stroke(s)
}

#[test]
fn svg_of_pdf_page_and_of_selection() {
    let mut e = match Engine::new() {
        Ok(e) => e,
        Err(err) => {
            eprintln!("SVG-Test übersprungen: {err}");
            return;
        }
    };
    let src = Asset::new(
        AssetKind::Pdf,
        "t.pdf",
        ink_pdf::sample_pdf(&["Original"], false).unwrap(),
    );
    let mut doc = Document::new("Test");
    let id = doc.add_asset(src);
    *doc.pages[0] = Page::new(
        PageSize::from_dimensions(595.0, 842.0),
        Background::Pdf {
            asset: id,
            page: 0,
            paper: PaperTemplate::blank(),
        },
    );
    let a = line(400.0);
    let b = line(600.0);
    let keep = a.id();
    doc.pages[0].active_layer_mut().items.push(a);
    doc.pages[0].active_layer_mut().items.push(b);

    let svg = String::from_utf8(e.export_svg(&doc, 0, None).unwrap()).unwrap();
    assert!(svg.contains("viewBox=\"0 0 595"), "{}", &svg[..300]);
    assert!(svg.contains("data:image/png;base64,iVBOR"));
    assert_eq!(svg.matches("<path").count(), 2);

    let svg = String::from_utf8(e.export_svg(&doc, 0, Some(&[keep])).unwrap()).unwrap();
    assert!(!svg.contains("<image"));
    assert_eq!(svg.matches("<path").count(), 1);
    assert!(e.export_svg(&doc, 0, Some(&[])).is_err());
    assert!(e.export_svg(&doc, 5, None).is_err());
}

/// Eine geschwärzte Seite steckt nur als Bild in der SVG, nicht als Striche.
#[test]
fn svg_does_not_leak_redacted_strokes() {
    let mut e = match Engine::new() {
        Ok(e) => e,
        Err(err) => {
            eprintln!("SVG-Test übersprungen: {err}");
            return;
        }
    };
    let mut doc = Document::new("Test");
    let secret = line(400.0);
    let id = secret.id();
    doc.pages[0].active_layer_mut().items.push(secret);
    doc.pages[0]
        .active_layer_mut()
        .items
        .push(Item::Stroke(ink_core::redact::redaction(
            ink_core::geom::Rect::new(
                ink_core::Point::new(80.0, 380.0),
                ink_core::Point::new(320.0, 420.0),
            ),
        )));
    let svg = String::from_utf8(e.export_svg(&doc, 0, None).unwrap()).unwrap();
    assert_eq!(svg.matches("<path").count(), 0);
    assert!(svg.contains("data:image/png;base64,iVBOR"));
    // Der verdeckte Strich allein darf auch nicht heraus.
    assert!(e.export_svg(&doc, 0, Some(&[id])).is_err());
}
