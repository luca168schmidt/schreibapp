//! Handschrift-Hilfslinie: schätzt aus den zuletzt geschriebenen Strichen die
//! Grundlinie der aktuellen Zeile, an der die weitere Schrift ausgerichtet wird.
//!
//! Reine Rechnung auf wenigen Rechtecken (höchstens [`MAX_SAMPLES`]); billig
//! genug für jeden Frame.

use crate::geom::Rect;

/// So viele zuletzt geschriebene Striche werden betrachtet.
pub const MAX_SAMPLES: usize = 16;

/// Geschätzte Grundlinie in Seitenkoordinaten.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub y: f32,
    pub x0: f32,
    pub x1: f32,
    /// Typische Schrifthöhe (Median der Strichhöhen).
    pub height: f32,
}

fn median(v: &mut [f32]) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f32::total_cmp);
    Some(v[v.len() / 2])
}

/// Schätzt die Grundlinie der Zeile, in der `current` (laufender Strich) bzw.
/// sonst der letzte Strich in `recent` liegt. `recent` ist in Schreibreihenfolge.
/// Mindestens zwei Striche derselben Zeile sind nötig.
#[must_use]
pub fn estimate(recent: &[Rect], current: Option<Rect>) -> Option<Guide> {
    let anchor = current.or_else(|| recent.last().copied())?;
    let start = recent.len().saturating_sub(MAX_SAMPLES);
    let recent = &recent[start..];
    let mut heights: Vec<f32> = recent
        .iter()
        .map(Rect::height)
        .filter(|h| *h > 0.5)
        .collect();
    let typical = median(&mut heights)?;
    // Gleiche Zeile: Mitte innerhalb von ±0,9 Schrifthöhen um die Mitte des
    // Ankers; sehr hohe Striche (Unterstreichungen, Skizzen) zählen nicht.
    let cy = (anchor.min.y + anchor.max.y) * 0.5;
    let same: Vec<&Rect> = recent
        .iter()
        .filter(|r| r.height() <= typical * 2.5)
        .filter(|r| ((r.min.y + r.max.y) * 0.5 - cy).abs() <= typical * 0.9)
        .collect();
    if same.len() < 2 {
        return None;
    }
    // Unterkanten: Unterlängen (g, p, y) liegen tiefer, daher das untere Drittel
    // der Werte nach oben hin (≈ 40-%-Quantil) statt des Maximums.
    let mut bottoms: Vec<f32> = same.iter().map(|r| r.max.y).collect();
    bottoms.sort_by(f32::total_cmp);
    let y = bottoms[(bottoms.len() * 2) / 5];
    let mut hs: Vec<f32> = same.iter().map(|r| r.height()).collect();
    let height = median(&mut hs).unwrap_or(typical);
    let x0 = same.iter().map(|r| r.min.x).fold(f32::MAX, f32::min);
    let mut x1 = same.iter().map(|r| r.max.x).fold(f32::MIN, f32::max);
    if let Some(c) = current {
        x1 = x1.max(c.max.x);
    }
    // Ein Stück voraus, dorthin wird weitergeschrieben.
    x1 += (height * 4.0).max(40.0);
    Some(Guide {
        y,
        x0: x0 - height * 0.5,
        x1,
        height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;

    fn r(x: f32, top: f32, bottom: f32) -> Rect {
        Rect {
            min: Point::new(x, top),
            max: Point::new(x + 8.0, bottom),
        }
    }

    #[test]
    fn baseline_ignores_descenders() {
        // „ape“ auf Grundlinie 100: a und e enden bei 100, p reicht bis 106.
        let line = [
            r(0.0, 92.0, 100.0),
            r(10.0, 92.0, 106.0),
            r(20.0, 92.0, 100.0),
        ];
        let g = estimate(&line, None).unwrap();
        assert!((g.y - 100.0).abs() < 1e-3, "{}", g.y);
        assert!(g.x0 < 0.0 && g.x1 > 28.0 + 30.0);
    }

    #[test]
    fn follows_the_line_being_written() {
        let mut v = vec![r(0.0, 92.0, 100.0), r(10.0, 92.0, 100.0)];
        // Neue Zeile 30 pt tiefer.
        v.push(r(0.0, 122.0, 130.0));
        v.push(r(10.0, 122.0, 131.0));
        let g = estimate(&v, Some(r(20.0, 123.0, 129.0))).unwrap();
        assert!((g.y - 130.0).abs() < 1.5, "{}", g.y);
        // Erster Strich einer neuen Zeile: noch keine Linie.
        assert!(estimate(&v, Some(r(0.0, 152.0, 160.0))).is_none());
    }

    #[test]
    fn needs_two_strokes_and_skips_tall_ones() {
        assert!(estimate(&[r(0.0, 0.0, 8.0)], None).is_none());
        assert!(estimate(&[], None).is_none());
        let v = [
            r(0.0, 92.0, 100.0),
            r(10.0, 92.0, 100.0),
            r(20.0, 40.0, 140.0), // Skizze/Klammer
        ];
        let g = estimate(&v, Some(r(30.0, 92.0, 100.0))).unwrap();
        assert!((g.y - 100.0).abs() < 1e-3);
    }
}
