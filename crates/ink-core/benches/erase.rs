//! Benchmark: Radieren auf einer dicht beschriebenen Seite.
//!
//! Gemessen wird eine komplette Radierbewegung (Stift runter → hoch, 240
//! Stift-Ereignisse) wie in der App: Treffertest + Teilung pro Ereignis, einmal
//! pro Frame (alle 4 Ereignisse) die Aufbereitung der Netze für die GPU, am Ende
//! der Undo-Schritt.
//!
//! * `alt_…`: Ablauf bis Meilenstein 3 (ganze Seite neu tessellieren usw.).
//! * `neu_…`: optimierter Ablauf (Kapseln, Bounding-Box-Cache, Blöcke, Diff-Undo).
//!
//! Aufruf: `cargo bench -p ink-core --bench erase`

mod common;

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use ink_core::eraser::EraserMode;
use std::hint::black_box;

const MODES: [(&str, EraserMode); 2] = [
    ("punktuell", EraserMode::Partial),
    ("ganzer_strich", EraserMode::WholeStroke),
];
const RADII: [f32; 2] = [3.0, 30.0];

fn bench(c: &mut Criterion) {
    let layer = common::dense_layer(36, 40);
    let path = common::eraser_path(240);

    let mut group = c.benchmark_group("alt_radierbewegung_240_events");
    group.sample_size(10);
    for (name, mode) in MODES {
        for radius in RADII {
            group.bench_with_input(BenchmarkId::new(name, radius), &radius, |b, &r| {
                b.iter(|| black_box(common::run_gesture_legacy(&layer, &path, r, mode)));
            });
        }
    }
    group.finish();

    let mut group = c.benchmark_group("neu_radierbewegung_240_events");
    for (name, mode) in MODES {
        for radius in RADII {
            group.bench_with_input(BenchmarkId::new(name, radius), &radius, |b, &r| {
                b.iter_batched(
                    || common::prepared_page(&layer),
                    |(mut page, mut mesh, mut counter)| {
                        black_box(common::run_gesture_new(
                            &mut page,
                            &mut mesh,
                            &mut counter,
                            &path,
                            r,
                            mode,
                        ))
                    },
                    BatchSize::LargeInput,
                );
            });
        }
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
