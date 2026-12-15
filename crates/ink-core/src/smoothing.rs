//! Handschriftglättung.
//!
//! Zwei Stufen, beide über eine Stärke `0..=1` (Regler 0–100 %) gesteuert:
//!
//! 1. [`Stabilizer`] – läuft live während des Schreibens („Lazy Brush“):
//!    Der geglättete Punkt hängt an einer unsichtbaren Schnur der Länge `r`
//!    hinter dem Stift und bewegt sich erst, wenn die Schnur gespannt ist.
//!    Zittern kleiner als `r` verschwindet, ohne dass Ecken rund gezogen werden.
//! 2. [`smooth_points`] – nach dem Absetzen: gewichteter gleitender
//!    Mittelwert (Endpunkte bleiben fest) und anschließend zentripetale
//!    Catmull-Rom-Interpolation für eine weiche, dichte Kurve.
//!
//! Stärke 0 lässt die Punkte unverändert.

use crate::geom::Point;
use crate::stroke::StrokePoint;

/// Maximale Schnurlänge des Stabilisators in Bildschirm-Punkten bei 100 %.
pub const MAX_STABILIZER_RADIUS: f32 = 6.0;

/// Live-Stabilisierung während des Schreibens.
#[derive(Debug, Clone)]
pub struct Stabilizer {
    radius: f32,
    current: Option<StrokePoint>,
}

impl Stabilizer {
    /// `strength` in `0..=1`; `units_per_screen_pt` rechnet die Schnurlänge in
    /// Seitenkoordinaten um (1 / Zoom), damit sich die Glättung bei jedem Zoom gleich anfühlt.
    #[must_use]
    pub fn new(strength: f32, units_per_screen_pt: f32) -> Self {
        let s = strength.clamp(0.0, 1.0);
        Self {
            radius: s * s * MAX_STABILIZER_RADIUS * units_per_screen_pt.max(0.0),
            current: None,
        }
    }

    /// Nimmt einen Rohpunkt entgegen und liefert den nächsten geglätteten Punkt,
    /// falls sich der Stabilisator bewegt hat.
    pub fn push(&mut self, raw: StrokePoint) -> Option<StrokePoint> {
        let Some(cur) = self.current else {
            self.current = Some(raw);
            return Some(raw);
        };
        if self.radius <= 0.0 {
            self.current = Some(raw);
            return Some(raw);
        }
        let d = raw.pos() - cur.pos();
        let dist = d.length();
        if dist <= self.radius {
            // Druck dennoch nachführen, damit An- und Abschwellen sichtbar bleibt.
            let mut c = cur;
            c.pressure = raw.pressure;
            self.current = Some(c);
            return None;
        }
        let pos = cur.pos() + d * ((dist - self.radius) / dist);
        let next = StrokePoint {
            x: pos.x,
            y: pos.y,
            ..raw
        };
        self.current = Some(next);
        Some(next)
    }

    /// Strichende: der letzte Rohpunkt wird übernommen, damit der Strich dort endet, wo der Stift war.
    #[must_use]
    pub fn finish(&self, raw: StrokePoint) -> Option<StrokePoint> {
        match self.current {
            Some(c) if c.pos().distance(raw.pos()) > f32::EPSILON => Some(raw),
            _ => None,
        }
    }
}

fn lerp_point(a: &StrokePoint, b: &StrokePoint, t: f32) -> StrokePoint {
    StrokePoint {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        pressure: a.pressure + (b.pressure - a.pressure) * t,
        tilt_x: if t < 0.5 { a.tilt_x } else { b.tilt_x },
        tilt_y: if t < 0.5 { a.tilt_y } else { b.tilt_y },
        t_ms: if t < 0.5 { a.t_ms } else { b.t_ms },
    }
}

/// Gauß-gewichteter Mittelwert entlang der Bogenlänge mit Standardabweichung `sigma`.
/// Zu den Enden hin schrumpft das Fenster, die Endpunkte bleiben unverändert.
fn gaussian_smooth(points: &[StrokePoint], sigma: f32) -> Vec<StrokePoint> {
    let n = points.len();
    if sigma <= 0.0 || n < 3 {
        return points.to_vec();
    }
    let mut arc = Vec::with_capacity(n);
    let mut acc = 0.0_f32;
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            acc += points[i - 1].pos().distance(p.pos());
        }
        arc.push(acc);
    }
    let total = acc;
    (0..n)
        .map(|i| {
            let local = sigma.min(arc[i] * 0.5).min((total - arc[i]) * 0.5);
            if local <= 1e-6 {
                return points[i];
            }
            let reach = 2.5 * local;
            let inv = 1.0 / (2.0 * local * local);
            let (mut sx, mut sy, mut sp, mut sw) = (0.0, 0.0, 0.0, 0.0);
            let mut add = |j: usize| {
                let d = arc[j] - arc[i];
                let w = (-d * d * inv).exp();
                sx += points[j].x * w;
                sy += points[j].y * w;
                sp += points[j].pressure * w;
                sw += w;
            };
            add(i);
            let mut j = i;
            while j > 0 && arc[i] - arc[j - 1] <= reach {
                j -= 1;
                add(j);
            }
            let mut j = i;
            while j + 1 < n && arc[j + 1] - arc[i] <= reach {
                j += 1;
                add(j);
            }
            StrokePoint {
                x: sx / sw,
                y: sy / sw,
                pressure: sp / sw,
                ..points[i]
            }
        })
        .collect()
}

/// Zentripetale Catmull-Rom-Kurve durch p1 → p2 (p0, p3 sind Nachbarn), Parameter `t` in `0..=1`.
fn catmull_rom(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    fn knot(ti: f32, a: Point, b: Point) -> f32 {
        ti + a.distance(b).sqrt().max(1e-4)
    }
    let t0 = 0.0;
    let t1 = knot(t0, p0, p1);
    let t2 = knot(t1, p1, p2);
    let t3 = knot(t2, p2, p3);
    let t = t1 + (t2 - t1) * t;
    let lerp = |a: Point, b: Point, ta: f32, tb: f32| {
        a * ((tb - t) / (tb - ta)) + b * ((t - ta) / (tb - ta))
    };
    let a1 = lerp(p0, p1, t0, t1);
    let a2 = lerp(p1, p2, t1, t2);
    let a3 = lerp(p2, p3, t2, t3);
    let b1 = lerp(a1, a2, t0, t2);
    let b2 = lerp(a2, a3, t1, t3);
    lerp(b1, b2, t1, t2)
}

/// Unterteilt die Polylinie mit Catmull-Rom so, dass kein Abschnitt länger als `max_seg` ist.
#[must_use]
pub fn catmull_rom_resample(points: &[StrokePoint], max_seg: f32) -> Vec<StrokePoint> {
    let n = points.len();
    if n < 3 || max_seg <= 0.0 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n - 1 {
        let p1 = &points[i];
        let p2 = &points[i + 1];
        let p0 = if i == 0 {
            p1.pos() * 2.0 - p2.pos()
        } else {
            points[i - 1].pos()
        };
        let p3 = if i + 2 < n {
            points[i + 2].pos()
        } else {
            p2.pos() * 2.0 - p1.pos()
        };
        out.push(*p1);
        let len = p1.pos().distance(p2.pos());
        // Begrenzt auf höchstens 64 Unterteilungen pro Abschnitt.
        let steps = (len / max_seg).ceil().clamp(1.0, 64.0) as usize;
        for s in 1..steps {
            let t = s as f32 / steps as f32;
            let pos = catmull_rom(p0, p1.pos(), p2.pos(), p3, t);
            let mut q = lerp_point(p1, p2, t);
            if pos.x.is_finite() && pos.y.is_finite() {
                q.x = pos.x;
                q.y = pos.y;
            }
            out.push(q);
        }
    }
    if let Some(last) = points.last() {
        out.push(*last);
    }
    out
}

/// Maximale Glättungsbreite (Standardabweichung) in Bildschirm-Punkten bei 100 %.
pub const MAX_SMOOTH_SIGMA: f32 = 2.5;

/// Glättet einen fertigen Strich. `strength` in `0..=1`; `units_per_screen_pt`
/// rechnet Bildschirm- in Seitenkoordinaten um (1 / Zoom).
#[must_use]
pub fn smooth_points(
    points: &[StrokePoint],
    strength: f32,
    units_per_screen_pt: f32,
) -> Vec<StrokePoint> {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.0 || points.len() < 3 {
        return points.to_vec();
    }
    let units = units_per_screen_pt.max(1e-6);
    let averaged = gaussian_smooth(points, s * MAX_SMOOTH_SIGMA * units);
    catmull_rom_resample(&averaged, 0.5 * units)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_with_noise(n: usize, noise: f32) -> Vec<StrokePoint> {
        // Deterministisches „Zittern“ (einfacher LCG) ohne Zufallsbibliothek.
        let mut state: u32 = 12_345;
        (0..n)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let jitter = (state >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
                StrokePoint::new(i as f32 * 0.5, jitter * 2.0 * noise, 0.5)
            })
            .collect()
    }

    fn mean_abs_y(points: &[StrokePoint]) -> f32 {
        points.iter().map(|p| p.y.abs()).sum::<f32>() / points.len() as f32
    }

    #[test]
    fn zero_strength_is_identity() {
        let pts = line_with_noise(20, 1.0);
        assert_eq!(smooth_points(&pts, 0.0, 1.0), pts);
        let mut st = Stabilizer::new(0.0, 1.0);
        for p in &pts {
            assert_eq!(st.push(*p), Some(*p));
        }
    }

    #[test]
    fn smoothing_reduces_jitter_and_keeps_endpoints() {
        let pts = line_with_noise(60, 1.0);
        let out = smooth_points(&pts, 1.0, 1.0);
        assert!(
            mean_abs_y(&out) < mean_abs_y(&pts) * 0.6,
            "{} vs {}",
            mean_abs_y(&out),
            mean_abs_y(&pts)
        );
        assert_eq!(out.first(), pts.first());
        assert_eq!(out.last(), pts.last());
        // Stärkere Glättung glättet mehr.
        let weak = smooth_points(&pts, 0.3, 1.0);
        assert!(mean_abs_y(&out) < mean_abs_y(&weak));
    }

    #[test]
    fn catmull_rom_passes_through_control_points_and_densifies() {
        let pts: Vec<_> = [(0.0, 0.0), (10.0, 10.0), (20.0, 0.0), (30.0, 10.0)]
            .iter()
            .map(|&(x, y)| StrokePoint::new(x, y, 0.5))
            .collect();
        let out = catmull_rom_resample(&pts, 1.0);
        for p in &pts {
            assert!(out.iter().any(|q| q.pos().distance(p.pos()) < 1e-4));
        }
        assert!(
            out.windows(2)
                .all(|w| w[0].pos().distance(w[1].pos()) <= 1.6)
        );
        assert!(out.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn catmull_rom_handles_duplicate_points() {
        let pts = vec![StrokePoint::new(1.0, 1.0, 0.5); 4];
        let out = catmull_rom_resample(&pts, 0.5);
        assert!(out.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn stabilizer_ignores_small_jitter_and_follows_large_moves() {
        let mut st = Stabilizer::new(1.0, 1.0);
        let r = MAX_STABILIZER_RADIUS;
        assert!(st.push(StrokePoint::new(0.0, 0.0, 0.5)).is_some());
        assert!(st.push(StrokePoint::new(r * 0.5, 0.0, 0.5)).is_none());
        let moved = st.push(StrokePoint::new(r + 10.0, 0.0, 0.5)).unwrap();
        assert!((moved.x - 10.0).abs() < 1e-4, "{}", moved.x);
        // Am Ende wird der echte Stiftpunkt erreicht.
        let end = StrokePoint::new(r + 10.0, 0.0, 0.5);
        assert_eq!(st.finish(end), Some(end));
    }

    #[test]
    fn stabilizer_scales_with_zoom() {
        // Bei Zoom 2 (0,5 Seiteneinheiten pro Bildschirmpunkt) ist die Schnur halb so lang.
        let mut st = Stabilizer::new(1.0, 0.5);
        st.push(StrokePoint::new(0.0, 0.0, 0.5));
        assert!(
            st.push(StrokePoint::new(MAX_STABILIZER_RADIUS * 0.6, 0.0, 0.5))
                .is_some()
        );
    }
}
