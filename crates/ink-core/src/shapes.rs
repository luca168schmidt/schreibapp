//! Formerkennung: Aus einer gezeichneten Linie wird eine saubere Form,
//! wenn der Stift am Ende kurz still gehalten wird.
//!
//! Ablauf: Gesamtlänge und Ausdehnung bestimmen, dann
//! - **offen**: Linie (Abweichung zur Sehne klein) oder Pfeil
//!   (Schaft + zwei kurze Schenkel an der Spitze, „hin und zurück“ gezeichnet);
//! - **geschlossen**: Ellipse/Kreis (Fit über die Hauptachsen) gegen Polygon
//!   (Ramer-Douglas-Peucker); gewonnen hat der kleinere relative Fehler.
//!   Vierecke mit fast rechten Winkeln werden zum Rechteck, fast
//!   achsparallele Formen werden gerade gerückt.
//!
//! Die Toleranz `0..=1` skaliert alle Fehlergrenzen (höher = großzügiger).

use crate::geom::Point;

/// Erkannte Form in Seitenkoordinaten.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Line {
        a: Point,
        b: Point,
    },
    Arrow {
        a: Point,
        b: Point,
        head: f32,
    },
    Ellipse {
        center: Point,
        rx: f32,
        ry: f32,
        angle: f32,
    },
    /// Geschlossenes Vieleck (Dreieck, Rechteck …), Ecken in Zeichenreihenfolge.
    Polygon {
        corners: Vec<Point>,
    },
}

impl Shape {
    /// Kurzname für Meldungen.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Line { .. } => "Linie",
            Self::Arrow { .. } => "Pfeil",
            Self::Ellipse { rx, ry, .. } if (rx - ry).abs() < 1e-3 => "Kreis",
            Self::Ellipse { .. } => "Ellipse",
            Self::Polygon { corners } => match corners.len() {
                3 => "Dreieck",
                4 if is_rectangle(corners) => "Rechteck",
                4 => "Viereck",
                _ => "Vieleck",
            },
        }
    }

    /// Punkte zum Zeichnen der Form, ungefähr im Abstand `step`. Mehrere
    /// Teilzüge (Pfeilspitze) werden als ein durchgehender Zug geliefert.
    #[must_use]
    pub fn to_points(&self, step: f32) -> Vec<Point> {
        let step = step.max(0.1);
        match self {
            Self::Line { a, b } => segment(*a, *b, step, true),
            Self::Arrow { a, b, head } => {
                let mut pts = segment(*a, *b, step, true);
                let Some(dir) = (*b - *a).normalized() else {
                    return pts;
                };
                let back = dir * -1.0;
                let rot = |v: Point, deg: f32| {
                    let (s, c) = deg.to_radians().sin_cos();
                    Point::new(v.x * c - v.y * s, v.x * s + v.y * c)
                };
                let h1 = *b + rot(back, 28.0) * *head;
                let h2 = *b + rot(back, -28.0) * *head;
                pts.extend(segment(*b, h1, step, false));
                pts.extend(segment(h1, *b, step, false));
                pts.extend(segment(*b, h2, step, false));
                pts
            }
            Self::Ellipse {
                center,
                rx,
                ry,
                angle,
            } => {
                let circumference = std::f32::consts::PI
                    * (3.0 * (rx + ry) - ((3.0 * rx + ry) * (rx + 3.0 * ry)).max(0.0).sqrt());
                let n = ((circumference / step).ceil() as usize).clamp(24, 2000);
                let (s, c) = angle.sin_cos();
                (0..=n)
                    .map(|i| {
                        let t = std::f32::consts::TAU * i as f32 / n as f32;
                        let (x, y) = (rx * t.cos(), ry * t.sin());
                        Point::new(center.x + x * c - y * s, center.y + x * s + y * c)
                    })
                    .collect()
            }
            Self::Polygon { corners } => {
                let mut pts = Vec::new();
                for (i, &p) in corners.iter().enumerate() {
                    let q = corners[(i + 1) % corners.len()];
                    pts.extend(segment(p, q, step, i == 0));
                }
                pts
            }
        }
    }
}

/// Punkte von `a` nach `b` (ohne `a`, außer `with_start`).
fn segment(a: Point, b: Point, step: f32, with_start: bool) -> Vec<Point> {
    let n = ((a.distance(b) / step).ceil() as usize).clamp(1, 4000);
    let start = usize::from(!with_start);
    (start..=n)
        .map(|i| a + (b - a) * (i as f32 / n as f32))
        .collect()
}

fn path_length(pts: &[Point]) -> f32 {
    pts.windows(2).map(|w| w[0].distance(w[1])).sum()
}

fn dist_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let ab = b - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    if len2 <= f32::EPSILON {
        return p.distance(a);
    }
    let t = (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// Ramer-Douglas-Peucker; liefert Indizes der behaltenen Punkte.
fn rdp(pts: &[Point], eps: f32) -> Vec<usize> {
    fn rec(pts: &[Point], lo: usize, hi: usize, eps: f32, keep: &mut Vec<usize>) {
        if hi <= lo + 1 {
            return;
        }
        let (mut best, mut idx) = (0.0, lo);
        for i in lo + 1..hi {
            let d = dist_to_segment(pts[i], pts[lo], pts[hi]);
            if d > best {
                best = d;
                idx = i;
            }
        }
        if best > eps {
            rec(pts, lo, idx, eps, keep);
            keep.push(idx);
            rec(pts, idx, hi, eps, keep);
        }
    }
    if pts.len() < 2 {
        return (0..pts.len()).collect();
    }
    let mut keep = vec![0];
    rec(pts, 0, pts.len() - 1, eps, &mut keep);
    keep.push(pts.len() - 1);
    keep
}

fn bounds(pts: &[Point]) -> (Point, Point) {
    let mut lo = Point::new(f32::MAX, f32::MAX);
    let mut hi = Point::new(f32::MIN, f32::MIN);
    for p in pts {
        lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    (lo, hi)
}

fn angle_at(prev: Point, p: Point, next: Point) -> f32 {
    let (Some(u), Some(v)) = ((prev - p).normalized(), (next - p).normalized()) else {
        return 0.0;
    };
    (u.x * v.x + u.y * v.y).clamp(-1.0, 1.0).acos().to_degrees()
}

fn is_rectangle(c: &[Point]) -> bool {
    c.len() == 4
        && (0..4).all(|i| (angle_at(c[(i + 3) % 4], c[i], c[(i + 1) % 4]) - 90.0).abs() < 1.0)
}

/// Gerade Variante eines Strichs (z. B. für den Textmarker): Linie vom ersten
/// zum letzten Punkt mit gleichmäßigen Zwischenpunkten (Abstand `step`) und
/// mittlerem Druck. Kürzer als `step` oder weniger als zwei Punkte: unverändert.
#[must_use]
pub fn straighten(
    points: &[crate::stroke::StrokePoint],
    step: f32,
) -> Vec<crate::stroke::StrokePoint> {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return points.to_vec();
    };
    let a = first.pos();
    let b = last.pos();
    let len = (b - a).length();
    if points.len() < 2 || len < step.max(0.01) {
        return points.to_vec();
    }
    let pressure = points.iter().map(|p| p.pressure).sum::<f32>() / points.len() as f32;
    let n = ((len / step.max(0.01)).ceil() as usize).max(1);
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let p = a + (b - a) * t;
            let mut q = *first;
            q.x = p.x;
            q.y = p.y;
            q.pressure = pressure;
            q.t_ms = first.t_ms + ((last.t_ms.saturating_sub(first.t_ms)) as f32 * t) as u32;
            q
        })
        .collect()
}

/// Erkennt eine Form; `None`, wenn nichts gut genug passt.
#[must_use]
pub fn recognize(raw: &[Point], tolerance: f32) -> Option<Shape> {
    let tol = 0.6 + tolerance.clamp(0.0, 1.0) * 1.2; // 0,6 … 1,8
    // Doppelte Punkte (Stift steht still) entfernen.
    let mut pts: Vec<Point> = Vec::with_capacity(raw.len());
    for &p in raw {
        if pts.last().is_none_or(|q| q.distance(p) > 0.05) {
            pts.push(p);
        }
    }
    if pts.len() < 3 {
        return None;
    }
    let len = path_length(&pts);
    let (lo, hi) = bounds(&pts);
    let diag = lo.distance(hi);
    if len < 12.0 || diag < 8.0 {
        return None;
    }
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let gap = first.distance(last);
    let closed = gap < (0.18 * tol * len).min(0.35 * diag).max(4.0);

    if !closed {
        // Linie: alle Punkte nahe der Sehne, Sehne fast so lang wie der Weg.
        let dev = pts
            .iter()
            .map(|&p| dist_to_segment(p, first, last))
            .fold(0.0, f32::max);
        // Zittern verlängert den Weg; daher die Länge des vereinfachten Pfads nehmen.
        let eps = (0.02 * diag).max(1.5);
        let simple: Vec<Point> = rdp(&pts, eps).iter().map(|&i| pts[i]).collect();
        if dev < 0.06 * tol * gap && gap > 0.85 * path_length(&simple) {
            return Some(snap_line(first, last));
        }
        return arrow(&pts, len, tol);
    }

    let ellipse = fit_ellipse(&pts);
    let polygon = fit_polygon(&pts, diag, tol);
    match (ellipse, polygon) {
        (Some((e, ee)), Some((p, pe))) => {
            // Viele Ecken sehen oft nur wie eine zittrige Ellipse aus: dann muss das
            // Vieleck deutlich besser passen.
            let corners = match &p {
                Shape::Polygon { corners } => corners.len(),
                _ => 0,
            };
            let factor = if corners >= 5 { 0.6 } else { 1.1 };
            if pe <= ee * factor {
                (pe < 0.06 * tol).then_some(p)
            } else {
                (ee < 0.035 * tol).then_some(e)
            }
        }
        (Some((e, ee)), None) => (ee < 0.035 * tol).then_some(e),
        (None, Some((p, pe))) => (pe < 0.06 * tol).then_some(p),
        (None, None) => None,
    }
}

/// Fast waagerechte/senkrechte Linien gerade rücken (±6°).
fn snap_line(a: Point, b: Point) -> Shape {
    let d = b - a;
    let ang = d.y.atan2(d.x).to_degrees().rem_euclid(180.0);
    let b = if !(6.0..=174.0).contains(&ang) {
        Point::new(b.x, a.y)
    } else if (ang - 90.0).abs() < 6.0 {
        Point::new(a.x, b.y)
    } else {
        b
    };
    Shape::Line { a, b }
}

/// Pfeil: Schaft, dann zur Spitze zurück und zwei kurze Schenkel
/// (gezeichnet als Schaft → Schenkel 1 → Spitze → Schenkel 2 oder Schaft → Schenkel 1 → Schenkel 2).
fn arrow(pts: &[Point], len: f32, tol: f32) -> Option<Shape> {
    let idx = rdp(pts, 0.035 * len);
    let v: Vec<Point> = idx.iter().map(|&i| pts[i]).collect();
    if v.len() < 4 {
        return None;
    }
    let a = v[0];
    let tip = v[1];
    let shaft = a.distance(tip);
    if shaft < 0.55 * len {
        return None;
    }
    // Schaft muss gerade sein.
    let dev = pts[..=idx[1]]
        .iter()
        .map(|&p| dist_to_segment(p, a, tip))
        .fold(0.0, f32::max);
    if dev > 0.08 * tol * shaft {
        return None;
    }
    // Rest bleibt in der Nähe der Spitze (Schenkel kurz).
    let reach = pts[idx[1]..]
        .iter()
        .map(|p| p.distance(tip))
        .fold(0.0, f32::max);
    if reach > 0.45 * shaft || reach < 0.06 * shaft {
        return None;
    }
    // Schenkel zeigen nach hinten (zur Schaftseite).
    let dir = (tip - a).normalized()?;
    let backwards = v[2..]
        .iter()
        .filter(|p| p.distance(tip) > 0.3 * reach)
        .all(|&p| {
            let w = p - tip;
            w.x * dir.x + w.y * dir.y < 0.0
        });
    if !backwards {
        return None;
    }
    let Shape::Line { a, b } = snap_line(a, tip) else {
        return None;
    };
    Some(Shape::Arrow {
        a,
        b,
        head: reach.clamp(6.0, shaft * 0.4),
    })
}

/// Ellipse über Schwerpunkt und Hauptachsen; Fehler = mittlere relative Radiusabweichung.
fn fit_ellipse(pts: &[Point]) -> Option<(Shape, f32)> {
    // Gleichmäßig nachabtasten, damit langsame Stellen nicht mehr Gewicht haben.
    let len = path_length(pts);
    let samples = resample(pts, (len / 96.0).max(0.5));
    let n = samples.len() as f32;
    if n < 8.0 {
        return None;
    }
    let c = samples.iter().fold(Point::ZERO, |acc, &p| acc + p) * (1.0 / n);
    let (mut sxx, mut syy, mut sxy) = (0.0, 0.0, 0.0);
    for p in &samples {
        let d = *p - c;
        sxx += d.x * d.x;
        syy += d.y * d.y;
        sxy += d.x * d.y;
    }
    sxx /= n;
    syy /= n;
    sxy /= n;
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    let (s, co) = angle.sin_cos();
    // Radien per kleinster Quadrate auf A·u² + B·v² = 1 (robuster als die Varianz,
    // die bei gestreckten Ellipsen die Enden unterschätzt).
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for p in &samples {
        let d = *p - c;
        let u2 = f64::from(d.x * co + d.y * s).powi(2);
        let v2 = f64::from(-d.x * s + d.y * co).powi(2);
        a11 += u2 * u2;
        a12 += u2 * v2;
        a22 += v2 * v2;
        b1 += u2;
        b2 += v2;
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() < 1e-12 {
        return None;
    }
    let ia = (b1 * a22 - b2 * a12) / det;
    let ib = (a11 * b2 - a12 * b1) / det;
    if ia <= 0.0 || ib <= 0.0 {
        return None;
    }
    let rx = (1.0 / ia).sqrt() as f32;
    let ry = (1.0 / ib).sqrt() as f32;
    if rx < 2.0 || ry < 2.0 {
        return None;
    }
    let (lo, hi) = bounds(pts);
    let diag = lo.distance(hi).max(1.0);
    // Fehler als mittlerer Abstand zur Kurve, relativ zur Diagonale (wie beim Vieleck).
    let err = samples
        .iter()
        .map(|p| {
            let d = *p - c;
            let u = (d.x * co + d.y * s) / rx;
            let v = (-d.x * s + d.y * co) / ry;
            let rho = (u * u + v * v).sqrt().max(1e-3);
            (rho - 1.0).abs() * d.length() / rho
        })
        .sum::<f32>()
        / n
        / diag;
    // Die Form muss auch rundherum gezeichnet sein (nicht nur ein Bogen).
    let mut covered = [false; 12];
    for p in &samples {
        let d = *p - c;
        let u = (d.x * co + d.y * s) / rx;
        let v = (-d.x * s + d.y * co) / ry;
        let k = ((v.atan2(u) + std::f32::consts::PI) / std::f32::consts::TAU * 12.0) as usize;
        covered[k.min(11)] = true;
    }
    if covered.iter().filter(|c| **c).count() < 11 {
        return None;
    }
    // Fast rund → Kreis; fast achsparallel → gerade.
    let (rx, ry, angle) = if (rx - ry).abs() < 0.12 * rx.max(ry) {
        let r = 0.5 * (rx + ry);
        (r, r, 0.0)
    } else {
        let deg = angle.to_degrees().rem_euclid(180.0);
        if !(8.0..=172.0).contains(&deg) {
            (rx, ry, 0.0)
        } else if (deg - 90.0).abs() < 8.0 {
            (ry, rx, 0.0)
        } else {
            (rx, ry, angle)
        }
    };
    Some((
        Shape::Ellipse {
            center: c,
            rx,
            ry,
            angle,
        },
        err,
    ))
}

fn resample(pts: &[Point], step: f32) -> Vec<Point> {
    let mut out = vec![pts[0]];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let d = a.distance(b);
        let mut t = step - carry;
        while t <= d {
            out.push(a + (b - a) * (t / d));
            t += step;
        }
        carry = d - (t - step);
    }
    out
}

/// Polygon über RDP; Fehler = mittlerer Abstand zur Kontur relativ zur Diagonale.
fn fit_polygon(pts: &[Point], diag: f32, tol: f32) -> Option<(Shape, f32)> {
    // Geschlossene Kontur: Start ist meist eine Ecke; Ende mit Start verbinden.
    let mut ring = pts.to_vec();
    ring.push(pts[0]);
    let idx = rdp(&ring, 0.07 * tol.min(1.2) * diag);
    let mut corners: Vec<Point> = idx.iter().map(|&i| ring[i]).collect();
    corners.pop(); // letzter = erster
    // Ecke am Start/Ende zusammenlegen, falls dicht beieinander.
    if corners.len() >= 2 && corners[0].distance(corners[corners.len() - 1]) < 0.12 * diag {
        let last = corners.pop()?;
        corners[0] = (corners[0] + last) * 0.5;
    }
    // Fast gerade „Ecken“ entfernen.
    let mut changed = true;
    while changed && corners.len() > 3 {
        changed = false;
        for i in 0..corners.len() {
            let n = corners.len();
            let ang = angle_at(corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
            if ang > 160.0 {
                corners.remove(i);
                changed = true;
                break;
            }
        }
    }
    if !(3..=8).contains(&corners.len()) {
        return None;
    }
    let n = corners.len();
    let err = pts
        .iter()
        .map(|&p| {
            (0..n)
                .map(|i| dist_to_segment(p, corners[i], corners[(i + 1) % n]))
                .fold(f32::MAX, f32::min)
        })
        .sum::<f32>()
        / pts.len() as f32
        / diag;
    if n == 4 {
        corners = rectify(corners);
    }
    Some((Shape::Polygon { corners }, err))
}

/// Viereck mit Winkeln nahe 90° → exaktes Rechteck (achsparallel, wenn fast gerade).
fn rectify(c: Vec<Point>) -> Vec<Point> {
    let near_right =
        (0..4).all(|i| (angle_at(c[(i + 3) % 4], c[i], c[(i + 1) % 4]) - 90.0).abs() < 18.0);
    if !near_right {
        return c;
    }
    let center = c.iter().fold(Point::ZERO, |a, &p| a + p) * 0.25;
    // Richtung aus der mittleren Kantenrichtung (modulo 90°).
    let (mut sx, mut sy) = (0.0, 0.0);
    for i in 0..4 {
        let d = c[(i + 1) % 4] - c[i];
        let a = d.y.atan2(d.x) * 4.0;
        let l = d.length();
        sx += a.cos() * l;
        sy += a.sin() * l;
    }
    let mut angle = sy.atan2(sx) / 4.0;
    if angle.to_degrees().abs() < 8.0 {
        angle = 0.0;
    }
    let (s, co) = angle.sin_cos();
    let to_local = |p: Point| {
        let d = p - center;
        Point::new(d.x * co + d.y * s, -d.x * s + d.y * co)
    };
    let (mut hx, mut hy) = (0.0f32, 0.0f32);
    for &p in &c {
        let l = to_local(p);
        hx += l.x.abs();
        hy += l.y.abs();
    }
    hx /= 4.0;
    hy /= 4.0;
    // Reihenfolge der Ecken wie gezeichnet beibehalten (Umlaufsinn).
    let first = to_local(c[0]);
    let sx0 = if first.x < 0.0 { -1.0 } else { 1.0 };
    let sy0 = if first.y < 0.0 { -1.0 } else { 1.0 };
    let cross = {
        let a = c[1] - c[0];
        let b = c[2] - c[1];
        a.x * b.y - a.y * b.x
    };
    let local = [
        (sx0, sy0),
        if (cross > 0.0) == (sx0 * sy0 > 0.0) {
            (-sx0, sy0)
        } else {
            (sx0, -sy0)
        },
        (-sx0, -sy0),
        if (cross > 0.0) == (sx0 * sy0 > 0.0) {
            (sx0, -sy0)
        } else {
            (-sx0, sy0)
        },
    ];
    local
        .iter()
        .map(|&(a, b)| {
            let (x, y) = (a * hx, b * hy);
            center + Point::new(x * co - y * s, x * s + y * co)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leichtes, reproduzierbares Zittern.
    fn wobble(pts: Vec<Point>, amp: f32) -> Vec<Point> {
        pts.into_iter()
            .enumerate()
            .map(|(i, p)| {
                let k = i as f32;
                p + Point::new((k * 1.7).sin() * amp, (k * 2.3).cos() * amp)
            })
            .collect()
    }

    fn poly(corners: &[(f32, f32)], close: bool) -> Vec<Point> {
        let c: Vec<Point> = corners.iter().map(|&(x, y)| Point::new(x, y)).collect();
        let mut pts = Vec::new();
        let n = if close { c.len() } else { c.len() - 1 };
        for i in 0..n {
            pts.extend(segment(c[i], c[(i + 1) % c.len()], 2.0, i == 0));
        }
        pts
    }

    fn circle(cx: f32, cy: f32, rx: f32, ry: f32, turns: f32) -> Vec<Point> {
        (0..=120)
            .map(|i| {
                let t = std::f32::consts::TAU * turns * i as f32 / 120.0;
                Point::new(cx + rx * t.cos(), cy + ry * t.sin())
            })
            .collect()
    }

    #[test]
    fn line_is_recognized_and_snapped() {
        let pts = wobble(poly(&[(10.0, 10.0), (200.0, 14.0)], false), 1.0);
        match recognize(&pts, 0.5) {
            Some(Shape::Line { a, b }) => assert!((a.y - b.y).abs() < 1e-3, "waagerecht"),
            other => panic!("{other:?}"),
        }
        let pts = poly(&[(0.0, 0.0), (100.0, 60.0)], false);
        assert!(matches!(recognize(&pts, 0.5), Some(Shape::Line { .. })));
    }

    #[test]
    fn circle_and_ellipse() {
        let pts = wobble(circle(100.0, 100.0, 50.0, 48.0, 1.0), 1.2);
        match recognize(&pts, 0.5) {
            Some(s @ Shape::Ellipse { .. }) => assert_eq!(s.label(), "Kreis"),
            other => panic!("{other:?}"),
        }
        let pts = wobble(circle(100.0, 100.0, 90.0, 40.0, 1.0), 1.0);
        match recognize(&pts, 0.5) {
            Some(Shape::Ellipse { rx, ry, angle, .. }) => {
                assert!(
                    (rx - 90.0).abs() < 6.0 && (ry - 40.0).abs() < 6.0,
                    "{rx} {ry}"
                );
                assert!(angle.abs() < 1e-3);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rectangle_triangle_and_polygon() {
        let pts = wobble(
            poly(
                &[(0.0, 0.0), (150.0, 3.0), (152.0, 90.0), (2.0, 88.0)],
                true,
            ),
            1.0,
        );
        match recognize(&pts, 0.5) {
            Some(s @ Shape::Polygon { .. }) => assert_eq!(s.label(), "Rechteck"),
            other => panic!("{other:?}"),
        }
        let pts = wobble(poly(&[(0.0, 0.0), (120.0, 10.0), (50.0, 110.0)], true), 1.0);
        match recognize(&pts, 0.5) {
            Some(s @ Shape::Polygon { .. }) => assert_eq!(s.label(), "Dreieck"),
            other => panic!("{other:?}"),
        }
        let pts = poly(
            &[
                (0.0, 50.0),
                (50.0, 0.0),
                (120.0, 10.0),
                (140.0, 80.0),
                (60.0, 120.0),
            ],
            true,
        );
        match recognize(&pts, 0.5) {
            Some(Shape::Polygon { corners }) => assert_eq!(corners.len(), 5),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn arrow_drawn_in_one_stroke() {
        // Schaft, Schenkel 1, zurück zur Spitze, Schenkel 2.
        let pts = wobble(
            poly(
                &[
                    (0.0, 100.0),
                    (200.0, 100.0),
                    (175.0, 85.0),
                    (200.0, 100.0),
                    (175.0, 115.0),
                ],
                false,
            ),
            0.6,
        );
        match recognize(&pts, 0.5) {
            Some(Shape::Arrow { a, b, head }) => {
                assert!(a.distance(Point::new(0.0, 100.0)) < 4.0);
                assert!(b.distance(Point::new(200.0, 100.0)) < 4.0);
                assert!(head > 15.0 && head < 40.0, "{head}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn handwriting_is_not_a_shape() {
        // Schreibschrift-ähnliche Wellen und Schleifen.
        let wave: Vec<Point> = (0..200)
            .map(|i| {
                let x = i as f32;
                Point::new(x, (x * 0.25).sin() * 12.0)
            })
            .collect();
        assert_eq!(recognize(&wave, 0.5), None);
        let loops: Vec<Point> = (0..300)
            .map(|i| {
                let t = i as f32 * 0.08;
                Point::new(t * 8.0 + 10.0 * t.cos(), 10.0 * t.sin())
            })
            .collect();
        assert_eq!(recognize(&loops, 0.5), None);
        // Halbkreis (Bogen) ist keine Ellipse.
        let arc = circle(0.0, 0.0, 50.0, 50.0, 0.5);
        assert!(!matches!(recognize(&arc, 0.5), Some(Shape::Ellipse { .. })));
        // Zu klein.
        assert_eq!(
            recognize(&poly(&[(0.0, 0.0), (5.0, 1.0)], false), 0.5),
            None
        );
    }

    #[test]
    fn shapes_produce_closed_outlines() {
        let s = Shape::Ellipse {
            center: Point::new(0.0, 0.0),
            rx: 50.0,
            ry: 30.0,
            angle: 0.3,
        };
        let pts = s.to_points(2.0);
        assert!(pts.len() > 50);
        assert!(pts[0].distance(pts[pts.len() - 1]) < 0.01);
        let r = Shape::Polygon {
            corners: vec![
                Point::new(0.0, 0.0),
                Point::new(10.0, 0.0),
                Point::new(10.0, 10.0),
            ],
        };
        let pts = r.to_points(1.0);
        assert!(pts[0].distance(pts[pts.len() - 1]) < 0.01);
        let a = Shape::Arrow {
            a: Point::new(0.0, 0.0),
            b: Point::new(100.0, 0.0),
            head: 20.0,
        };
        assert!(a.to_points(2.0).iter().all(|p| p.x <= 100.0 + 1e-3));
    }

    #[test]
    fn straighten_makes_exact_line() {
        use crate::stroke::StrokePoint;
        let pts: Vec<StrokePoint> = (0..50)
            .map(|i| {
                StrokePoint::new(
                    i as f32 * 2.0,
                    (i as f32 * 0.7).sin() * 3.0,
                    0.4 + (i % 3) as f32 * 0.1,
                )
            })
            .collect();
        let out = straighten(&pts, 2.0);
        let a = out[0].pos();
        let b = out[out.len() - 1].pos();
        assert_eq!(a, pts[0].pos());
        assert_eq!(b, pts[49].pos());
        let dir = (b - a) * (1.0 / (b - a).length());
        for p in &out {
            let v = p.pos() - a;
            let cross = v.x * dir.y - v.y * dir.x;
            assert!(cross.abs() < 1e-3);
        }
        let short = straighten(&pts[..1], 2.0);
        assert_eq!(short.len(), 1);
    }
}
