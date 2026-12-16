//! Text einer PDF-Seite mit Zeichenboxen und die reine Auswahl-Logik darauf
//! (Textauswahl mit dem Stift, Gesten „Unterstreichen“/„Einkreisen“).
//!
//! Zeichen stehen in Lesereihenfolge (so wie pdfium sie liefert). Von pdfium
//! eingefügte Zeichen (Leerzeichen, Zeilenumbrüche) haben oft keine Box; sie
//! zählen für den Text, aber nicht für die Geometrie.

/// Ein Zeichen mit seiner Box in Seitenpunkten der App (`x0, y0, x1, y1`,
/// oben links, y nach unten, Drehung angewendet).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageChar {
    pub ch: char,
    pub rect: [f32; 4],
}

impl PageChar {
    /// Hat das Zeichen eine sichtbare Box?
    #[must_use]
    pub fn has_box(&self) -> bool {
        self.rect[2] - self.rect[0] > 0.01 && self.rect[3] - self.rect[1] > 0.01
    }

    fn center(&self) -> (f32, f32) {
        (
            (self.rect[0] + self.rect[2]) * 0.5,
            (self.rect[1] + self.rect[3]) * 0.5,
        )
    }

    /// Abstand des Punkts zur Box (0 innerhalb).
    fn distance(&self, x: f32, y: f32) -> f32 {
        let dx = (self.rect[0] - x).max(x - self.rect[2]).max(0.0);
        let dy = (self.rect[1] - y).max(y - self.rect[3]).max(0.0);
        dx.hypot(dy)
    }
}

/// Zeichen mit Box, das dem Punkt am nächsten liegt (höchstens `max_dist`
/// entfernt). Bei Gleichstand gewinnt die Zeile, in deren Höhe der Punkt liegt.
#[must_use]
pub fn char_at(chars: &[PageChar], x: f32, y: f32, max_dist: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, c) in chars.iter().enumerate() {
        if !c.has_box() {
            continue;
        }
        // Senkrechter Abstand zählt doppelt: lieber das Wortende derselben
        // Zeile als den Buchstaben darüber.
        let dx = (c.rect[0] - x).max(x - c.rect[2]).max(0.0);
        let dy = (c.rect[1] - y).max(y - c.rect[3]).max(0.0);
        let d = dx.hypot(dy * 2.0);
        if c.distance(x, y) <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// Auswahl von Zeichen `a` bis `b` (beide eingeschlossen, egal in welcher Reihenfolge).
#[must_use]
pub fn ordered(a: usize, b: usize) -> std::ops::RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}

/// Text der Auswahl. Zeilenumbrüche (`\r\n`) werden zu `\n`, eine Silbentrennung
/// am Zeilenende („Trenn-\nung“) wird zusammengezogen; Leerraum an den Rändern entfällt.
#[must_use]
pub fn text_of(chars: &[PageChar], range: std::ops::RangeInclusive<usize>) -> String {
    let mut s = String::new();
    for c in chars.get(range).unwrap_or(&[]) {
        match c.ch {
            '\r' => {}
            '\u{2}' => {} // weicher Trennstrich (pdfium)
            c => s.push(c),
        }
    }
    let s = s.replace("-\n", "");
    s.trim().to_owned()
}

/// Gehören zwei Boxen zur selben Zeile? Mindestens die Hälfte der kleineren
/// Höhe überlappt senkrecht.
fn same_line(a: [f32; 4], b: [f32; 4]) -> bool {
    let overlap = a[3].min(b[3]) - a[1].max(b[1]);
    let h = (a[3] - a[1]).min(b[3] - b[1]).max(0.01);
    overlap >= h * 0.5
}

/// Rechtecke je Zeile für die Auswahl (zum Hervorheben und Markieren).
/// Zeichen ohne Box werden übersprungen; ein Sprung zurück nach links oder
/// in eine andere Höhe beginnt eine neue Zeile.
#[must_use]
pub fn line_rects(chars: &[PageChar], range: std::ops::RangeInclusive<usize>) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    let mut cur: Option<[f32; 4]> = None;
    for c in chars.get(range).unwrap_or(&[]) {
        if !c.has_box() || (c.ch.is_whitespace() && c.ch != ' ') {
            continue;
        }
        let r = c.rect;
        match &mut cur {
            Some(l) if same_line(*l, r) && r[0] >= l[0] - 1.0 => {
                l[0] = l[0].min(r[0]);
                l[1] = l[1].min(r[1]);
                l[2] = l[2].max(r[2]);
                l[3] = l[3].max(r[3]);
            }
            _ => {
                if let Some(l) = cur.take() {
                    out.push(l);
                }
                cur = Some(r);
            }
        }
    }
    out.extend(cur);
    // Leerzeichen am Zeilenrand tragen nichts bei, sind aber in der Box enthalten –
    // unschädlich. Sehr flache Zeilen (nur Leerzeichen ohne Höhe) entfallen.
    out.retain(|r| r[3] - r[1] > 0.5 && r[2] - r[0] > 0.5);
    out
}

/// Zeichen unter einer (ungefähr waagerechten) Unterstreichung von `x0` bis
/// `x1` auf Höhe `y`: Zeichen, deren Unterkante knapp über der Linie liegt
/// (höchstens eine halbe Zeilenhöhe darüber bzw. ein Viertel darunter) und
/// deren Mitte zwischen `x0` und `x1` liegt. Liefert ersten bis letzten Treffer.
#[must_use]
pub fn chars_above_line(
    chars: &[PageChar],
    x0: f32,
    x1: f32,
    y: f32,
) -> Option<std::ops::RangeInclusive<usize>> {
    let (x0, x1) = (x0.min(x1), x0.max(x1));
    let mut first = None;
    let mut last = None;
    for (i, c) in chars.iter().enumerate() {
        if !c.has_box() || c.ch.is_whitespace() {
            continue;
        }
        let h = c.rect[3] - c.rect[1];
        let (cx, cy) = c.center();
        let below = y - c.rect[3];
        if cx >= x0 && cx <= x1 && cy < y && below <= h * 0.6 && below >= -h * 0.45 {
            first.get_or_insert(i);
            last = Some(i);
        }
    }
    Some(first?..=last?)
}

/// Zeichen, deren Mitte im Polygon `poly` liegt (Einkreisen); erster bis letzter Treffer.
#[must_use]
pub fn chars_in_polygon(
    chars: &[PageChar],
    poly: &[(f32, f32)],
) -> Option<std::ops::RangeInclusive<usize>> {
    if poly.len() < 3 {
        return None;
    }
    let mut first = None;
    let mut last = None;
    for (i, c) in chars.iter().enumerate() {
        if !c.has_box() || c.ch.is_whitespace() {
            continue;
        }
        let (cx, cy) = c.center();
        if point_in_polygon(cx, cy, poly) {
            first.get_or_insert(i);
            last = Some(i);
        }
    }
    Some(first?..=last?)
}

fn point_in_polygon(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Zwei Zeilen „Hallo Welt“ / „zweite“: 10 pt breite Zeichen, 12 pt hoch,
    /// dazwischen ein Zeilenumbruch ohne Box (wie pdfium).
    fn sample() -> Vec<PageChar> {
        let mut v = Vec::new();
        let mut x = 50.0;
        for ch in "Hallo Welt".chars() {
            v.push(PageChar {
                ch,
                rect: [x, 100.0, x + 10.0, 112.0],
            });
            x += 10.0;
        }
        v.push(PageChar {
            ch: '\r',
            rect: [0.0; 4],
        });
        v.push(PageChar {
            ch: '\n',
            rect: [0.0; 4],
        });
        x = 50.0;
        for ch in "zweite".chars() {
            v.push(PageChar {
                ch,
                rect: [x, 116.0, x + 10.0, 128.0],
            });
            x += 10.0;
        }
        v
    }

    #[test]
    fn hit_and_select_across_lines() {
        let c = sample();
        // „W“ (Index 6) bei x 110..120.
        assert_eq!(char_at(&c, 115.0, 106.0, 4.0), Some(6));
        // Neben der Zeile rechts: nächstes Zeichen derselben Zeile.
        assert_eq!(char_at(&c, 160.0, 106.0, 20.0), Some(9));
        // Weit weg: nichts.
        assert_eq!(char_at(&c, 400.0, 400.0, 20.0), None);
        // Rückwärts gezogen von „i“ (2. Zeile) bis „W“.
        let i_idx = c.iter().position(|p| p.ch == 'i').unwrap();
        let r = ordered(i_idx, 6);
        assert_eq!(text_of(&c, r.clone()), "Welt\nzwei");
        let rects = line_rects(&c, r);
        assert_eq!(
            rects,
            vec![[110.0, 100.0, 150.0, 112.0], [50.0, 116.0, 90.0, 128.0]]
        );
    }

    #[test]
    fn single_word_and_hyphenation() {
        let c = sample();
        assert_eq!(text_of(&c, 0..=4), "Hallo");
        assert_eq!(line_rects(&c, 0..=4), vec![[50.0, 100.0, 100.0, 112.0]]);
        let hy = vec![
            PageChar {
                ch: 'T',
                rect: [0.0, 0.0, 5.0, 10.0],
            },
            PageChar {
                ch: '-',
                rect: [5.0, 0.0, 8.0, 10.0],
            },
            PageChar {
                ch: '\r',
                rect: [0.0; 4],
            },
            PageChar {
                ch: '\n',
                rect: [0.0; 4],
            },
            PageChar {
                ch: 'n',
                rect: [0.0, 12.0, 5.0, 22.0],
            },
        ];
        assert_eq!(text_of(&hy, 0..=4), "Tn");
        // Ungültiger Bereich: leer statt Absturz.
        assert_eq!(text_of(&hy, 3..=99), "");
        assert!(line_rects(&hy, 7..=9).is_empty());
    }

    #[test]
    fn underline_finds_text_above() {
        let c = sample();
        // Linie knapp unter „Welt“.
        let r = chars_above_line(&c, 108.0, 152.0, 114.0).unwrap();
        assert_eq!(text_of(&c, r), "Welt");
        // Linie mitten durch die Zeile ist keine Unterstreichung dieser Zeile.
        assert!(chars_above_line(&c, 50.0, 150.0, 104.0).is_none());
        // Linie weit unter dem Text: nichts.
        assert!(chars_above_line(&c, 50.0, 150.0, 160.0).is_none());
    }

    #[test]
    fn circle_finds_enclosed_text() {
        let c = sample();
        let poly = [(45.0, 95.0), (105.0, 95.0), (105.0, 115.0), (45.0, 115.0)];
        let r = chars_in_polygon(&c, &poly).unwrap();
        assert_eq!(text_of(&c, r), "Hallo");
        assert!(chars_in_polygon(&c, &[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]).is_none());
    }
}
