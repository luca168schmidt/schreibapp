//! Mitwachsender Radierer: Wer schnell hin und her reibt, will viel auf einmal
//! wegradieren. Dann wird der Kreis größer, beim Langsamerwerden wieder klein.
//!
//! Gemessen wird auf dem Bildschirm (Bildschirmpunkte und Sekunden), damit sich
//! die Geste in jeder Zoomstufe gleich anfühlt. Ein schneller gerader Zug zählt
//! nicht: Erst mehrere Richtungswechsel kurz hintereinander sind Reiben.

use crate::geom::Point;
use std::collections::VecDeque;

/// So weit muss es zurückgehen, damit es ein Richtungswechsel ist (Zittern zählt nicht).
const TURN: f32 = 10.0;
/// So viele Richtungswechsel in [`TURN_WINDOW`] Sekunden gelten als Reiben.
const TURNS: usize = 2;
const TURN_WINDOW: f32 = 0.6;
/// Zeitraum, über den die Geschwindigkeit gemittelt wird.
const SPEED_WINDOW: f32 = 0.2;
/// Ab dieser Geschwindigkeit wächst der Radierer, ab `FAST` ist er ganz groß
/// (Bildschirmpunkte je Sekunde; auf dem Surface sind 52 Punkte ein Zentimeter).
const SLOW: f32 = 250.0;
const FAST: f32 = 1200.0;
/// Zeitkonstanten für Wachsen und Schrumpfen in Sekunden.
const GROW: f32 = 0.18;
const SHRINK: f32 = 0.35;
/// Größter Kreis: höchstens das Sechsfache, auf dem Bildschirm aber mindestens
/// 48 und höchstens 160 Punkte Durchmesser.
const MAX_FACTOR: f32 = 6.0;
const MAX_DIAMETER: std::ops::RangeInclusive<f32> = 48.0..=160.0;

/// Verfolgt eine Radierbewegung und sagt, wie stark der Radierer wachsen soll.
#[derive(Debug, Default)]
pub struct Rub {
    /// Letzte Positionen mit Zeit, für die Geschwindigkeit.
    track: VecDeque<(f32, Point)>,
    /// Zeitpunkte der letzten Richtungswechsel.
    turns: VecDeque<f32>,
    /// Beginn und fernster Punkt des laufenden Zugs in eine Richtung.
    run: Option<(Point, Point)>,
    /// 0 = normale Größe, 1 = größter Radierer.
    level: f32,
    last: f32,
}

impl Rub {
    /// Neue Position `p` (Bildschirmpunkte) zum Zeitpunkt `t` (Sekunden seit dem
    /// Aufsetzen). Auch bei ruhendem Stift aufrufen, damit der Radierer schrumpft.
    pub fn update(&mut self, t: f32, p: Point) {
        let t = t.max(self.last);
        self.turn(t, p);
        self.track.push_back((t, p));
        while self.track.len() > 2 && self.track[1].0 < t - SPEED_WINDOW {
            self.track.pop_front();
        }
        while self.turns.front().is_some_and(|&at| at < t - TURN_WINDOW) {
            self.turns.pop_front();
        }
        let target = if self.turns.len() >= TURNS {
            ((self.speed(t) - SLOW) / (FAST - SLOW)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tau = if target > self.level { GROW } else { SHRINK };
        self.level += (target - self.level) * (1.0 - (-(t - self.last) / tau).exp());
        if self.level < 0.005 && target <= 0.0 {
            self.level = 0.0;
        }
        self.last = t;
    }

    /// Faktor für einen Radierer, der auf dem Bildschirm `diameter` Punkte groß ist.
    #[must_use]
    pub fn factor(&self, diameter: f32) -> f32 {
        let d = diameter.max(0.1);
        let largest = (d * MAX_FACTOR)
            .clamp(*MAX_DIAMETER.start(), *MAX_DIAMETER.end())
            .max(d);
        1.0 + (largest / d - 1.0) * self.level
    }

    /// Ist der Radierer gerade größer als eingestellt?
    #[must_use]
    pub fn grown(&self) -> bool {
        self.level > 0.0
    }

    /// Weg der letzten [`SPEED_WINDOW`] Sekunden je Sekunde.
    fn speed(&self, now: f32) -> f32 {
        let path: f32 = self
            .track
            .iter()
            .zip(self.track.iter().skip(1))
            .map(|(a, b)| a.1.distance(b.1))
            .sum();
        let since = self.track.front().map_or(now, |f| f.0);
        path / (now - since).max(SPEED_WINDOW)
    }

    /// Erkennt, ob es seit dem fernsten Punkt des laufenden Zugs zurückgeht.
    fn turn(&mut self, t: f32, p: Point) {
        let Some((start, far)) = &mut self.run else {
            self.run = Some((p, p));
            return;
        };
        let (dx, dy) = (far.x - start.x, far.y - start.y);
        let len = dx.hypot(dy);
        if len < TURN {
            // Noch keine Richtung.
            if start.distance(p) > len {
                *far = p;
            }
            return;
        }
        let ahead = ((p.x - far.x) * dx + (p.y - far.y) * dy) / len;
        if ahead >= 0.0 {
            *far = p;
        } else if ahead < -TURN {
            self.turns.push_back(t);
            self.run = Some((*far, p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bewegung mit 240 Punkten je Sekunde; gibt den größten und den letzten Faktor
    /// für einen Radierer mit 12 Punkten Durchmesser zurück.
    fn play(rub: &mut Rub, from: f32, secs: f32, at: impl Fn(f32) -> Point) -> (f32, f32) {
        let mut most = 1.0_f32;
        for i in 0..(secs * 240.0) as u32 {
            let t = i as f32 / 240.0;
            rub.update(from + t, at(t));
            most = most.max(rub.factor(12.0));
        }
        (most, rub.factor(12.0))
    }

    /// `hz` volle Hin- und Herbewegungen je Sekunde, `width` Punkte breit.
    fn rubbing(hz: f32, width: f32) -> impl Fn(f32) -> Point {
        move |t| {
            let x = (t * hz * std::f32::consts::TAU).cos() * -0.5 * width;
            Point::new(300.0 + x, 300.0 + t * 15.0)
        }
    }

    #[test]
    fn fast_rubbing_grows_and_faster_rubbing_grows_more() {
        let (slow, _) = play(&mut Rub::default(), 0.0, 1.5, rubbing(4.0, 60.0));
        let (fast, _) = play(&mut Rub::default(), 0.0, 1.5, rubbing(5.0, 130.0));
        assert!(slow > 1.5, "{slow}");
        assert!(fast > 4.0 && fast > slow, "{fast} gegen {slow}");
        assert!(fast <= MAX_FACTOR);
    }

    #[test]
    fn it_grows_quickly_but_not_with_the_first_moves() {
        let mut rub = Rub::default();
        let (most, _) = play(&mut rub, 0.0, 0.1, rubbing(5.0, 130.0));
        assert_eq!(most, 1.0);
        let (most, _) = play(&mut Rub::default(), 0.0, 0.6, rubbing(5.0, 130.0));
        assert!(most > 3.0, "{most}");
    }

    #[test]
    fn careful_erasing_keeps_the_size() {
        // Schneller gerader Zug, langsames Hin und Her, Zittern, ein Zug mit Rückweg.
        let cases: [Box<dyn Fn(f32) -> Point>; 4] = [
            Box::new(|t| Point::new(t * 2000.0, 100.0)),
            Box::new(rubbing(1.0, 100.0)),
            Box::new(rubbing(12.0, 6.0)),
            Box::new(|t| Point::new(800.0 - (t - 0.5).abs() * 1600.0, 100.0)),
        ];
        for (i, at) in cases.iter().enumerate() {
            let (most, _) = play(&mut Rub::default(), 0.0, 1.0, at);
            assert_eq!(most, 1.0, "Fall {i}");
        }
    }

    #[test]
    fn it_shrinks_back_when_the_pen_slows_down_or_rests() {
        let mut rub = Rub::default();
        let (most, _) = play(&mut rub, 0.0, 1.0, rubbing(5.0, 130.0));
        assert!(most > 4.0 && rub.grown());
        let (_, end) = play(&mut rub, 1.0, 2.5, |_| Point::new(300.0, 300.0));
        assert_eq!(end, 1.0);
        assert!(!rub.grown());
    }

    #[test]
    fn small_and_large_erasers_grow_to_a_useful_size() {
        let mut rub = Rub::default();
        play(&mut rub, 0.0, 2.0, rubbing(6.0, 200.0));
        assert!((rub.level - 1.0).abs() < 0.01, "{}", rub.level);
        for (diameter, largest) in [(2.0, 48.0), (12.0, 72.0), (60.0, 160.0), (200.0, 200.0)] {
            let d = diameter * rub.factor(diameter);
            assert!((d - largest).abs() < 1.0, "{diameter} → {d}");
        }
    }

    #[test]
    fn many_points_with_the_same_time_are_fine() {
        let mut rub = Rub::default();
        for i in 0..200 {
            let at = rubbing(5.0, 130.0)(i as f32 / 200.0);
            // Vier zusammengefasste Punkte je Nachricht.
            rub.update((i / 4) as f32 * 0.02, at);
            assert!(rub.factor(12.0).is_finite());
        }
        assert!(rub.factor(12.0) > 3.0);
    }
}
