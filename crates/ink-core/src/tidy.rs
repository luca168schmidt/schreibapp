//! Handschrift aufräumen: ausgewählte Schrift gerade ausrichten und
//! gleichmäßiger machen.
//!
//! 1. Striche werden zu Zeilen gruppiert (Mitte nahe der des Nachbarn).
//! 2. Je Zeile wird die Grundlinie geschätzt (Ausgleichsgerade durch die
//!    Unterkanten, Unterlängen beim zweiten Durchgang ausgenommen) und die Zeile
//!    so gedreht, dass sie waagerecht liegt.
//! 3. Buchstaben, die etwas über oder unter der Grundlinie enden, rücken an sie
//!    heran; Unterlängen bleiben.
//! 4. Zeilen mit deutlich anderer Schriftgröße werden behutsam (0,85–1,18)
//!    an die typische Größe angeglichen.
//!
//! Das Ergebnis ist ein einziger Undo-Schritt; das Original bleibt per
//! Rückgängig erhalten.

use crate::document::{Item, Page};
use crate::geom::{Point, Rect};
use crate::history::{Change, Transaction};
use crate::id::ItemId;
use crate::stroke::StrokePoint;
use std::collections::HashSet;

fn bounds(points: &[StrokePoint]) -> Rect {
    let mut r = Rect::EMPTY;
    for p in points {
        r.include_point(p.pos());
    }
    r
}

/// Grundlinie `y = a + b·x` einer Zeile und ihre Ausrichtung.
struct LineFit {
    a: f32,
    b: f32,
    pivot: Point,
    angle: f32,
    scale: f32,
    height: f32,
    members: Vec<usize>,
    /// Anzahl eigener Striche (danach folgen angehängte Einzelstriche).
    own: usize,
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// Ausgleichsgerade `y = a + b·x`.
fn fit(pts: &[(f32, f32)]) -> Option<(f32, f32)> {
    let n = pts.len() as f32;
    if pts.len() < 2 {
        return None;
    }
    let mx = pts.iter().map(|p| p.0).sum::<f32>() / n;
    let my = pts.iter().map(|p| p.1).sum::<f32>() / n;
    let sxx: f32 = pts.iter().map(|p| (p.0 - mx) * (p.0 - mx)).sum();
    let sxy: f32 = pts.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let b = if sxx > 1e-3 { sxy / sxx } else { 0.0 };
    Some((my - b * mx, b))
}

/// Neue Punkte je Strich (`None` = unverändert), in Eingabereihenfolge.
#[must_use]
pub fn tidy(strokes: &[&[StrokePoint]]) -> Vec<Option<Vec<StrokePoint>>> {
    let mut out: Vec<Option<Vec<StrokePoint>>> = vec![None; strokes.len()];
    let rects: Vec<Rect> = strokes.iter().map(|s| bounds(s)).collect();
    let Some(h) = median(
        rects
            .iter()
            .filter(|r| !r.is_empty())
            .map(Rect::height)
            .filter(|h| *h > 0.5)
            .collect(),
    ) else {
        return out;
    };
    // Schrift: nicht leer, nicht viel höher als die typische Schrift.
    let mut idx: Vec<usize> = (0..strokes.len())
        .filter(|&i| !rects[i].is_empty() && rects[i].height() <= h * 3.0)
        .collect();
    let cy = |i: usize| (rects[i].min.y + rects[i].max.y) * 0.5;
    idx.sort_by(|&a, &b| cy(a).total_cmp(&cy(b)));
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for i in idx {
        match lines.last_mut() {
            Some(line) if line.last().is_some_and(|&j| cy(i) - cy(j) <= h * 0.6) => line.push(i),
            _ => lines.push(vec![i]),
        }
    }
    // Einzelne Striche (i-Punkte, Akzente, Satzzeichen) hängen sich später an
    // die nächste Zeile und werden mit ihr gedreht, aber nicht eingerastet.
    let mut strays: Vec<usize> = Vec::new();
    lines.retain(|l| {
        if l.len() >= 2 {
            true
        } else {
            strays.extend_from_slice(l);
            false
        }
    });
    let line_heights: Vec<f32> = lines
        .iter()
        .filter_map(|l| median(l.iter().map(|&i| rects[i].height()).collect()))
        .collect();
    let target = median(line_heights.clone()).unwrap_or(h);
    let mut fits: Vec<LineFit> = Vec::new();
    for (line, &lh) in lines.iter().zip(&line_heights) {
        let bottoms: Vec<(f32, f32)> = line
            .iter()
            .map(|&i| ((rects[i].min.x + rects[i].max.x) * 0.5, rects[i].max.y))
            .collect();
        let Some((a0, b0)) = fit(&bottoms) else {
            continue;
        };
        // Zweiter Durchgang ohne Unterlängen (deutlich unter der Geraden).
        let core: Vec<(f32, f32)> = bottoms
            .iter()
            .copied()
            .filter(|&(x, y)| y - (a0 + b0 * x) <= lh * 0.25)
            .collect();
        let (a, b) = fit(&core).unwrap_or((a0, b0));
        let b = b.clamp(-0.4, 0.4);
        let x0 = line
            .iter()
            .map(|&i| rects[i].min.x)
            .fold(f32::MAX, f32::min);
        let scale = (target / lh.max(0.5)).clamp(0.85, 1.18);
        fits.push(LineFit {
            a,
            b,
            pivot: Point::new(x0, a + b * x0),
            angle: -b.atan(),
            scale: if (scale - 1.0).abs() < 0.04 {
                1.0
            } else {
                scale
            },
            height: lh,
            members: line.clone(),
            own: line.len(),
        });
    }
    for i in strays {
        let c = Point::new(
            (rects[i].min.x + rects[i].max.x) * 0.5,
            (rects[i].min.y + rects[i].max.y) * 0.5,
        );
        // Nächste Grundlinie, höchstens 1,5 Schrifthöhen entfernt.
        let best = fits
            .iter_mut()
            .map(|f| ((c.y - (f.a + f.b * c.x)).abs() / f.height.max(0.5), f))
            .filter(|(d, _)| *d <= 1.5)
            .min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((_, f)) = best {
            f.members.push(i);
        }
    }
    for f in &fits {
        let (sin, cos) = f.angle.sin_cos();
        let place = |p: Point| {
            let d = p - f.pivot;
            let r = Point::new(d.x * cos - d.y * sin, d.x * sin + d.y * cos);
            f.pivot + r * f.scale
        };
        for (k, &i) in f.members.iter().enumerate() {
            let pts = strokes[i];
            let moved: Vec<Point> = pts.iter().map(|p| place(p.pos())).collect();
            let bottom = moved.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            let d = bottom - f.pivot.y;
            // Fast auf der Grundlinie: heranrücken; Unterlängen und angehängte
            // Einzelstriche bleiben, wo sie relativ zur Zeile sind.
            let own = k < f.own && rects[i].height() > f.height * 0.4;
            let dy = if own && d.abs() <= f.height * f.scale * 0.3 {
                -d * 0.8
            } else {
                0.0
            };
            let new: Vec<StrokePoint> = pts
                .iter()
                .zip(moved)
                .map(|(p, q)| StrokePoint {
                    x: q.x,
                    y: q.y + dy,
                    ..*p
                })
                .collect();
            let changed = new
                .iter()
                .zip(pts.iter())
                .any(|(n, o)| n.pos().distance(o.pos()) > 1e-3);
            if changed {
                out[i] = Some(new);
            }
        }
    }
    out
}

/// Räumt die Striche der Auswahl auf. Ein Undo-Schritt; Rückgabe: Transaktion
/// und die IDs der Auswahl danach.
#[must_use]
pub fn tidy_items(page: &Page, ids: &HashSet<ItemId>) -> (Transaction, HashSet<ItemId>) {
    let mut found: Vec<(usize, usize, &crate::stroke::Stroke)> = Vec::new();
    let mut after = HashSet::new();
    for (li, layer) in page.layers.iter().enumerate() {
        for (at, item) in layer.items.iter().enumerate() {
            if !ids.contains(&item.id()) {
                continue;
            }
            match item {
                // Formen (gefüllt) und Textmarker gehören nicht zur Schrift.
                Item::Stroke(s)
                    if s.style.fill.is_none()
                        && s.curve.is_none()
                        && s.style.pen != crate::PenKind::Highlighter =>
                {
                    found.push((li, at, s));
                }
                _ => {
                    after.insert(item.id());
                }
            }
        }
    }
    let pts: Vec<&[StrokePoint]> = found.iter().map(|f| f.2.points.as_slice()).collect();
    let mut changes = Vec::new();
    for ((li, at, s), new) in found.iter().zip(tidy(&pts)) {
        let Some(points) = new else {
            after.insert(s.id);
            continue;
        };
        let mut n = (*s).clone();
        n.points = points;
        let n = Item::Stroke(n).with_new_id();
        after.insert(n.id());
        changes.push(Change::ReplaceItem {
            page: page.id,
            layer: page.layers[*li].id,
            at: *at,
            old: Item::Stroke((*s).clone()),
            new: n,
        });
    }
    (Transaction::new(changes), after)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Buchstabe als senkrechter Strich von `top` bis `bottom` bei `x`.
    fn letter(x: f32, top: f32, bottom: f32) -> Vec<StrokePoint> {
        (0..=4)
            .map(|i| {
                let t = i as f32 / 4.0;
                StrokePoint::new(x + t * 3.0, top + (bottom - top) * t, 0.5)
            })
            .collect()
    }

    fn bottom(p: &[StrokePoint]) -> f32 {
        p.iter().map(|q| q.y).fold(f32::MIN, f32::max)
    }

    #[test]
    fn sloped_line_becomes_level() {
        // Zeile steigt um 0,15 pro pt an.
        let strokes: Vec<Vec<StrokePoint>> = (0..8)
            .map(|k| {
                let x = k as f32 * 12.0;
                let base = 100.0 - 0.15 * x;
                letter(x, base - 10.0, base)
            })
            .collect();
        let refs: Vec<&[StrokePoint]> = strokes.iter().map(Vec::as_slice).collect();
        let out = tidy(&refs);
        let bottoms: Vec<f32> = out
            .iter()
            .zip(&strokes)
            .map(|(n, o)| bottom(n.as_deref().unwrap_or(o)))
            .collect();
        let spread = bottoms.iter().fold(f32::MIN, |a, &b| a.max(b))
            - bottoms.iter().fold(f32::MAX, |a, &b| a.min(b));
        assert!(spread < 0.5, "{bottoms:?}");
        // Anfang der Zeile bleibt (Drehpunkt links).
        assert!((bottoms[0] - 100.0).abs() < 1.0, "{}", bottoms[0]);
    }

    #[test]
    fn letters_snap_to_baseline_but_descenders_stay() {
        let strokes = [
            letter(0.0, 90.0, 100.0),
            letter(12.0, 91.0, 101.5), // etwas zu tief
            letter(24.0, 90.0, 100.0),
            letter(36.0, 92.0, 106.0), // Unterlänge
            letter(48.0, 88.0, 98.5),  // etwas zu hoch
            letter(60.0, 90.0, 100.0),
        ];
        let refs: Vec<&[StrokePoint]> = strokes.iter().map(Vec::as_slice).collect();
        let out = tidy(&refs);
        let b = |i: usize| bottom(out[i].as_deref().unwrap_or(&strokes[i]));
        let base = b(0);
        assert!(
            (b(1) - base).abs() < (101.5 - 100.0) * 0.5,
            "{} {}",
            b(1),
            base
        );
        assert!((b(4) - base).abs() < 1.5 * 0.5, "{}", b(4));
        assert!(b(3) - base > 4.0, "Unterlänge verschwunden: {}", b(3));
    }

    #[test]
    fn dots_turn_with_their_line() {
        // Steigende Zeile mit i-Punkt über dem dritten Buchstaben.
        let mut strokes: Vec<Vec<StrokePoint>> = (0..6)
            .map(|k| {
                let x = k as f32 * 12.0;
                let base = 100.0 - 0.2 * x;
                letter(x, base - 10.0, base)
            })
            .collect();
        let dot_x = 24.0 + 1.5;
        let dot_y = 100.0 - 0.2 * 24.0 - 14.0;
        strokes.push(vec![StrokePoint::new(dot_x, dot_y, 0.5)]);
        let refs: Vec<&[StrokePoint]> = strokes.iter().map(Vec::as_slice).collect();
        let out = tidy(&refs);
        let letter_now = out[2].as_deref().unwrap();
        let dot_now = out[6].as_deref().expect("Punkt wird mitgedreht");
        let top = letter_now.iter().map(|q| q.y).fold(f32::MAX, f32::min);
        let gap = top - dot_now[0].y;
        // Abstand Punkt–Buchstabe bleibt ungefähr (4 pt).
        assert!((gap - 4.0).abs() < 1.5, "{gap}");
        let x_mid = letter_now.iter().map(|q| q.x).sum::<f32>() / letter_now.len() as f32;
        assert!((dot_now[0].x - x_mid).abs() < 3.0);
    }

    #[test]
    fn small_line_grows_toward_typical_size() {
        let mut strokes = Vec::new();
        for line in 0..3 {
            let y = 100.0 + line as f32 * 40.0;
            let h = if line == 2 { 7.0 } else { 10.0 };
            for k in 0..5 {
                strokes.push(letter(k as f32 * 12.0, y - h, y));
            }
        }
        let refs: Vec<&[StrokePoint]> = strokes.iter().map(Vec::as_slice).collect();
        let out = tidy(&refs);
        let p = out[12].as_deref().unwrap_or(&strokes[12]);
        let r = bounds(p);
        assert!(r.height() > 7.5 && r.height() < 9.0, "{}", r.height());
        // Normale Zeilen bleiben gleich groß.
        let q = out[0].as_deref().unwrap_or(&strokes[0]);
        assert!((bounds(q).height() - 10.0).abs() < 0.3);
    }

    #[test]
    fn tidy_is_one_undo_step_and_keeps_original() {
        use crate::document::{Document, Item};
        use crate::stroke::{Stroke, StrokeStyle};
        let mut doc = Document::new("T");
        let mut ids = HashSet::new();
        for k in 0..6 {
            let x = k as f32 * 12.0;
            let mut s = Stroke::new(StrokeStyle::default());
            s.points = letter(x, 90.0 - 0.2 * x, 100.0 - 0.2 * x);
            ids.insert(s.id);
            doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
        }
        let before = doc.pages[0].clone();
        let (tx, after) = tidy_items(&doc.pages[0], &ids);
        assert!(!tx.changes.is_empty());
        assert_eq!(after.len(), 6);
        let mut h = crate::history::History::default();
        h.execute(&mut doc, tx).unwrap();
        assert_ne!(*doc.pages[0], *before);
        h.undo(&mut doc).unwrap().unwrap();
        assert_eq!(*doc.pages[0], *before);
    }
}
