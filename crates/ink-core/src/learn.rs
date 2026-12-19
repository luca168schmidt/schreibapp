//! Lernen mit Klebeband: Fläche des Abdeckstifts und Richtig/Falsch-Statistik
//! je Dokument.

use crate::geom::{Point, Rect};
use crate::id::ItemId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Kleinste Höhe/Breite eines Klebebands aus dem Abdeckstift (Punkt).
pub const MIN_COVER: f32 = 4.0;

/// Fläche, die der Abdeckstift über den Weg `path` (Seitenpunkte) legt: das
/// umschließende Rechteck des Wegs, um die halbe Bandbreite `thickness`
/// erweitert. `None` ohne Punkte oder bei ungültigen Werten.
#[must_use]
pub fn cover_rect(path: &[Point], thickness: f32) -> Option<Rect> {
    let mut it = path.iter().filter(|p| p.x.is_finite() && p.y.is_finite());
    let first = *it.next()?;
    let (mut min, mut max) = (first, first);
    for p in it {
        min = Point::new(min.x.min(p.x), min.y.min(p.y));
        max = Point::new(max.x.max(p.x), max.y.max(p.y));
    }
    let h = (thickness.max(MIN_COVER)) * 0.5;
    Some(Rect::new(
        Point::new(min.x - h, min.y - h),
        Point::new(max.x + h, max.y + h),
    ))
}

/// Weg ist nur ein Antippen (kürzer als `MIN_COVER` in beiden Richtungen).
#[must_use]
pub fn is_tap(path: &[Point]) -> bool {
    cover_rect(path, 0.0)
        .is_none_or(|r| r.width() - MIN_COVER < MIN_COVER && r.height() - MIN_COVER < MIN_COVER)
}

/// Antworten zu einem Klebeband.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardStats {
    pub right: u32,
    pub wrong: u32,
    /// Letzte Antwort war richtig.
    #[serde(default)]
    pub last_right: bool,
}

/// Richtig/Falsch-Statistik eines Dokuments. Wird im Dokument gespeichert
/// (optional, ältere Dateien haben keine).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LearnStats {
    #[serde(default)]
    pub right: u32,
    #[serde(default)]
    pub wrong: u32,
    /// Je Klebeband (Element-ID).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cards: BTreeMap<ItemId, CardStats>,
}

impl LearnStats {
    /// Eine Antwort zählen.
    pub fn record(&mut self, card: ItemId, right: bool) {
        let c = self.cards.entry(card).or_default();
        if right {
            self.right = self.right.saturating_add(1);
            c.right = c.right.saturating_add(1);
        } else {
            self.wrong = self.wrong.saturating_add(1);
            c.wrong = c.wrong.saturating_add(1);
        }
        c.last_right = right;
    }

    #[must_use]
    pub fn total(&self) -> u32 {
        self.right.saturating_add(self.wrong)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    /// Anteil richtiger Antworten in Prozent (gerundet).
    #[must_use]
    pub fn percent(&self) -> Option<u32> {
        let t = self.total();
        (t > 0).then(|| ((f64::from(self.right) * 100.0 / f64::from(t)).round()) as u32)
    }

    /// Klebebänder, deren letzte Antwort falsch war.
    pub fn last_wrong(&self) -> impl Iterator<Item = ItemId> + '_ {
        self.cards
            .iter()
            .filter(|(_, c)| !c.last_right && c.right + c.wrong > 0)
            .map(|(id, _)| *id)
    }

    /// Kurztext, z. B. „12 richtig · 3 falsch (80 %)“.
    #[must_use]
    pub fn summary(&self) -> String {
        match self.percent() {
            Some(p) => format!("{} richtig · {} falsch ({p} %)", self.right, self.wrong),
            None => "Noch keine Antworten".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_rect_spans_path_with_half_thickness() {
        let r = cover_rect(&[Point::new(10.0, 50.0), Point::new(90.0, 54.0)], 20.0).unwrap();
        assert_eq!(r.min, Point::new(0.0, 40.0));
        assert_eq!(r.max, Point::new(100.0, 64.0));
        // Ein einzelner Punkt ergibt ein Quadrat, Mindestbreite gilt.
        let r = cover_rect(&[Point::new(5.0, 5.0)], 0.0).unwrap();
        assert_eq!(r.width(), MIN_COVER);
        assert!(cover_rect(&[], 10.0).is_none());
        assert!(cover_rect(&[Point::new(f32::NAN, 0.0)], 10.0).is_none());
    }

    #[test]
    fn short_path_is_tap() {
        assert!(is_tap(&[]));
        assert!(is_tap(&[Point::new(1.0, 1.0), Point::new(3.0, 2.0)]));
        assert!(!is_tap(&[Point::new(1.0, 1.0), Point::new(20.0, 2.0)]));
    }

    #[test]
    fn stats_count_totals_cards_and_last_answer() {
        let (a, b) = (ItemId::new(), ItemId::new());
        let mut s = LearnStats::default();
        assert_eq!(s.percent(), None);
        assert_eq!(s.summary(), "Noch keine Antworten");
        s.record(a, true);
        s.record(b, false);
        s.record(b, false);
        s.record(a, false);
        s.record(b, true);
        assert_eq!((s.right, s.wrong, s.total()), (2, 3, 5));
        assert_eq!(s.percent(), Some(40));
        assert_eq!(
            s.cards[&a],
            CardStats {
                right: 1,
                wrong: 1,
                last_right: false
            }
        );
        assert_eq!(s.last_wrong().collect::<Vec<_>>(), vec![a]);
        assert_eq!(s.summary(), "2 richtig · 3 falsch (40 %)");
    }

    #[test]
    fn stats_roundtrip_and_old_data_defaults() {
        let mut s = LearnStats::default();
        s.record(ItemId::new(), true);
        let json = serde_json::to_string(&s).unwrap();
        let back: LearnStats = serde_json::from_str(&json).unwrap();
        assert_eq!(back, s);
        let empty: LearnStats = serde_json::from_str("{}").unwrap();
        assert!(empty.is_empty());
    }
}
