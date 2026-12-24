//! Zeitaufteilung einer Radierbewegung nach Phasen, alter und neuer Ablauf.
//! Aufruf: `cargo run --release -p ink-core --example erase_profile`

#[path = "../benches/common/mod.rs"]
mod common;

use ink_core::document::Item;
use ink_core::edit;
use ink_core::erase_session::EraseStroke;
use ink_core::eraser::EraserMode;
use ink_core::history::Change;
use ink_core::tessellate::{self, LayeredMesh, TessOptions};
use std::time::{Duration, Instant};

const VERTEX_BYTES: usize = 28;

fn tx_items(changes: &[Change]) -> usize {
    changes
        .iter()
        .map(|c| match c {
            Change::InsertItems { items, .. } | Change::RemoveItems { items, .. } => items.len(),
            _ => 0,
        })
        .sum()
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn main() {
    let layer = common::dense_layer(36, 40);
    let path = common::eraser_path(240);
    let points: usize = layer
        .items
        .iter()
        .filter_map(Item::as_stroke)
        .map(|s| s.points.len())
        .sum();
    println!(
        "Seite: {} Striche, {} Punkte; Radierpfad: {} Ereignisse, {} pro Frame\n",
        layer.items.len(),
        points,
        path.len(),
        common::EVENTS_PER_FRAME
    );
    for mode in [EraserMode::Partial, EraserMode::WholeStroke] {
        for r in [3.0_f32, 30.0, 80.0] {
            legacy(&layer, &path, r, mode);
            new(&layer, &path, r, mode);
            println!();
        }
    }
}

fn legacy(layer: &ink_core::Layer, path: &[ink_core::Point], r: f32, mode: EraserMode) {
    let mut items = layer.items.clone();
    let original = items.clone();
    let (mut t_erase, mut t_tess) = (Duration::ZERO, Duration::ZERO);
    let (mut frames, mut bytes, mut worst_frame) = (0usize, 0usize, Duration::ZERO);
    let (mut dirty, mut frame_time) = (false, Duration::ZERO);
    let mut last = path[0];
    for (i, &p) in path.iter().enumerate() {
        let t = Instant::now();
        if let Some(new) = edit::erase_items_along(&items, last, p, r, mode) {
            items = new;
            dirty = true;
        }
        let d = t.elapsed();
        t_erase += d;
        frame_time += d;
        last = p;
        if (i + 1) % common::EVENTS_PER_FRAME == 0 {
            if dirty {
                let t = Instant::now();
                let mut mesh = LayeredMesh::default();
                for it in &items {
                    let Some(s) = it.as_stroke() else { continue };
                    tessellate::tessellate_stroke(&mut mesh, s, TessOptions::default());
                }
                let d = t.elapsed();
                t_tess += d;
                frame_time += d;
                bytes += (mesh.ink.positions.len() + mesh.highlight.positions.len()) * VERTEX_BYTES;
                frames += 1;
                dirty = false;
            }
            worst_frame = worst_frame.max(frame_time);
            frame_time = Duration::ZERO;
        }
    }
    let t = Instant::now();
    let tx = edit::replace_layer(ink_core::id::PageId::new(), layer.id, original, items);
    let t_undo = t.elapsed();
    report(
        "alt",
        mode,
        r,
        path.len(),
        t_erase,
        t_tess,
        frames,
        bytes,
        worst_frame,
        t_undo,
        tx_items(&tx.changes),
    );
}

fn new(layer: &ink_core::Layer, path: &[ink_core::Point], r: f32, mode: EraserMode) {
    let (mut page, mut mesh, mut counter) = common::prepared_page(layer);
    let (mut t_erase, mut t_tess) = (Duration::ZERO, Duration::ZERO);
    let (mut frames, mut bytes, mut worst_frame) = (0usize, 0usize, Duration::ZERO);
    let (mut dirty, mut frame_time) = (false, Duration::ZERO);
    let t = Instant::now();
    let mut session = EraseStroke::begin(&page, path[0], r, mode);
    t_erase += t.elapsed();
    for (i, &p) in path.iter().enumerate() {
        let t = Instant::now();
        dirty |= session.move_to(&mut page, p).is_some();
        let d = t.elapsed();
        t_erase += d;
        frame_time += d;
        if (i + 1) % common::EVENTS_PER_FRAME == 0 {
            if dirty {
                let t = Instant::now();
                let strokes = common::strokes_of(&page);
                let stats = mesh.sync(&strokes, &mut counter);
                let d = t.elapsed();
                t_tess += d;
                frame_time += d;
                bytes += stats.rebuilt_vertices * VERTEX_BYTES;
                frames += 1;
                dirty = false;
            }
            worst_frame = worst_frame.max(frame_time);
            frame_time = Duration::ZERO;
        }
    }
    let t = Instant::now();
    let tx = session.finish(&page);
    let t_undo = t.elapsed();
    let n = tx.map_or(0, |t| tx_items(&t.changes));
    report(
        "neu",
        mode,
        r,
        path.len(),
        t_erase,
        t_tess,
        frames,
        bytes,
        worst_frame,
        t_undo,
        n,
    );
}

#[allow(clippy::too_many_arguments)]
fn report(
    label: &str,
    mode: EraserMode,
    r: f32,
    events: usize,
    t_erase: Duration,
    t_tess: Duration,
    frames: usize,
    bytes: usize,
    worst_frame: Duration,
    t_undo: Duration,
    undo_items: usize,
) {
    println!(
        "{label} {:>11} r={:>4}: Treffertest+Teilung {:>6.3} ms/Ereignis | Netze {:>6.2} ms/Frame ({frames} Frames) | Upload {:>5.2} MB/Frame | schlechtester Frame {:>6.2} ms | Undo {:>5.2} ms ({undo_items} Elemente)",
        format!("{mode:?}"),
        r,
        ms(t_erase) / events as f64,
        ms(t_tess) / frames.max(1) as f64,
        bytes as f64 / frames.max(1) as f64 / 1e6,
        ms(worst_frame),
        ms(t_undo),
    );
}
