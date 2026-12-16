//! Strichstile (gestrichelt, gepunktet, Strich-Punkt) und Linienenden (Pfeil,
//! Doppelpfeil, Punkt, Querstrich).
//!
//! Alles wird aus den gespeicherten Punkten und dem Stil abgeleitet; der Strich
//! selbst bleibt eine gewöhnliche Punktfolge. Tessellierung, PDF-/PNG-Export und
//! Vorschau benutzen dieselbe Zerlegung ([`layout`]), damit alle gleich aussehen.
//! Für normale Striche (durchgezogen, ohne Enden) gibt es keinen
//! Mehraufwand: [`is_plain`] wird vorher geprüft.

use crate::geom::Point;
use crate::stroke::{StrokePoint, StrokeStyle};
use serde::{Deserialize, Serialize};

/// Strichart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineDash {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

impl LineDash {
    pub const ALL: [Self; 4] = [Self::Solid, Self::Dashed, Self::Dotted, Self::DashDot];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "Durchgezogen",
            Self::Dashed => "Gestrichelt",
            Self::Dotted => "Gepunktet",
            Self::DashDot => "Strich-Punkt",
        }
    }

    #[must_use]
    pub fn is_solid(&self) -> bool {
        *self == Self::Solid
    }
}

/// Linienenden. Pfeil nur am Ende, alle anderen an beiden Enden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnds {
    #[default]
    None,
    Arrow,
    DoubleArrow,
    Dot,
    Bar,
}

impl LineEnds {
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Arrow,
        Self::DoubleArrow,
        Self::Dot,
        Self::Bar,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "Keine",
            Self::Arrow => "Pfeil",
            Self::DoubleArrow => "Doppelpfeil",
            Self::Dot => "Punkt",
            Self::Bar => "Querstrich",
        }
    }

    #[must_use]
    pub fn is_none(&self) -> bool {
        *self == Self::None
    }
}

/// Zusatzform an einem Linienende.
#[derive(Debug, Clone, PartialEq)]
pub enum Decor {
    Disc {
        center: Point,
        radius: f32,
    },
    /// Konvexes Vieleck (Pfeilspitze, Querstrich).
    Poly(Vec<Point>),
}

/// Zerlegung eines Strichs mit Stil.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Styled {
    /// Durchgehende Teilstücke (ein Punkt = Tupfen).
    pub runs: Vec<Vec<StrokePoint>>,
    pub decor: Vec<Decor>,
}

/// `true`, wenn der Stil keine Sonderbehandlung braucht.
#[must_use]
pub fn is_plain(style: &StrokeStyle) -> bool {
    style.dash.is_solid() && style.ends.is_none()
}

/// Wie weit Enden über die Punkte hinausragen (für das umgebende Rechteck).
#[must_use]
pub fn decor_margin(style: &StrokeStyle) -> f32 {
    let w = style.width.max(0.0);
    match style.ends {
        LineEnds::None => 0.0,
        LineEnds::Arrow | LineEnds::DoubleArrow => arrow_len(w) * 0.5,
        LineEnds::Dot => dot_radius(w),
        LineEnds::Bar => bar_half(w),
    }
}

fn arrow_len(w: f32) -> f32 {
    3.0 * w + 4.0
}

fn dot_radius(w: f32) -> f32 {
    (w * 0.9).max(w * 0.5 + 1.5)
}

fn bar_half(w: f32) -> f32 {
    1.5 * w + 3.0
}

/// Gerade-Linie-Stift: Linie vom Anfangspunkt zur Stiftspitze `p`. Der Druck
/// beider Enden ist der bisher stärkste, damit die Linie beim Abheben (wenig
/// Druck) nicht dünner wird; `start.pressure` merkt ihn sich.
#[must_use]
pub fn straight_line(start: &mut StrokePoint, p: StrokePoint) -> Vec<StrokePoint> {
    start.pressure = start.pressure.max(p.pressure);
    let a = StrokePoint {
        pressure: start.pressure,
        ..*start
    };
    if a.pos().distance(p.pos()) < 1e-3 {
        return vec![a];
    }
    let b = StrokePoint {
        pressure: start.pressure,
        ..p
    };
    vec![a, b]
}

/// Zerlegt Punkte gemäß Stil. Für normale Striche genügt die Punktfolge selbst.
#[must_use]
pub fn layout(points: &[StrokePoint], style: &StrokeStyle) -> Styled {
    let mut out = Styled::default();
    if points.len() < 2 {
        out.runs.push(points.to_vec());
        return out;
    }
    let w = style.width.max(0.1);
    let mut pts = points.to_vec();
    let total = length(&pts);
    let (at_start, at_end) = match style.ends {
        LineEnds::None => (false, false),
        LineEnds::Arrow => (false, true),
        LineEnds::DoubleArrow | LineEnds::Dot | LineEnds::Bar => (true, true),
    };
    if total > 1e-3 {
        // Ende zuerst kürzen, damit der Anfang die ursprünglichen Indizes behält.
        for (on, reverse) in [(at_end, false), (at_start, true)] {
            if !on {
                continue;
            }
            if reverse {
                pts.reverse();
            }
            if let Some(d) = end_decor(&mut pts, style.ends, w, total) {
                out.decor.push(d);
            }
            if reverse {
                pts.reverse();
            }
        }
    }
    out.runs = dash_runs(&pts, style.dash, w);
    out
}

fn length(pts: &[StrokePoint]) -> f32 {
    pts.windows(2)
        .map(|w| w[0].pos().distance(w[1].pos()))
        .sum()
}

fn lerp(a: &StrokePoint, b: &StrokePoint, t: f32) -> StrokePoint {
    let t = t.clamp(0.0, 1.0);
    StrokePoint {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        pressure: a.pressure + (b.pressure - a.pressure) * t,
        tilt_x: a.tilt_x,
        tilt_y: a.tilt_y,
        t_ms: a.t_ms,
    }
}

/// Punkt im Abstand `d` (Bogenlänge) vor dem letzten Punkt.
fn point_back(pts: &[StrokePoint], d: f32) -> Point {
    let mut left = d;
    for i in (1..pts.len()).rev() {
        let (a, b) = (&pts[i - 1], &pts[i]);
        let l = a.pos().distance(b.pos());
        if l >= left && l > 0.0 {
            return lerp(b, a, left / l).pos();
        }
        left -= l;
    }
    pts[0].pos()
}

/// Kürzt die Punktfolge am Ende um `d` (Bogenlänge).
fn trim_end(pts: &mut Vec<StrokePoint>, d: f32) {
    let mut left = d;
    while pts.len() >= 2 {
        let n = pts.len();
        let l = pts[n - 2].pos().distance(pts[n - 1].pos());
        if l > left {
            let q = lerp(&pts[n - 1], &pts[n - 2], left / l);
            pts[n - 1] = q;
            return;
        }
        left -= l;
        pts.pop();
    }
}

/// Zusatzform am letzten Punkt; kürzt die Linie unter einer Pfeilspitze.
fn end_decor(pts: &mut Vec<StrokePoint>, ends: LineEnds, w: f32, total: f32) -> Option<Decor> {
    let tip = pts.last()?.pos();
    match ends {
        LineEnds::None => None,
        LineEnds::Dot => Some(Decor::Disc {
            center: tip,
            radius: dot_radius(w),
        }),
        LineEnds::Bar => {
            let back = point_back(pts, (w * 2.0).min(total * 0.5));
            let dir = (tip - back).normalized()?;
            let (n, h, t) = (dir.perp(), bar_half(w), (w * 0.5).max(0.4));
            Some(Decor::Poly(vec![
                tip + n * h - dir * t,
                tip + n * h + dir * t,
                tip - n * h + dir * t,
                tip - n * h - dir * t,
            ]))
        }
        LineEnds::Arrow | LineEnds::DoubleArrow => {
            // Kurze Linien bekommen eine kleinere Spitze.
            let len = arrow_len(w).min(total * 0.45);
            let back = point_back(pts, len);
            let dir = (tip - back).normalized()?;
            let n = dir.perp();
            let half = len * 0.45;
            let base = tip - dir * len;
            // Linie endet innerhalb der Spitze, damit keine runde Kappe heraussteht.
            trim_end(pts, len * 0.7);
            Some(Decor::Poly(vec![tip, base + n * half, base - n * half]))
        }
    }
}

/// Teilt die Punktfolge nach dem Strichmuster in Stücke.
fn dash_runs(pts: &[StrokePoint], dash: LineDash, w: f32) -> Vec<Vec<StrokePoint>> {
    let on = 4.0 * w + 3.0;
    let gap = 2.5 * w + 2.0;
    let dot_gap = 2.5 * w + 1.5;
    // (Länge, sichtbar); Länge 0 = Tupfen.
    let pattern: &[(f32, bool)] = match dash {
        LineDash::Solid => return vec![pts.to_vec()],
        LineDash::Dashed => &[(on, true), (gap, false)],
        LineDash::Dotted => &[(0.0, true), (dot_gap, false)],
        LineDash::DashDot => &[(on, true), (gap, false), (0.0, true), (gap, false)],
    };
    let mut runs: Vec<Vec<StrokePoint>> = Vec::new();
    let Some(first) = pts.first() else {
        return runs;
    };
    let mut k = 0;
    let mut remaining = pattern[0].0;
    let mut drawing = pattern[0].1;
    let mut cur: Vec<StrokePoint> = if drawing { vec![*first] } else { Vec::new() };
    let finish = |cur: &mut Vec<StrokePoint>, runs: &mut Vec<Vec<StrokePoint>>| {
        let mut run = std::mem::take(cur);
        if run.len() == 2 && run[0].pos().distance(run[1].pos()) < 1e-4 {
            run.pop();
        }
        if !run.is_empty() {
            runs.push(run);
        }
    };
    for seg in pts.windows(2) {
        let (a, b) = (&seg[0], &seg[1]);
        let l = a.pos().distance(b.pos());
        if !l.is_finite() {
            continue;
        }
        let mut used = 0.0;
        // Muster hat immer eine Lücke > 0, die Schleife endet also.
        while l - used >= remaining {
            used += remaining;
            let q = if l > 0.0 { lerp(a, b, used / l) } else { *b };
            if drawing {
                cur.push(q);
                finish(&mut cur, &mut runs);
            }
            k = (k + 1) % pattern.len();
            remaining = pattern[k].0;
            drawing = pattern[k].1;
            if drawing {
                cur.push(q);
            }
        }
        remaining -= l - used;
        if drawing {
            cur.push(*b);
        }
    }
    if drawing {
        finish(&mut cur, &mut runs);
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::PenKind;

    fn line(len: f32) -> Vec<StrokePoint> {
        (0..=100)
            .map(|i| StrokePoint::new(i as f32 * len / 100.0, 0.0, 0.5))
            .collect()
    }

    fn style(dash: LineDash, ends: LineEnds) -> StrokeStyle {
        StrokeStyle {
            pen: PenKind::Ballpoint,
            width: 2.0,
            pressure_sensitivity: 0.0,
            dash,
            ends,
            ..StrokeStyle::default()
        }
    }

    #[test]
    fn straight_line_keeps_start_and_strongest_pressure() {
        let mut start = StrokePoint::new(10.0, 10.0, 0.3);
        assert_eq!(
            straight_line(&mut start, StrokePoint::new(10.0, 10.0, 0.3)).len(),
            1
        );
        let l = straight_line(&mut start, StrokePoint::new(50.0, 30.0, 0.8));
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].pos(), Point::new(10.0, 10.0));
        // Beim Abheben sinkt der Druck – die Linie bleibt so breit wie zuvor.
        let l = straight_line(&mut start, StrokePoint::new(90.0, 10.0, 0.1));
        assert_eq!(l[1].pos(), Point::new(90.0, 10.0));
        assert!(l.iter().all(|q| (q.pressure - 0.8).abs() < 1e-6));
    }

    #[test]
    fn plain_style_has_no_extras() {
        assert!(is_plain(&StrokeStyle::default()));
        assert!(!is_plain(&style(LineDash::Dashed, LineEnds::None)));
        assert!(!is_plain(&style(LineDash::Solid, LineEnds::Arrow)));
        assert!(decor_margin(&StrokeStyle::default()).abs() < 1e-6);
    }

    #[test]
    fn dashed_line_splits_into_equal_dashes() {
        let s = layout(&line(200.0), &style(LineDash::Dashed, LineEnds::None));
        // Muster: 11 pt Strich + 7 pt Lücke = 18 pt → 200/18 ≈ 11 Striche.
        assert!((11..=12).contains(&s.runs.len()), "{}", s.runs.len());
        let first = length(&s.runs[0]);
        assert!((first - 11.0).abs() < 0.01, "{first}");
        // Zwischen zwei Strichen liegt die Lücke.
        let gap = s.runs[0].last().unwrap().pos().distance(s.runs[1][0].pos());
        assert!((gap - 7.0).abs() < 0.01, "{gap}");
    }

    #[test]
    fn dotted_line_gives_single_point_runs() {
        let s = layout(&line(100.0), &style(LineDash::Dotted, LineEnds::None));
        assert!(s.runs.iter().all(|r| r.len() == 1));
        // Abstand 6,5 pt → 16 Tupfen inklusive Anfang.
        assert_eq!(s.runs.len(), 16);
    }

    #[test]
    fn dash_dot_alternates() {
        let s = layout(&line(200.0), &style(LineDash::DashDot, LineEnds::None));
        assert!(s.runs[0].len() > 1);
        assert_eq!(s.runs[1].len(), 1);
        assert!(s.runs[2].len() > 1);
    }

    #[test]
    fn dash_follows_corners() {
        let pts = vec![
            StrokePoint::new(0.0, 0.0, 0.5),
            StrokePoint::new(5.0, 0.0, 0.5),
            StrokePoint::new(5.0, 50.0, 0.5),
        ];
        let s = layout(&pts, &style(LineDash::Dashed, LineEnds::None));
        // Erster Strich (11 pt) läuft um die Ecke.
        assert_eq!(s.runs[0].len(), 3);
        assert!((s.runs[0][2].y - 6.0).abs() < 1e-3);
    }

    #[test]
    fn arrow_adds_head_and_shortens_line() {
        let s = layout(&line(100.0), &style(LineDash::Solid, LineEnds::Arrow));
        assert_eq!(s.decor.len(), 1);
        let Decor::Poly(head) = &s.decor[0] else {
            panic!("Spitze fehlt")
        };
        assert_eq!(head[0], Point::new(100.0, 0.0));
        let end = s.runs[0].last().unwrap().x;
        assert!(end < 100.0 && end > 90.0, "{end}");
        // Anfang unverändert.
        assert!(s.runs[0][0].x.abs() < 1e-6);
        let both = layout(&line(100.0), &style(LineDash::Solid, LineEnds::DoubleArrow));
        assert_eq!(both.decor.len(), 2);
        assert!(both.runs[0][0].x > 1.0);
    }

    #[test]
    fn dot_and_bar_ends_on_both_sides() {
        let d = layout(&line(50.0), &style(LineDash::Solid, LineEnds::Dot));
        assert_eq!(d.decor.len(), 2);
        assert!(matches!(d.decor[0], Decor::Disc { .. }));
        let b = layout(&line(50.0), &style(LineDash::Solid, LineEnds::Bar));
        let Decor::Poly(q) = &b.decor[0] else {
            panic!("Querstrich fehlt")
        };
        // Querstrich steht senkrecht zur Linie.
        let ys: Vec<f32> = q.iter().map(|p| p.y.abs()).collect();
        assert!(ys.iter().all(|&y| (y - bar_half(2.0)).abs() < 1e-3));
        // Linie wird nicht gekürzt.
        assert!((length(&b.runs[0]) - 50.0).abs() < 1e-3);
    }

    #[test]
    fn short_and_degenerate_lines_do_not_panic() {
        for ends in LineEnds::ALL {
            for dash in LineDash::ALL {
                let st = style(dash, ends);
                let _ = layout(&[], &st);
                let _ = layout(&[StrokePoint::new(1.0, 1.0, 0.5)], &st);
                let same = [StrokePoint::new(1.0, 1.0, 0.5); 3];
                let _ = layout(&same, &st);
                let _ = layout(&line(0.5), &st);
            }
        }
    }
}
