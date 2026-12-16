//! Dateigrößen messen: Mitschrift als `.snote` und große PDF mit Notizen.
//! Aufruf: `cargo run --release -p ink-pdf --example dateigroesse -- <große.pdf>`

#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use ink_core::document::Item;
use std::time::Instant;

fn mb(n: usize) -> f64 {
    n as f64 / 1_000_000.0
}

fn strokes(doc: &ink_core::Document) -> (usize, usize) {
    let mut s = 0;
    let mut p = 0;
    for page in &doc.pages {
        for it in page.visible_items() {
            if let Item::Stroke(st) = it {
                s += 1;
                p += st.points.len();
            }
        }
    }
    (s, p)
}

fn main() {
    // A: Mitschrift ohne PDF, 30 Seiten mit je 400 Strichen.
    let doc = ink_format::sample::handwriting(30, 400, 40);
    let (s, p) = strokes(&doc);
    let t = Instant::now();
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let w = t.elapsed();
    let t = Instant::now();
    let (back, _) = ink_format::read_marked_from(std::io::Cursor::new(&bytes)).unwrap();
    let r = t.elapsed();
    assert_eq!(back.pages, doc.pages, "verlustfrei");
    println!(
        "Mitschrift: {} Seiten, {s} Striche, {p} Punkte → .snote {:.2} MB ({:.1} Bytes/Punkt), schreiben {w:.0?}, laden {r:.0?}",
        doc.pages.len(),
        mb(bytes.len()),
        bytes.len() as f64 / p as f64
    );

    // B: große PDF, Notizen auf den ersten 20 Seiten.
    let Some(path) = std::env::args().nth(1) else {
        return;
    };
    let pdf = std::fs::read(&path).unwrap();
    let mut engine = ink_pdf::Engine::new().unwrap();
    let mut loaded = engine
        .load_pdf_document(pdf.clone(), "Vorlesung", "Vorlesung.pdf")
        .unwrap();
    let notes = ink_format::sample::handwriting(20, 300, 40);
    for (page, src) in loaded.doc.pages.iter_mut().zip(&notes.pages) {
        page.active_layer_mut().items = src.layers[0].items.clone();
    }
    let (s, p) = strokes(&loaded.doc);
    let t = Instant::now();
    let out = engine.pdf_with_notes(&loaded.doc, None).unwrap();
    let w = t.elapsed();
    let t = Instant::now();
    let again = engine
        .load_pdf_document(out.clone(), "Vorlesung", "Vorlesung.pdf")
        .unwrap();
    let r = t.elapsed();
    assert!(again.embedded);
    assert_eq!(strokes(&again.doc), (s, p), "Striche wieder bearbeitbar");
    let out2 = engine.pdf_with_notes(&again.doc, None).unwrap();
    println!(
        "PDF {:.2} MB, {} Seiten + {s} Striche ({p} Punkte) → PDF mit Notizen {:.2} MB (Zuwachs {:.2} MB), \
         schreiben {w:.0?}, wieder öffnen {r:.0?}; erneut gespeichert {:.2} MB",
        mb(pdf.len()),
        loaded.doc.pages.len(),
        mb(out.len()),
        mb(out.len()) - mb(pdf.len()),
        mb(out2.len())
    );
    if let Ok(dst) = std::env::var("DATEIGROESSE_PDF") {
        std::fs::write(dst, &out).unwrap();
    }
}
