//! Leistungsmessung mit sehr viel Handschrift (nicht Teil der Tests).
//! Aufruf: `cargo run --release -p ink-pdf --example viel_schrift`

#![allow(clippy::unwrap_used, clippy::cast_precision_loss)]

use ink_core::document::{Document, Item, Page};
use ink_core::erase_session::EraseStroke;
use ink_core::eraser::EraserMode;
use ink_core::mesh_cache::{ChunkedMesh, Counter};
use ink_core::{Point, Stroke, StrokePoint, StrokeStyle};
use std::time::Instant;

const PAGES: usize = 30;
const STROKES_PER_PAGE: usize = 800;
const POINTS_PER_STROKE: usize = 40;

/// Ein „Buchstabe“: kleine Schleife mit leichtem Zittern.
fn letter(x: f32, y: f32, seed: usize) -> Stroke {
    let mut s = Stroke::new(StrokeStyle::default());
    for i in 0..POINTS_PER_STROKE {
        let t = i as f32 / POINTS_PER_STROKE as f32 * 6.0;
        let wob = ((seed * 31 + i * 7) % 13) as f32 * 0.05;
        s.push(
            StrokePoint::new(
                x + t * 1.5 + (t * 2.0).sin() * 2.0,
                y + (t * 3.0).cos() * 4.0 + wob,
                0.5,
            ),
            0.0,
        );
    }
    s
}

fn page() -> Page {
    let mut p = Page::default();
    for k in 0..STROKES_PER_PAGE {
        let col = k % 40;
        let row = k / 40;
        p.active_layer_mut().items.push(Item::Stroke(letter(
            40.0 + col as f32 * 13.0,
            60.0 + row as f32 * 36.0,
            k,
        )));
    }
    p
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn strokes(p: &Page) -> Vec<&Stroke> {
    p.visible_items().filter_map(Item::as_stroke).collect()
}

fn main() {
    let mut doc = Document::new("Viel Schrift");
    doc.pages = (0..PAGES).map(|_| page().into()).collect();
    let real: usize = doc
        .pages
        .iter()
        .flat_map(|p| p.visible_items())
        .filter_map(Item::as_stroke)
        .map(|s| s.points.len())
        .sum();
    println!("tatsächliche Punkte: {real}");
    println!(
        "{PAGES} Seiten × {STROKES_PER_PAGE} Striche × {POINTS_PER_STROKE} Punkte = {} Punkte",
        PAGES * STROKES_PER_PAGE * POINTS_PER_STROKE
    );

    // Volle Seite erstmals in Dreiecke zerlegen (Öffnen / Hineinscrollen).
    let t = Instant::now();
    let mut mesh = ChunkedMesh::default();
    let mut counter = Counter::default();
    mesh.sync(&strokes(&doc.pages[0]), &mut counter);
    println!("Seite erstmals aufbauen:        {:7.2} ms", ms(t));

    // Schreiben: ein neuer Strich auf einer vollen Seite.
    let mut p = doc.pages[0].clone();
    let mut worst = 0.0_f64;
    for k in 0..50 {
        p.active_layer_mut()
            .items
            .push(Item::Stroke(letter(60.0 + k as f32 * 5.0, 700.0, k)));
        let t = Instant::now();
        mesh.sync(&strokes(&p), &mut counter);
        worst = worst.max(ms(t));
    }
    println!("Neuer Strich, schlechtester:    {worst:7.2} ms");

    // Radieren quer über die volle Seite (Punkt-Radierer, 3 Ereignisse pro Frame).
    let path: Vec<Point> = (0..240)
        .map(|i| Point::new(30.0 + i as f32 * 2.2, 200.0 + (i as f32 * 0.2).sin() * 60.0))
        .collect();
    let mut session = EraseStroke::begin(&p, path[0], 6.0, EraserMode::Partial);
    let mut worst = 0.0_f64;
    for chunk in path.chunks(3) {
        let t = Instant::now();
        let mut dirty = false;
        for &q in chunk {
            dirty |= session.move_to(&mut p, q).is_some();
        }
        if dirty {
            mesh.sync(&strokes(&p), &mut counter);
        }
        worst = worst.max(ms(t));
    }
    let _ = session.finish(&p);
    println!("Radier-Frame, schlechtester:    {worst:7.2} ms");

    // Autosave: Kopie im UI-Thread, Schreiben im Hintergrund.
    let t = Instant::now();
    let copy = doc.clone();
    println!("Dokument kopieren (UI-Thread):  {:7.2} ms", ms(t));
    let t = Instant::now();
    let bytes = ink_format::to_bytes(&copy, None).unwrap();
    println!(
        "Als .snote schreiben:           {:7.2} ms, {:.1} MB",
        ms(t),
        bytes.len() as f64 / 1e6
    );
    let t = Instant::now();
    let back = ink_format::read_marked_from(std::io::Cursor::new(&bytes)).unwrap();
    println!(".snote laden:                   {:7.2} ms", ms(t));
    drop(back);

    let Ok(mut e) = ink_pdf::Engine::new() else {
        println!("pdfium fehlt, PDF-Messung übersprungen");
        return;
    };
    if std::env::var_os("VIEL_SCHRIFT_PROBE").is_some() {
        let mut one = Document::new("Probe");
        one.pages = vec![doc.pages[0].clone()];
        std::fs::write("/tmp/probe.pdf", e.pdf_with_notes(&one, None).unwrap()).unwrap();
    }
    let t = Instant::now();
    let pdf = e.pdf_with_notes(&doc, None).unwrap();
    println!(
        "Als PDF mit Notizen schreiben:  {:7.2} ms, {:.1} MB",
        ms(t),
        pdf.len() as f64 / 1e6
    );
}
