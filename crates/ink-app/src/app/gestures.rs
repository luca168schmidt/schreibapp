//! Fingergesten als reine Zustandsmaschine (ohne egui-Kontext, Zeit von außen).
//!
//! [`Gestures`] bekommt die Touch-Ereignisse (Finger-ID, Phase, Position,
//! Zeit in Sekunden) und liefert daraus [`Action`]s: Verschieben, Zoomen
//! (mit Drehung für die Auswahl), Tipps mit zwei/drei Fingern, langes Drücken
//! und den Schwung beim Loslassen. [`Kinetic`] rechnet den Schwung und den
//! Gummiband-Effekt an den Dokumenträndern. Beides ist ohne Fenster testbar.

use egui::{Pos2, Vec2};
use std::collections::VecDeque;

/// So lange muss ein Finger ruhig liegen, bis es als langes Drücken gilt (s).
pub(crate) const LONG_PRESS_SECS: f64 = 0.5;
/// Bewegung unterhalb dieses Radius (Bildschirmpunkte) gilt als Stillhalten.
pub(crate) const SLOP: f32 = 10.0;
/// Längste Dauer eines Zwei-/Drei-Finger-Tipps (erster Kontakt bis letztes Abheben).
pub(crate) const MULTI_TAP_SECS: f64 = 0.25;
/// Ab hier zeigt sich der wachsende Ring beim Halten (kein Flackern beim Scrollen).
#[allow(dead_code)]
pub(crate) const RING_DELAY_SECS: f64 = 0.12;
/// Zeitfenster für die Geschwindigkeit beim Loslassen (s).
const VELOCITY_WINDOW: f64 = 0.08;
/// Zeitkonstante des Schwung-Abklingens (iOS/Android ≈ 0,325 s).
pub(crate) const FLING_TAU: f32 = 0.325;
/// Darunter gibt es keinen Schwung (Punkte/s).
const FLING_MIN_SPEED: f32 = 80.0;
/// Darunter steht der Schwung (Punkte/s).
const FLING_STOP_SPEED: f32 = 6.0;
/// Höchste Schwunggeschwindigkeit (Punkte/s).
const FLING_MAX_SPEED: f32 = 8000.0;
/// Größtes Überziehen am Dokumentanfang/-ende (Punkte).
pub(crate) const RUBBER_LIMIT: f32 = 140.0;
/// Zeitkonstante des Zurückfederns (s).
const SPRING_TAU: f32 = 0.09;
/// Wie schnell der Schwung jenseits des Rands abgebremst wird (s).
const OVERSCROLL_BRAKE_TAU: f32 = 0.035;

/// Phase eines Touch-Ereignisses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Start,
    Move,
    End,
    Cancel,
}

impl From<egui::TouchPhase> for Phase {
    fn from(p: egui::TouchPhase) -> Self {
        match p {
            egui::TouchPhase::Start => Self::Start,
            egui::TouchPhase::Move => Self::Move,
            egui::TouchPhase::End => Self::End,
            egui::TouchPhase::Cancel => Self::Cancel,
        }
    }
}

/// Ergebnis der Gestenerkennung.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Action {
    /// Erster Finger einer Geste setzt auf (Ziel bestimmen, Schwung stoppen).
    Down(Pos2),
    /// Ein Finger verschiebt um `delta`.
    Pan(Vec2),
    /// Zwei Finger: Zoom um `center` (aktueller Mittelpunkt), Drehung (Bogenmaß)
    /// und Verschiebung des Mittelpunkts seit dem letzten Schritt.
    Pinch {
        center: Pos2,
        factor: f32,
        rotation: f32,
        pan: Vec2,
    },
    /// Kurzer Tipp mit `fingers` Fingern an `pos` (erster Finger).
    Tap { fingers: u8, pos: Pos2 },
    /// Ein Finger lag lange still.
    LongPress(Pos2),
    /// Loslassen nach dem Verschieben mit dieser Geschwindigkeit (Punkte/s).
    Fling(Vec2),
    /// Alle Finger oben: Geste vorbei.
    End,
}

#[derive(Debug, Clone, Copy)]
struct Finger {
    id: u64,
    start: Pos2,
    pos: Pos2,
}

/// Zustandsmaschine der Fingergesten.
#[derive(Debug, Default)]
pub(crate) struct Gestures {
    fingers: Vec<Finger>,
    started: f64,
    /// Wo der erste Finger der Geste aufsetzte.
    first_pos: Pos2,
    max_fingers: usize,
    /// Ein Finger hat sich über [`SLOP`] hinaus bewegt.
    moved: bool,
    /// Langes Drücken wurde gemeldet: Rest der Geste ignorieren.
    long_fired: bool,
    /// Bezug für Verschieben/Pinch: Mittelpunkt, Abstand, Winkel.
    last_center: Pos2,
    last_dist: f32,
    last_angle: f32,
    /// Mittelpunkt über der Zeit (für die Schwunggeschwindigkeit).
    samples: VecDeque<(f64, Pos2)>,
}

fn center_of(f: &[Finger]) -> Pos2 {
    match f {
        [a, b, ..] => Pos2::new((a.pos.x + b.pos.x) * 0.5, (a.pos.y + b.pos.y) * 0.5),
        [a] => a.pos,
        [] => Pos2::ZERO,
    }
}

fn wrap_angle(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    let mut a = a % tau;
    if a > std::f32::consts::PI {
        a -= tau;
    } else if a < -std::f32::consts::PI {
        a += tau;
    }
    a
}

impl Gestures {
    /// Liegen gerade Finger auf?
    pub(crate) fn active(&self) -> bool {
        !self.fingers.is_empty()
    }

    /// Anzahl aufliegender Finger.
    #[cfg(test)]
    pub(crate) fn finger_count(&self) -> usize {
        self.fingers.len()
    }

    /// Wartet die Geste noch auf langes Drücken (ein Finger, ruhig)?
    fn holding(&self) -> bool {
        self.fingers.len() == 1 && self.max_fingers == 1 && !self.moved && !self.long_fired
    }

    /// Fortschritt des Haltens 0…1 und Ort (für den wachsenden Ring).
    #[allow(dead_code)]
    pub(crate) fn hold_progress(&self, now: f64) -> Option<(Pos2, f32)> {
        if !self.holding() {
            return None;
        }
        let t = now - self.started;
        if t < RING_DELAY_SECS {
            return None;
        }
        let p = ((t - RING_DELAY_SECS) / (LONG_PRESS_SECS - RING_DELAY_SECS)).clamp(0.0, 1.0);
        self.fingers.first().map(|f| (f.start, p as f32))
    }

    /// Bis wann spätestens neu gezeichnet werden muss (Haltering, langes Drücken).
    pub(crate) fn wants_tick(&self) -> bool {
        self.holding()
    }

    fn reset_reference(&mut self) {
        self.last_center = center_of(&self.fingers);
        if let [a, b, ..] = self.fingers.as_slice() {
            let v = b.pos - a.pos;
            self.last_dist = v.length();
            self.last_angle = v.y.atan2(v.x);
        }
        self.samples.clear();
    }

    /// Ein Touch-Ereignis verarbeiten.
    pub(crate) fn touch(&mut self, id: u64, phase: Phase, pos: Pos2, now: f64) -> Vec<Action> {
        let mut out = Vec::new();
        match phase {
            Phase::Start => {
                if self.fingers.is_empty() {
                    self.started = now;
                    self.first_pos = pos;
                    self.max_fingers = 0;
                    self.moved = false;
                    self.long_fired = false;
                    out.push(Action::Down(pos));
                }
                self.fingers.retain(|f| f.id != id);
                self.fingers.push(Finger {
                    id,
                    start: pos,
                    pos,
                });
                self.max_fingers = self.max_fingers.max(self.fingers.len());
                self.reset_reference();
                self.samples.push_back((now, self.last_center));
            }
            Phase::Move => {
                let Some(f) = self.fingers.iter_mut().find(|f| f.id == id) else {
                    return out;
                };
                f.pos = pos;
                if f.start.distance(pos) > SLOP {
                    self.moved = true;
                }
                if self.long_fired || !self.moved {
                    return out;
                }
                let c = center_of(&self.fingers);
                if let [a, b, ..] = self.fingers.as_slice() {
                    let v = b.pos - a.pos;
                    let dist = v.length();
                    let angle = v.y.atan2(v.x);
                    let factor = if self.last_dist > 1.0 && dist > 1.0 {
                        dist / self.last_dist
                    } else {
                        1.0
                    };
                    out.push(Action::Pinch {
                        center: c,
                        factor,
                        rotation: wrap_angle(angle - self.last_angle),
                        pan: c - self.last_center,
                    });
                    self.last_dist = dist;
                    self.last_angle = angle;
                } else {
                    let d = c - self.last_center;
                    if d != Vec2::ZERO {
                        out.push(Action::Pan(d));
                    }
                }
                self.last_center = c;
                self.samples.push_back((now, c));
                while self
                    .samples
                    .front()
                    .is_some_and(|(t, _)| now - t > VELOCITY_WINDOW * 2.0)
                {
                    self.samples.pop_front();
                }
            }
            Phase::End | Phase::Cancel => {
                let Some(i) = self.fingers.iter().position(|f| f.id == id) else {
                    return out;
                };
                let lifted = self.fingers.remove(i);
                if lifted.start.distance(pos) > SLOP {
                    self.moved = true;
                }
                if !self.fingers.is_empty() {
                    // Zwei → ein Finger: ohne Sprung weiterschieben.
                    self.reset_reference();
                    self.samples.push_back((now, self.last_center));
                    return out;
                }
                if phase == Phase::End && !self.long_fired {
                    let dur = now - self.started;
                    if !self.moved {
                        let tap = match self.max_fingers {
                            1 => dur < LONG_PRESS_SECS,
                            2 | 3 => dur <= MULTI_TAP_SECS,
                            _ => false,
                        };
                        if tap {
                            out.push(Action::Tap {
                                fingers: u8::try_from(self.max_fingers).unwrap_or(u8::MAX),
                                pos: self.first_pos,
                            });
                        }
                    } else if self.max_fingers == 1 {
                        self.samples.push_back((now, pos));
                        let v = self.velocity(now);
                        if v.length() >= FLING_MIN_SPEED {
                            out.push(Action::Fling(v));
                        }
                    }
                }
                self.samples.clear();
                out.push(Action::End);
            }
        }
        out
    }

    /// Ohne neue Ereignisse: langes Drücken erkennen. Jedes Frame aufrufen.
    pub(crate) fn tick(&mut self, now: f64) -> Option<Action> {
        if self.holding() && now - self.started >= LONG_PRESS_SECS {
            self.long_fired = true;
            return self.fingers.first().map(|f| Action::LongPress(f.start));
        }
        None
    }

    /// Geschwindigkeit des Mittelpunkts über die letzten [`VELOCITY_WINDOW`] s.
    fn velocity(&self, now: f64) -> Vec2 {
        let Some(&(t1, p1)) = self.samples.back() else {
            return Vec2::ZERO;
        };
        let Some(&(t0, p0)) = self
            .samples
            .iter()
            .find(|(t, _)| now - t <= VELOCITY_WINDOW)
        else {
            return Vec2::ZERO;
        };
        let dt = (t1 - t0) as f32;
        if dt < 0.008 {
            return Vec2::ZERO;
        }
        let v = (p1 - p0) / dt;
        let len = v.length();
        if len > FLING_MAX_SPEED {
            v * (FLING_MAX_SPEED / len)
        } else {
            v
        }
    }
}

/// Verschiebt `pos` um `delta`, jenseits von `lo`…`hi` mit zunehmendem
/// Widerstand (Gummiband). Das Überziehen bleibt unter [`RUBBER_LIMIT`];
/// Zurückschieben geht 1 : 1.
pub(crate) fn rubber_pan(pos: f32, delta: f32, lo: f32, hi: f32) -> f32 {
    let limit = RUBBER_LIMIT;
    let (lo, hi) = (lo.min(hi), hi.max(lo));
    let mut p = pos;
    let mut d = delta;
    if d > 0.0 {
        if p < hi {
            let step = d.min(hi - p);
            p += step;
            d -= step;
        }
        if d > 0.0 {
            let o0 = (p - hi).clamp(0.0, limit);
            p = hi + limit - (limit - o0) * (-d / limit).exp();
        }
    } else if d < 0.0 {
        if p > lo {
            let step = (-d).min(p - lo);
            p -= step;
            d += step;
        }
        if d < 0.0 {
            let o0 = (lo - p).clamp(0.0, limit);
            p = lo - (limit - (limit - o0) * (d / limit).exp());
        }
    }
    p
}

/// Schwung und Zurückfedern der Ansicht.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Kinetic {
    velocity: Vec2,
    /// Die Ansicht darf (vom Finger) über den Rand hinaus stehen; sonst wird
    /// hart begrenzt (Mausrad, Touchpad).
    rubber: bool,
}

impl Kinetic {
    pub(crate) fn fling(&mut self, v: Vec2) {
        self.velocity = v;
        self.rubber = true;
    }

    /// Neuer Fingerkontakt: Schwung sofort anhalten.
    pub(crate) fn stop(&mut self) {
        self.velocity = Vec2::ZERO;
    }

    /// Der Finger verschiebt die Ansicht (Überziehen erlaubt).
    pub(crate) fn touching(&mut self) {
        self.velocity = Vec2::ZERO;
        self.rubber = true;
    }

    #[cfg(test)]
    pub(crate) fn velocity(&self) -> Vec2 {
        self.velocity
    }

    /// Ein Zeitschritt: Schwung anwenden, abklingen lassen, am Rand bremsen und
    /// zurückfedern. `lo`/`hi`: erlaubter Bereich des Versatzes je Achse.
    /// Liefert den neuen Versatz und ob noch animiert wird.
    pub(crate) fn step(
        &mut self,
        offset: Vec2,
        lo: Vec2,
        hi: Vec2,
        dt: f32,
        touching: bool,
    ) -> (Vec2, bool) {
        let dt = dt.clamp(0.0, 0.05);
        let mut o = offset;
        // Waagerecht: immer hart begrenzen.
        let cx = o.x.clamp(lo.x.min(hi.x), hi.x.max(lo.x));
        if cx != o.x {
            self.velocity.x = 0.0;
            o.x = cx;
        }
        if !self.rubber {
            o.y = o.y.clamp(lo.y.min(hi.y), hi.y.max(lo.y));
            self.velocity = Vec2::ZERO;
            return (o, false);
        }
        if touching {
            return (o, false);
        }
        // Schwung (jenseits des Rands mit demselben Widerstand wie beim Ziehen).
        let d = self.velocity * dt;
        o.x += d.x;
        o.y = rubber_pan(o.y, d.y, lo.y, hi.y);
        let decay = (-dt / FLING_TAU).exp();
        self.velocity *= decay;
        let cx = o.x.clamp(lo.x.min(hi.x), hi.x.max(lo.x));
        if cx != o.x {
            self.velocity.x = 0.0;
            o.x = cx;
        }
        // Senkrecht: jenseits des Rands bremsen und zurückfedern.
        let inside = o.y.clamp(lo.y.min(hi.y), hi.y.max(lo.y));
        let mut over = o.y - inside;
        if over != 0.0 {
            over = over.clamp(-RUBBER_LIMIT, RUBBER_LIMIT);
            if self.velocity.y * over > 0.0 {
                self.velocity.y *= (-dt / OVERSCROLL_BRAKE_TAU).exp();
            }
            if self.velocity.y.abs() < 40.0 || self.velocity.y * over < 0.0 {
                self.velocity.y = 0.0;
                over *= (-dt / SPRING_TAU).exp();
                if over.abs() < 0.5 {
                    over = 0.0;
                }
            }
            o.y = inside + over;
        }
        if self.velocity.length() < FLING_STOP_SPEED {
            self.velocity = Vec2::ZERO;
        }
        let animating = self.velocity != Vec2::ZERO || over != 0.0;
        if !animating {
            self.rubber = false;
        }
        (o, animating)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn run(g: &mut Gestures, evs: &[(u64, Phase, (f32, f32), f64)]) -> Vec<Action> {
        let mut out = Vec::new();
        for &(id, ph, (x, y), t) in evs {
            out.extend(g.touch(id, ph, pos2(x, y), t));
            out.extend(g.tick(t));
        }
        out
    }

    fn pans(a: &[Action]) -> Vec2 {
        a.iter()
            .filter_map(|a| match a {
                Action::Pan(d) => Some(*d),
                _ => None,
            })
            .fold(Vec2::ZERO, |s, d| s + d)
    }

    #[test]
    fn long_press_vs_scroll_holding_still_fires_long_press() {
        let mut g = Gestures::default();
        let mut out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (1, Phase::Move, (103.0, 102.0), 0.2),
                (1, Phase::Move, (101.0, 104.0), 0.4),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::LongPress(_))));
        assert!(g.hold_progress(0.4).is_some_and(|(_, p)| p > 0.5));
        out.extend(g.tick(0.51));
        assert!(out.contains(&Action::LongPress(pos2(100.0, 100.0))));
        assert_eq!(pans(&out), Vec2::ZERO, "Zittern darf nicht scrollen");
        // Danach: weder Pan noch Tipp, nur Ende.
        let rest = run(
            &mut g,
            &[
                (1, Phase::Move, (160.0, 100.0), 0.6),
                (1, Phase::End, (160.0, 100.0), 0.7),
            ],
        );
        assert_eq!(rest, vec![Action::End]);
    }

    #[test]
    fn long_press_vs_scroll_moving_before_500ms_pans() {
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (1, Phase::Move, (100.0, 120.0), 0.2),
                (1, Phase::Move, (100.0, 125.0), 0.4),
                (1, Phase::Move, (100.0, 125.0), 0.8),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::LongPress(_))));
        assert!(g.tick(2.0).is_none());
        // Der Inhalt bleibt unter dem Finger: auch die ersten 10 px zählen.
        assert_eq!(pans(&out), vec2(0.0, 25.0));
        assert!(g.hold_progress(0.8).is_none());
    }

    #[test]
    fn short_single_tap() {
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (10.0, 10.0), 0.0),
                (1, Phase::End, (12.0, 11.0), 0.1),
            ],
        );
        assert_eq!(
            out,
            vec![
                Action::Down(pos2(10.0, 10.0)),
                Action::Tap {
                    fingers: 1,
                    pos: pos2(10.0, 10.0)
                },
                Action::End
            ]
        );
    }

    #[test]
    fn two_finger_tap_and_three_finger_tap() {
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.02),
                (1, Phase::Move, (102.0, 101.0), 0.05),
                (1, Phase::End, (102.0, 101.0), 0.12),
                (2, Phase::End, (200.0, 100.0), 0.14),
            ],
        );
        assert!(out.contains(&Action::Tap {
            fingers: 2,
            pos: pos2(100.0, 100.0)
        }));
        assert!(!out.iter().any(|a| matches!(a, Action::Pinch { .. })));

        let out = run(
            &mut g,
            &[
                (5, Phase::Start, (100.0, 100.0), 1.0),
                (6, Phase::Start, (150.0, 100.0), 1.01),
                (7, Phase::Start, (200.0, 100.0), 1.02),
                (6, Phase::End, (150.0, 100.0), 1.1),
                (5, Phase::End, (100.0, 100.0), 1.12),
                (7, Phase::End, (200.0, 100.0), 1.15),
            ],
        );
        assert!(
            out.iter()
                .any(|a| matches!(a, Action::Tap { fingers: 3, .. }))
        );
    }

    #[test]
    fn slow_or_moving_multi_finger_touch_is_no_tap() {
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.0),
                (1, Phase::End, (100.0, 100.0), 0.4),
                (2, Phase::End, (200.0, 100.0), 0.4),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::Tap { .. })));
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 1.0),
                (2, Phase::Start, (200.0, 100.0), 1.0),
                (2, Phase::Move, (240.0, 100.0), 1.05),
                (1, Phase::End, (100.0, 100.0), 1.1),
                (2, Phase::End, (240.0, 100.0), 1.1),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::Tap { .. })));
        // Zwei Finger lösen nie langes Drücken aus.
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.0),
                (1, Phase::Move, (100.0, 100.0), 0.9),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::LongPress(_))));
    }

    #[test]
    fn pinch_factor_and_center() {
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.0),
                // Auseinander auf doppelten Abstand, Mittelpunkt bleibt bei 150.
                (1, Phase::Move, (50.0, 100.0), 0.05),
                (2, Phase::Move, (250.0, 100.0), 0.05),
            ],
        );
        let pinches: Vec<_> = out
            .iter()
            .filter_map(|a| match a {
                Action::Pinch {
                    center,
                    factor,
                    rotation,
                    pan,
                } => Some((*center, *factor, *rotation, *pan)),
                _ => None,
            })
            .collect();
        let total: f32 = pinches.iter().map(|p| p.1).product();
        assert!((total - 2.0).abs() < 1e-4, "Faktor {total}");
        let last = pinches.last().copied().unwrap();
        assert_eq!(last.0, pos2(150.0, 100.0));
        let rot: f32 = pinches.iter().map(|p| p.2).sum();
        assert!(rot.abs() < 1e-5);

        // Gleichzeitig verschieben: beide Finger 30 px nach unten.
        let out = run(
            &mut g,
            &[
                (1, Phase::Move, (50.0, 130.0), 0.1),
                (2, Phase::Move, (250.0, 130.0), 0.1),
            ],
        );
        let pan: Vec2 = out
            .iter()
            .filter_map(|a| match a {
                Action::Pinch { pan, .. } => Some(*pan),
                _ => None,
            })
            .fold(Vec2::ZERO, |s, d| s + d);
        assert!((pan - vec2(0.0, 30.0)).length() < 1e-4);

        // Drehen um 90°: zweiter Finger senkrecht unter den ersten.
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.0),
                (2, Phase::Move, (100.0, 200.0), 0.05),
            ],
        );
        let rot: f32 = out
            .iter()
            .filter_map(|a| match a {
                Action::Pinch { rotation, .. } => Some(*rotation),
                _ => None,
            })
            .sum();
        assert!((rot - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    #[test]
    fn lifting_one_of_two_fingers_continues_without_jump() {
        let mut g = Gestures::default();
        run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 100.0), 0.0),
                (2, Phase::Start, (200.0, 100.0), 0.0),
                (2, Phase::Move, (230.0, 100.0), 0.05),
                (2, Phase::End, (230.0, 100.0), 0.1),
            ],
        );
        assert_eq!(g.finger_count(), 1);
        let out = run(&mut g, &[(1, Phase::Move, (100.0, 90.0), 0.15)]);
        assert_eq!(pans(&out), vec2(0.0, -10.0));
    }

    #[test]
    fn fling_after_fast_swipe_but_not_after_stop() {
        let mut g = Gestures::default();
        let mut evs = vec![(1, Phase::Start, (100.0, 500.0), 0.0)];
        for i in 1..=6 {
            let t = f64::from(i) * 0.016;
            evs.push((1, Phase::Move, (100.0, 500.0 - 20.0 * i as f32), t));
        }
        evs.push((1, Phase::End, (100.0, 380.0), 0.1));
        let out = run(&mut g, &evs);
        let v = out
            .iter()
            .find_map(|a| match a {
                Action::Fling(v) => Some(*v),
                _ => None,
            })
            .unwrap();
        assert!(v.y < -800.0 && v.y > -1500.0, "v = {v:?}");

        // Finger bleibt vor dem Loslassen stehen: kein Schwung.
        let mut g = Gestures::default();
        let out = run(
            &mut g,
            &[
                (1, Phase::Start, (100.0, 500.0), 0.0),
                (1, Phase::Move, (100.0, 400.0), 0.05),
                (1, Phase::End, (100.0, 400.0), 0.4),
            ],
        );
        assert!(!out.iter().any(|a| matches!(a, Action::Fling(_))));
    }

    #[test]
    fn fling_decays_and_stops() {
        let mut k = Kinetic::default();
        k.fling(vec2(0.0, -2000.0));
        let (lo, hi) = (vec2(0.0, -100_000.0), vec2(0.0, 0.0));
        let mut o = vec2(0.0, -5000.0);
        let mut t = 0.0;
        let mut speeds = Vec::new();
        loop {
            let (n, anim) = k.step(o, lo, hi, 1.0 / 60.0, false);
            o = n;
            t += 1.0 / 60.0;
            speeds.push(k.velocity().length());
            if !anim {
                break;
            }
            assert!(t < 5.0, "Schwung hört nicht auf");
        }
        assert!(speeds.windows(2).all(|w| w[1] <= w[0]));
        // Strecke ≈ v·τ (exponentielles Abklingen).
        let dist = -5000.0 - o.y;
        assert!((dist - 2000.0 * FLING_TAU).abs() < 40.0, "Strecke {dist}");
        // Ein neuer Finger stoppt sofort.
        k.fling(vec2(0.0, 900.0));
        k.stop();
        assert_eq!(k.velocity(), Vec2::ZERO);
    }

    #[test]
    fn rubber_band_is_limited_and_springs_back() {
        // Am Dokumentanfang (hi = 0) weit nach unten ziehen.
        let mut y = 0.0;
        for _ in 0..100 {
            y = rubber_pan(y, 30.0, -5000.0, 0.0);
        }
        assert!(y > 100.0 && y < RUBBER_LIMIT, "y = {y}");
        // Widerstand: die ersten 30 px ergeben weniger als 30 px.
        let first = rubber_pan(0.0, 30.0, -5000.0, 0.0);
        assert!(first < 30.0 && first > 20.0);
        // Innen 1 : 1.
        assert_eq!(rubber_pan(-100.0, 30.0, -5000.0, 0.0), -70.0);
        // Am Ende genauso, in die andere Richtung.
        let mut y = -5000.0;
        for _ in 0..100 {
            y = rubber_pan(y, -30.0, -5000.0, 0.0);
        }
        assert!(y < -5000.0 && y > -5000.0 - RUBBER_LIMIT);
        // Zurückschieben geht 1 : 1 und landet wieder innen.
        assert_eq!(rubber_pan(50.0, -80.0, -5000.0, 0.0), -30.0);

        // Loslassen: federt zurück auf den Rand.
        let mut k = Kinetic::default();
        k.touching();
        let (lo, hi) = (vec2(0.0, -5000.0), vec2(0.0, 0.0));
        let mut o = vec2(0.0, 120.0);
        let mut frames = 0;
        loop {
            let (n, anim) = k.step(o, lo, hi, 1.0 / 60.0, false);
            assert!(n.y <= o.y && n.y >= 0.0);
            o = n;
            frames += 1;
            if !anim {
                break;
            }
            assert!(frames < 120);
        }
        assert_eq!(o.y, 0.0);

        // Schwung über das Ende hinaus: begrenzt, dann zurück.
        let mut k = Kinetic::default();
        k.fling(vec2(0.0, -6000.0));
        let mut o = vec2(0.0, -4950.0);
        let mut most = 0.0_f32;
        for _ in 0..300 {
            let (n, anim) = k.step(o, lo, hi, 1.0 / 60.0, false);
            o = n;
            most = most.max(-5000.0 - o.y);
            if !anim {
                break;
            }
        }
        assert!(most > 0.0 && most < RUBBER_LIMIT, "überzogen {most}");
        assert_eq!(o.y, -5000.0);
    }

    #[test]
    fn wheel_scrolling_stays_hard_clamped() {
        let mut k = Kinetic::default();
        let (o, anim) = k.step(
            vec2(0.0, 40.0),
            vec2(0.0, -500.0),
            vec2(0.0, 0.0),
            0.016,
            false,
        );
        assert_eq!(o.y, 0.0);
        assert!(!anim);
    }
}
