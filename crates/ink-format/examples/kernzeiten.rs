//! Zeiten der Kernoperationen auf einer großen Mitschrift (für Ruckler-Suche).
//!
//! `cargo run --release -p ink-format --example kernzeiten [ziel.snote]`

use ink_core::document::Item;
use ink_core::geom::Point;
use ink_core::mesh_cache::{ChunkedMesh, Counter};
use ink_core::selection;
use ink_core::stroke::Stroke;
use std::collections::HashSet;
use std::time::Instant;

fn ms<T>(label: &str, runs: u32, mut f: impl FnMut() -> T) {
    let _ = f();
    let t = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(f());
    }
    let per = t.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
    println!("{label:<48} {per:>9.3} ms");
}

fn main() {
    let doc = ink_format::sample::handwriting(100, 400, 60);
    // Mit Pfad als Argument: Dokument zusätzlich speichern (zum Öffnen in der App).
    if let Some(path) = std::env::args().nth(1) {
        if let Err(e) = ink_format::save(&doc, std::path::Path::new(&path)) {
            eprintln!("Speichern fehlgeschlagen: {e}");
        }
        return;
    }
    let strokes: usize = doc.pages.iter().map(|p| p.item_count()).sum();
    println!("Dokument: {} Seiten, {strokes} Striche", doc.pages.len());
    let page = &doc.pages[0];

    ms("Dokument klonen (Autosave-Vorbereitung)", 10, || {
        doc.clone()
    });
    ms("Seite tief kopieren", 50, || ink_core::Page::clone(page));
    let copy = doc.clone();
    ms("Alle Seiten vergleichen (unverändert)", 10, || {
        doc.pages
            .iter()
            .zip(&copy.pages)
            .filter(|(a, b)| a == b)
            .count()
    });
    ms(".snote serialisieren", 3, || {
        ink_format::to_bytes(&doc, None).ok()
    });

    let lasso = vec![
        Point::new(0.0, 0.0),
        Point::new(600.0, 0.0),
        Point::new(600.0, 850.0),
        Point::new(0.0, 850.0),
    ];
    ms("Lasso über ganze Seite (400 Striche)", 20, || {
        selection::lasso_hits(page, &lasso)
    });
    let ids: HashSet<_> = page.visible_items().map(Item::id).collect();
    ms("Auswahl kopieren (collect_items)", 50, || {
        selection::collect_items(page, &ids)
    });
    let items = selection::collect_items(page, &ids);
    ms("Einfügen (paste_items)", 50, || {
        selection::paste_items(page, &items, Point::new(10.0, 10.0))
    });
    let t = selection::Affine::translate(Point::new(5.0, 5.0));
    ms("Verschieben (transform_items)", 50, || {
        selection::transform_items(page, &ids, &t)
    });
    // Auswahl ziehen, wie die App es tut: je Stiftpunkt alle Elemente abbilden,
    // je Frame einmal das Netz abgleichen (alle Elemente haben neue IDs).
    let drag = |n: usize| -> Vec<Item> {
        items
            .iter()
            .take(n)
            .map(|i| i.transformed(&t).with_new_id())
            .collect()
    };
    for n in [50, 400] {
        ms(
            &format!("Ziehen, {n} Striche: abbilden je Stiftpunkt"),
            50,
            || drag(n),
        );
        let rest: Vec<&Stroke> = items.iter().skip(n).filter_map(Item::as_stroke).collect();
        let mut mesh = ChunkedMesh::default();
        let mut counter = Counter::default();
        ms(&format!("Ziehen, {n} Striche: Netz je Frame"), 50, || {
            let moved = drag(n);
            let all: Vec<&Stroke> = moved
                .iter()
                .filter_map(Item::as_stroke)
                .chain(rest.iter().copied())
                .collect();
            mesh.sync(&all, &mut counter)
        });
    }
    ms("Radieren entlang 40 pt", 50, || {
        ink_core::edit::erase_items_along(
            &page.layers[0].items,
            Point::new(100.0, 100.0),
            Point::new(140.0, 110.0),
            6.0,
            ink_core::eraser::EraserMode::Partial,
        )
    });
    ms("Seiten-Mesh komplett aufbauen", 10, || {
        let s: Vec<&Stroke> = page.visible_items().filter_map(Item::as_stroke).collect();
        let mut m = ChunkedMesh::default();
        m.sync(&s, &mut Counter::default())
    });
    let s: Vec<&Stroke> = page.visible_items().filter_map(Item::as_stroke).collect();
    let mut m = ChunkedMesh::default();
    let mut c = Counter::default();
    m.sync(&s, &mut c);
    ms("Seiten-Mesh abgleichen ohne Änderung", 100, || {
        m.sync(&s, &mut c)
    });
    ms(
        "Alle Elemente aller Seiten durchlaufen (pro Frame?)",
        100,
        || {
            doc.pages
                .iter()
                .flat_map(|p| p.visible_items())
                .filter(|i| matches!(i, Item::Text(_)))
                .count()
        },
    );
    let gesture: Vec<Point> = (0..40)
        .map(|i| Point::new(100.0 + (i % 2) as f32 * 40.0, 90.0 + i as f32 * 0.5))
        .collect();
    ms("Durchstreichen-Geste prüfen", 50, || {
        ink_core::edit::scribble_delete(page, &gesture, 0.5)
    });
}
