//! Gesten am PDF (umschaltbar, `Settings::pdf_gestures`): Mit dem Stift
//! - Text **unterstreichen** oder **einkreisen** = Text markieren,
//! - ein **Rechteck** oder ein **L** (zwei Seiten eines Rechtecks) ziehen =
//!   Bereich als Bild in die Zwischenablage kopieren (Strg+V fügt es hier oder
//!   in einem anderen Dokument in Originalgröße ein).
//!
//! Erkannt wird beim Absetzen des Strichs, nur auf PDF-Seiten. Die Formerkennung
//! ist rein ([`classify`]); normale Schrift ist kleiner als die Mindestmaße und
//! bleibt ein Strich. Unterstreichen/Einkreisen greifen nur, wenn dabei
//! tatsächlich PDF-Text getroffen wird.

use super::SchreibApp;
use ink_core::annot::MarkupKind;
use ink_pdf::text;

/// Beschriftung des Schalters (Einstellungen und Leiste „PDF-Text“).
pub(crate) const TOGGLE_LABEL: &str = "Gesten am PDF";
pub(crate) const TOGGLE_HELP: &str = "Mit dem Stift Text unterstreichen oder einkreisen = markieren; \
     ein Rechteck oder ein L ziehen = Bereich als Bild kopieren (mit Strg+V \
     einfügen, auch in einem anderen Dokument).";

/// Mindestbreite einer Unterstreichung, Mindestmaß einer Schleife (Seitenpunkte).
const MIN_GESTURE: f32 = 20.0;
/// Mindestlänge jedes Schenkels eines L bzw. jeder Rechteckseite.
const MIN_LEG: f32 = 25.0;
/// Längere Kante des kopierten Bildes: 3 Pixel je Punkt, höchstens so viele Pixel.
const AREA_MAX_PX: f32 = 3000.0;

/// Erkannte Form eines Strichs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    /// Ungefähr waagerechte Linie von `x0` bis `x1` auf Höhe `y`.
    Underline { x0: f32, x1: f32, y: f32 },
    /// Geschlossene Schleife (Umriss).
    Loop(Vec<(f32, f32)>),
    /// Rechteck oder L: Bereich `x0, y0, x1, y1`.
    Area([f32; 4]),
}

/// Bereich, der zuletzt als Bild kopiert wurde (zum Einfügen in Originalgröße).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct AreaCopy {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pt_per_px: f32,
}

fn bbox(pts: &[(f32, f32)]) -> [f32; 4] {
    let mut r = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for &(x, y) in pts {
        r[0] = r[0].min(x);
        r[1] = r[1].min(y);
        r[2] = r[2].max(x);
        r[3] = r[3].max(y);
    }
    r
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Abstand von `p` zur Strecke `a`–`b`.
fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 <= f32::EPSILON {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Liegen die Punkte nah an der Strecke vom ersten zum letzten, ohne Hin und
/// Her? Schrift (auch flache wie „mmm“) ist deutlich länger als ihre Sehne.
fn straight(pts: &[(f32, f32)]) -> bool {
    let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else {
        return false;
    };
    let chord = dist(a, b);
    let tol = (chord * 0.08).max(3.0);
    let path: f32 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    path <= chord * 1.15 + 2.0 && pts.iter().all(|&p| seg_dist(p, a, b) <= tol)
}

/// Richtung einer Strecke: `Some(true)` waagerecht, `Some(false)` senkrecht
/// (jeweils höchstens 20° Abweichung), sonst `None`.
fn axis(a: (f32, f32), b: (f32, f32)) -> Option<bool> {
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    let tan20 = 0.364;
    if dy <= dx * tan20 {
        Some(true)
    } else if dx <= dy * tan20 {
        Some(false)
    } else {
        None
    }
}

/// Form eines Strichs (Punkte in Seitenpunkten) oder `None` für gewöhnliche Schrift.
pub(crate) fn classify(pts: &[(f32, f32)]) -> Option<Shape> {
    let (&first, &last) = (pts.first()?, pts.last()?);
    if pts.len() < 3 {
        return None;
    }
    let b = bbox(pts);
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let diag = w.hypot(h);
    if diag < MIN_GESTURE {
        return None;
    }
    let closed = dist(first, last) <= (diag * 0.2).max(6.0);
    if closed {
        if w < MIN_GESTURE || h < MIN_GESTURE {
            return None;
        }
        // Rechteck: alle vier Ecken werden erreicht und fast alle Punkte liegen
        // am Rand. Ein Kreis verfehlt die Ecken deutlich (≈ 0,2 × Durchmesser).
        let m = w.min(h);
        let corner_tol = m * 0.15;
        let corners = [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])];
        let all_corners = corners
            .iter()
            .all(|&c| pts.iter().any(|&p| dist(p, c) <= corner_tol));
        let edge_tol = (m * 0.08).max(3.0);
        let on_edge = pts
            .iter()
            .filter(|&&(x, y)| {
                let d = (x - b[0]).abs().min((x - b[2]).abs());
                let e = (y - b[1]).abs().min((y - b[3]).abs());
                d.min(e) <= edge_tol
            })
            .count();
        if all_corners && w >= MIN_LEG && h >= MIN_LEG && on_edge * 100 >= pts.len() * 85 {
            return Some(Shape::Area(b));
        }
        return Some(Shape::Loop(pts.to_vec()));
    }
    // Unterstreichung: lang, flach, gerade.
    if w >= MIN_GESTURE && h <= (w * 0.1).max(4.0) && straight(pts) {
        let y = pts.iter().map(|p| p.1).sum::<f32>() / pts.len() as f32;
        return Some(Shape::Underline {
            x0: b[0],
            x1: b[2],
            y,
        });
    }
    // L: Ecke = weitester Punkt von der Verbindung Anfang–Ende; beide Schenkel
    // gerade, lang und achsenparallel, einer waagerecht, einer senkrecht.
    let (ci, _) = pts
        .iter()
        .enumerate()
        .map(|(i, &p)| (i, seg_dist(p, first, last)))
        .max_by(|a, b| a.1.total_cmp(&b.1))?;
    let corner = pts[ci];
    let (leg_a, leg_b) = (&pts[..=ci], &pts[ci..]);
    if dist(first, corner) >= MIN_LEG
        && dist(corner, last) >= MIN_LEG
        && straight(leg_a)
        && straight(leg_b)
        && let (Some(ha), Some(hb)) = (axis(first, corner), axis(corner, last))
        && ha != hb
    {
        return Some(Shape::Area(b));
    }
    None
}

impl SchreibApp {
    /// Prüft einen fertigen Strich auf eine PDF-Geste und führt sie aus.
    /// `true`: Der Strich war eine Geste und wird verworfen.
    pub(super) fn pdf_gesture(&mut self, page: usize, pts: &[(f32, f32)]) -> bool {
        if self
            .tab
            .doc
            .pages
            .get(page)
            .is_none_or(|p| p.background.pdf().is_none())
        {
            return false;
        }
        let Some(shape) = classify(pts) else {
            return false;
        };
        match shape {
            Shape::Area(rect) => self.copy_area(page, rect),
            Shape::Underline { x0, x1, y } => {
                let Some(chars) = self.pdf.page_chars(&self.tab.doc, page) else {
                    return false;
                };
                let Some(range) = text::chars_above_line(&chars, x0, x1, y) else {
                    return false;
                };
                self.mark_range(page, &chars, range)
            }
            Shape::Loop(poly) => {
                let Some(chars) = self.pdf.page_chars(&self.tab.doc, page) else {
                    return false;
                };
                let Some(range) = text::chars_in_polygon(&chars, &poly) else {
                    return false;
                };
                self.mark_range(page, &chars, range)
            }
        }
    }

    fn mark_range(
        &mut self,
        page: usize,
        chars: &[text::PageChar],
        range: std::ops::RangeInclusive<usize>,
    ) -> bool {
        let s = text::text_of(chars, range.clone());
        let rects = text::line_rects(chars, range);
        !rects.is_empty() && self.add_markup(page, MarkupKind::Highlight, &rects, &s)
    }

    /// Bereich im Hintergrund als Bild rendern; die Antwort kopiert
    /// [`Self::area_ready`] in die Zwischenablage.
    fn copy_area(&mut self, page: usize, rect: [f32; 4]) -> bool {
        let long = (rect[2] - rect[0]).max(rect[3] - rect[1]);
        let max_px = (long * 3.0).clamp(1.0, AREA_MAX_PX) as u32;
        match self
            .pdf
            .render_area(self.tab.doc.clone(), page, rect, max_px)
        {
            Ok(()) => {
                self.pdf_text.area_width_pt = Some(rect[2] - rect[0]);
                self.set_status("Bereich wird kopiert …", false);
                true
            }
            Err(e) => {
                self.set_status(format!("Bereich kopieren nicht möglich: {e}"), true);
                false
            }
        }
    }

    /// Gerendertes Bild eines Bereichs in die System-Zwischenablage.
    pub(crate) fn area_ready(&mut self, result: Result<ink_pdf::Thumbnail, String>) {
        let width_pt = self.pdf_text.area_width_pt.take();
        let img = match result {
            Ok(img) => img,
            Err(e) => {
                self.set_status(format!("Bereich konnte nicht kopiert werden: {e}"), true);
                return;
            }
        };
        let copied = arboard::Clipboard::new().and_then(|mut cb| {
            cb.set_image(arboard::ImageData {
                width: img.width as usize,
                height: img.height as usize,
                bytes: std::borrow::Cow::Borrowed(&img.rgba),
            })
        });
        match copied {
            Ok(()) => {
                self.clip_watch.last_own_copy = Some(std::time::Instant::now());
                let pt_per_px =
                    width_pt.map_or(super::insert::PT_PER_PX, |w| w / img.width.max(1) as f32);
                self.pdf_text.area = Some(AreaCopy {
                    width: img.width,
                    height: img.height,
                    pt_per_px,
                });
                self.set_status(
                    "Bereich als Bild kopiert – mit Strg+V einfügen, auch in einem anderen Dokument",
                    false,
                );
            }
            Err(e) => self.set_status(format!("Zwischenablage nicht verfügbar: {e}"), true),
        }
    }

    /// Natürliche Größe eines eingefügten Bildes: kopierte Bereiche behalten
    /// ihre Größe auf der Seite, andere Bilder wie bisher.
    pub(crate) fn paste_pt_per_px(&self, width: usize, height: usize) -> f32 {
        match self.pdf_text.area {
            Some(a) if a.width as usize == width && a.height as usize == height => a.pt_per_px,
            _ => super::insert::PT_PER_PX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: (f32, f32), b: (f32, f32), n: usize) -> Vec<(f32, f32)> {
        (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            })
            .collect()
    }

    fn circle(cx: f32, cy: f32, r: f32) -> Vec<(f32, f32)> {
        (0..=48)
            .map(|i| {
                let a = i as f32 / 48.0 * std::f32::consts::TAU;
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<(f32, f32)> {
        let mut v = line((x0, y0), (x1, y0), 10);
        v.extend(line((x1, y0), (x1, y1), 10));
        v.extend(line((x1, y1), (x0, y1), 10));
        v.extend(line((x0, y1), (x0, y0 + 2.0), 10));
        v
    }

    #[test]
    fn underline_and_loop() {
        // Leicht zittrige Linie unter Text.
        let mut u = line((50.0, 120.0), (180.0, 121.5), 30);
        for (i, p) in u.iter_mut().enumerate() {
            p.1 += if i % 2 == 0 { 0.8 } else { -0.8 };
        }
        match classify(&u) {
            Some(Shape::Underline { x0, x1, y }) => {
                assert!((x0 - 50.0).abs() < 0.1 && (x1 - 180.0).abs() < 0.1);
                assert!((y - 120.75).abs() < 1.0, "{y}");
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            classify(&circle(100.0, 100.0, 30.0)),
            Some(Shape::Loop(_))
        ));
        // Ovale Schleife um ein Wort.
        let oval: Vec<_> = circle(100.0, 100.0, 30.0)
            .into_iter()
            .map(|(x, y)| (x * 2.0 - 100.0, (y - 100.0) * 0.5 + 100.0))
            .collect();
        assert!(matches!(classify(&oval), Some(Shape::Loop(_))));
    }

    #[test]
    fn rectangle_and_l_copy_area() {
        assert_eq!(
            classify(&rect(40.0, 50.0, 240.0, 150.0)),
            Some(Shape::Area([40.0, 50.0, 240.0, 150.0]))
        );
        // L: senkrecht nach unten, dann waagerecht nach rechts.
        let mut l = line((40.0, 50.0), (41.0, 150.0), 20);
        l.extend(line((41.0, 150.0), (200.0, 151.0), 20));
        assert_eq!(classify(&l), Some(Shape::Area([40.0, 50.0, 200.0, 151.0])));
        // Umgekehrtes L (oben waagerecht, dann senkrecht).
        let mut l2 = line((200.0, 50.0), (40.0, 50.0), 20);
        l2.extend(line((40.0, 50.0), (40.0, 150.0), 20));
        assert!(matches!(classify(&l2), Some(Shape::Area(_))));
    }

    #[test]
    fn normal_writing_is_no_gesture() {
        // Kleines „o“, „l“, „L“ und ein Strich in Schriftgröße.
        assert_eq!(classify(&circle(100.0, 100.0, 4.0)), None);
        assert_eq!(classify(&line((10.0, 10.0), (11.0, 22.0), 8)), None);
        let mut small_l = line((10.0, 10.0), (10.0, 24.0), 8);
        small_l.extend(line((10.0, 24.0), (18.0, 24.0), 5));
        assert_eq!(classify(&small_l), None);
        assert_eq!(classify(&line((10.0, 10.0), (24.0, 10.0), 8)), None);
        // Schreibschrift-Wort: Auf und Ab über 120 pt, offen.
        let word: Vec<(f32, f32)> = (0..120)
            .map(|i| {
                let x = 20.0 + i as f32;
                (x, 100.0 + (i as f32 * 0.6).sin() * 7.0)
            })
            .collect();
        assert_eq!(classify(&word), None);
        // Flaches „mmmm“ in Schriftgröße unter einer Zeile.
        let flat: Vec<(f32, f32)> = (0..80)
            .map(|i| (20.0 + i as f32, 100.0 - (i as f32 * 0.9).sin().abs() * 4.0))
            .collect();
        assert_eq!(classify(&flat), None);
        // Schräge lange Linie (Pfeil o. Ä.) ist weder Unterstreichung noch L.
        assert_eq!(classify(&line((10.0, 10.0), (150.0, 90.0), 30)), None);
        // Zu wenige Punkte.
        assert_eq!(classify(&[(0.0, 0.0), (100.0, 0.0)]), None);
    }
}
