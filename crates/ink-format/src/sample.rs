//! Beispieldokumente mit realistischer Handschrift (für Tests und Messungen).
//!
//! Die Punkte entstehen wie beim echten Stift: Positionen aus physischen
//! Pixeln umgerechnet (volle `f32`-Mantisse), Druck in 4096 Stufen, langsam
//! wechselnde Neigung, Zeitstempel im Takt von ~4–8 ms. Deterministisch.

use ink_core::Document;
use ink_core::document::{Item, Page, PageSize};
use ink_core::paper::{Background, PaperTemplate};
use ink_core::stroke::{Stroke, StrokePoint, StrokeStyle};

/// Einfacher, reproduzierbarer Zufallsgenerator (xorshift).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// Gleichverteilt in `0..1`.
    #[allow(clippy::cast_precision_loss)]
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Ein handschriftlicher Strich (Buchstabenbogen) ab `(x, y)`.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn stroke_at(x: f32, y: f32, points: usize, seed: u64) -> Stroke {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut s = Stroke::new(StrokeStyle::default());
    // Surface: ~1,5 physische Pixel je Punkt-Einheit bei 150 % Skalierung.
    let px_per_pt = 1.5_f32 * 96.0 / 72.0;
    let (mut px, mut py) = (x * px_per_pt, y * px_per_pt);
    let mut angle = rng.unit() * std::f32::consts::TAU;
    let turn = (rng.unit() - 0.5) * 0.35;
    let mut pressure = 1200.0 + rng.unit() * 1500.0;
    let (mut tx, mut ty) = (
        (rng.unit() * 60.0 - 30.0) as i8,
        (rng.unit() * 60.0 - 30.0) as i8,
    );
    let mut t = 0u32;
    for k in 0..points {
        angle += turn + (rng.unit() - 0.5) * 0.2;
        let step = 1.2 + rng.unit() * 1.6;
        px += angle.cos() * step + (rng.unit() - 0.5) * 0.25;
        py += angle.sin() * step + (rng.unit() - 0.5) * 0.25;
        pressure = (pressure + (rng.unit() - 0.5) * 180.0).clamp(80.0, 4095.0);
        if k % 9 == 0 {
            tx = tx.saturating_add((rng.unit() * 3.0) as i8 - 1);
            ty = ty.saturating_add((rng.unit() * 3.0) as i8 - 1);
        }
        t += 4 + (rng.unit() * 4.0) as u32;
        let mut p = StrokePoint::new(px / px_per_pt, py / px_per_pt, pressure.round() / 4095.0);
        p.tilt_x = tx;
        p.tilt_y = ty;
        p.t_ms = t;
        s.points.push(p);
    }
    s
}

/// Dokument mit `pages` A4-Seiten (liniert) und je `strokes` Strichen à ~`points` Punkten,
/// zeilenweise wie Mitschrift verteilt.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn handwriting(pages: usize, strokes: usize, points: usize) -> Document {
    let mut doc = Document::new("Mitschrift");
    doc.pages.clear();
    let mut seed = 1u64;
    for _ in 0..pages {
        let mut page = Page::new(PageSize::A4, Background::Paper(PaperTemplate::default()));
        let per_line = 14usize;
        for i in 0..strokes {
            let line = i / per_line;
            let col = i % per_line;
            let x = 50.0 + col as f32 * 35.0;
            let y = 80.0 + (line % 28) as f32 * 26.0;
            seed += 1;
            let n = points / 2 + (seed as usize * 7919) % points.max(1);
            page.active_layer_mut()
                .items
                .push(Item::Stroke(stroke_at(x, y, n, seed)));
        }
        doc.pages.push(page.into());
    }
    doc
}
