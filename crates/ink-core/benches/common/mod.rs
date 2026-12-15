//! Testdaten für Radier-Benchmarks: eine dicht beschriebene A4-Seite.
#![allow(dead_code)]

use ink_core::document::{Item, Layer};
use ink_core::geom::Point;
use ink_core::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};

/// Deterministischer Pseudozufall.
struct Lcg(u32);
impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
}

/// Seite mit `lines` Zeilen à 12 Wörtern à 4 Strichen, je Strich `points` Punkte.
/// 36 Zeilen × 48 Striche ≈ 1 700 Striche – eine voll beschriebene Seite.
pub fn dense_layer(lines: usize, points: usize) -> Layer {
    let mut rng = Lcg(7);
    let mut layer = Layer::default();
    let style = StrokeStyle::default_for(PenKind::Fountain);
    for line in 0..lines {
        let y0 = 40.0 + line as f32 * 21.0;
        for word in 0..12 {
            let x0 = 30.0 + word as f32 * 45.0;
            for letter in 0..4 {
                let mut s = Stroke::new(style.clone());
                let lx = x0 + letter as f32 * 9.0;
                for i in 0..points {
                    let t = i as f32 / points as f32;
                    let a = t * std::f32::consts::TAU * 1.5;
                    let p = StrokePoint::new(
                        lx + t * 8.0 + a.cos() * 2.5 + rng.next() * 0.3,
                        y0 + a.sin() * 5.0 + rng.next() * 0.3,
                        0.4 + 0.5 * rng.next(),
                    );
                    s.push(p, 0.0);
                }
                layer.items.push(Item::Stroke(s));
            }
        }
    }
    layer
}

/// Radierpfad wie vom Stift: viele dicht liegende Abtastpunkte (240 Hz) quer über die Seite.
pub fn eraser_path(events: usize) -> Vec<Point> {
    (0..events)
        .map(|i| {
            let t = i as f32 / events as f32;
            Point::new(40.0 + t * 500.0, 60.0 + t * 600.0 + (t * 40.0).sin() * 15.0)
        })
        .collect()
}

use ink_core::edit;
use ink_core::eraser::EraserMode;
use ink_core::tessellate::{self, LayeredMesh, TessOptions};

/// Ereignisse pro Frame (240-Hz-Stift, 60-Hz-Bildschirm).
pub const EVENTS_PER_FRAME: usize = 4;

/// Bisheriger Ablauf der App (Meilenstein 3, vor der Optimierung).
/// Gibt die Anzahl der Dreiecke zurück, die pro Frame neu erzeugt und hochgeladen wurden (Summe).
pub fn run_gesture_legacy(layer: &Layer, path: &[Point], r: f32, mode: EraserMode) -> usize {
    let mut items = layer.items.clone();
    let original = items.clone();
    let mut dirty = false;
    let mut uploaded = 0;
    let mut last = path[0];
    for (i, &p) in path.iter().enumerate() {
        if let Some(new) = edit::erase_items_along(&items, last, p, r, mode) {
            items = new;
            dirty = true;
        }
        last = p;
        if (i + 1) % EVENTS_PER_FRAME == 0 && dirty {
            // Ganze Seite neu tessellieren (so lief es in der App).
            let mut mesh = LayeredMesh::default();
            for it in &items {
                let Item::Stroke(s) = it;
                tessellate::tessellate_stroke(&mut mesh, s, TessOptions::default());
            }
            uploaded += mesh.ink.triangle_count() + mesh.highlight.triangle_count();
            dirty = false;
        }
    }
    let tx = edit::replace_layer(ink_core::id::PageId::new(), layer.id, original, items);
    uploaded + tx.changes.len()
}

use ink_core::document::Page;
use ink_core::erase_session::EraseStroke;
use ink_core::mesh_cache::{ChunkedMesh, Counter};

/// Seite mit der Testebene und fertig aufgebautem Block-Netz (Zustand vor dem Radieren).
pub fn prepared_page(layer: &Layer) -> (Page, ChunkedMesh, Counter) {
    let page = Page {
        layers: vec![layer.clone()],
        ..Page::default()
    };
    let mut counter = Counter::default();
    let mut mesh = ChunkedMesh::default();
    let strokes: Vec<&Stroke> = strokes_of(&page);
    mesh.sync(&strokes, &mut counter);
    (page, mesh, counter)
}

pub fn strokes_of(page: &Page) -> Vec<&Stroke> {
    page.visible_items()
        .map(|i| match i {
            Item::Stroke(s) => s,
        })
        .collect()
}

/// Neuer Ablauf: Kapsel pro Ereignis mit Bounding-Box-Cache, Teilung in der Liste,
/// einmal pro Frame nur geänderte Blöcke neu tessellieren, ein minimaler Undo-Schritt.
/// Gibt die Summe der pro Frame neu erzeugten Dreiecke zurück.
pub fn run_gesture_new(
    page: &mut Page,
    mesh: &mut ChunkedMesh,
    counter: &mut Counter,
    path: &[Point],
    r: f32,
    mode: EraserMode,
) -> usize {
    let mut session = EraseStroke::begin(page, path[0], r, mode);
    let mut dirty = false;
    let mut uploaded = 0;
    for (i, &p) in path.iter().enumerate() {
        dirty |= session.move_to(page, p).is_some();
        if (i + 1) % EVENTS_PER_FRAME == 0 && dirty {
            let strokes = strokes_of(page);
            uploaded += mesh.sync(&strokes, counter).rebuilt_triangles;
            dirty = false;
        }
    }
    let tx = session.finish(page);
    uploaded + tx.map_or(0, |t| t.changes.len())
}
