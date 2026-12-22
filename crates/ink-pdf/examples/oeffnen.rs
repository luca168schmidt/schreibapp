//! Misst, wie lange das Laden großer PDFs dauert (ohne Lesen vom Datenträger).
//! Aufruf: `cargo run --release -p ink-pdf --example oeffnen`

#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use std::time::Instant;

fn main() {
    let engine = ink_pdf::Engine::new().unwrap();
    let mut writer = ink_pdf::Engine::new().unwrap();
    for (pages, strokes, mb) in [(30, 0, 5), (300, 0, 100), (300, 300, 100), (300, 300, 0)] {
        // Ballast als PDF-Kommentar: große Datei ohne große Bilder.
        let mut doc = ink_core::document::Document::new("Messung");
        doc.pages = (0..pages)
            .map(|_| ink_core::document::Page::default().into())
            .collect();
        let plain = writer
            .export_pdf(&doc, &ink_pdf::ExportOptions::default())
            .unwrap();
        let mut bytes = plain;
        if mb > 0 {
            let mut x = 1u32;
            bytes.push(b'%');
            bytes.extend((0..mb * 1_000_000).map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                32 + ((x >> 24) as u8 % 90)
            }));
            bytes.push(b'\n');
            let tail = b"%%EOF\n";
            bytes.extend_from_slice(tail);
        }
        if strokes > 0 {
            let mut l = engine.load_pdf_document(bytes, "Messung", "m.pdf").unwrap();
            let notes = ink_format::sample::handwriting(pages, strokes, 40);
            for (p, src) in l.doc.pages.iter_mut().zip(&notes.pages) {
                p.active_layer_mut().items = src.layers[0].items.clone();
            }
            bytes = writer.pdf_with_notes(&l.doc, None).unwrap();
        }
        let len = bytes.len();
        let t = Instant::now();
        let l = engine.load_pdf_document(bytes, "Messung", "m.pdf").unwrap();
        println!(
            "{pages} Seiten, {strokes} Striche je Seite, {:.0} MB: {:.0?} (Notiz: {})",
            len as f64 / 1e6,
            t.elapsed(),
            l.embedded
        );
    }
}
