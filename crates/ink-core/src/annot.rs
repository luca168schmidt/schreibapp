//! Anmerkungen zu PDF-Text: Markieren, Unterstreichen, Durchstreichen und
//! wellig Unterstreichen sowie die Annotationsliste (Seitenleiste, Export).
//!
//! Markierungen sind gewöhnliche Striche (Textmarker bzw. Kugelschreiber), je
//! Textzeile einer, alle einer Markierung in einer Gruppe. Der markierte Text
//! und die Art stehen als optionale Zusatzangabe (`ItemExtra::markup`) an jedem
//! dieser Striche. So radieren, verschieben, exportieren und rendern sie sich
//! wie jeder andere Strich, und ältere Programme zeigen sie einfach als Striche.

use crate::color::Rgba;
use crate::document::ItemExtra;
use crate::id::ItemId;
use crate::stroke::{PenKind, Stroke, StrokePoint, StrokeStyle};
use serde::{Deserialize, Serialize};

/// Art einer Text-Markierung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkupKind {
    Underline,
    Strikeout,
    Squiggly,
    /// Textmarker über dem Text. Unbekannte Arten (neuere Versionen) gelten als Markierung.
    #[default]
    #[serde(other)]
    Highlight,
}

impl MarkupKind {
    pub const ALL: [Self; 4] = [
        Self::Highlight,
        Self::Underline,
        Self::Strikeout,
        Self::Squiggly,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Highlight => "Markiert",
            Self::Underline => "Unterstrichen",
            Self::Strikeout => "Durchgestrichen",
            Self::Squiggly => "Wellig unterstrichen",
        }
    }

    /// Befehl in Menüs („Markieren“ …).
    #[must_use]
    pub const fn verb(self) -> &'static str {
        match self {
            Self::Highlight => "Markieren",
            Self::Underline => "Unterstreichen",
            Self::Strikeout => "Durchstreichen",
            Self::Squiggly => "Wellig unterstreichen",
        }
    }
}

/// Markierter PDF-Text an einem Strich.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextMarkup {
    #[serde(default)]
    pub kind: MarkupKind,
    /// Der markierte Text (wie er im PDF steht).
    #[serde(default)]
    pub text: String,
}

/// Striche für eine Markierung über die Zeilenrechtecke `rects`
/// (`x0, y0, x1, y1` in Seitenpunkten). Alle Striche bekommen dieselbe neue
/// Gruppe und den Text als Zusatzangabe. Leere Rechtecke werden übersprungen.
#[must_use]
pub fn markup_strokes(
    kind: MarkupKind,
    rects: &[[f32; 4]],
    color: Rgba,
    text: &str,
) -> Vec<Stroke> {
    let group = ItemId::new();
    let mut extra = ItemExtra::new(Some(group), None);
    extra.set_markup(Some(TextMarkup {
        kind,
        text: text.to_owned(),
    }));
    rects
        .iter()
        .filter(|r| r[2] - r[0] > 0.1 && r[3] - r[1] > 0.1)
        .map(|r| {
            let mut s = line_stroke(kind, *r, color);
            s.extra = extra.clone();
            s
        })
        .collect()
}

fn line_stroke(kind: MarkupKind, r: [f32; 4], color: Rgba) -> Stroke {
    let [x0, y0, x1, y1] = r;
    let h = y1 - y0;
    let line_w = (h * 0.07).clamp(0.6, 2.5);
    let (pen, width, color) = match kind {
        MarkupKind::Highlight => {
            // Textmarker deckt die Zeile, Farbe halbtransparent.
            let a = if color.a == 255 { 0x70 } else { color.a };
            (PenKind::Highlighter, h, Rgba { a, ..color })
        }
        _ => (PenKind::Ballpoint, line_w, color),
    };
    let mut s = Stroke::new(StrokeStyle {
        pen,
        color,
        width,
        pressure_sensitivity: 0.0,
    });
    let mut push = |x: f32, y: f32| {
        s.push(StrokePoint::new(x, y, 1.0), 0.0);
    };
    match kind {
        MarkupKind::Highlight => {
            // Runde Enden ragen um die halbe Breite hinaus: Linie entsprechend kürzen.
            let inset = (h * 0.5).min((x1 - x0) * 0.5 - 0.05).max(0.0);
            let y = (y0 + y1) * 0.5;
            push(x0 + inset, y);
            push(x1 - inset, y);
        }
        MarkupKind::Underline => {
            let y = y1 - line_w * 0.5;
            push(x0, y);
            push(x1, y);
        }
        MarkupKind::Strikeout => {
            let y = (y0 + y1) * 0.5;
            push(x0, y);
            push(x1, y);
        }
        MarkupKind::Squiggly => {
            let amp = (h * 0.06).clamp(0.8, 3.0);
            let step = amp * 2.0;
            let base = y1 - amp;
            let mut x = x0;
            let mut up = true;
            push(x, base);
            while x + step < x1 {
                x += step;
                push(x, if up { base - amp } else { base + amp });
                up = !up;
            }
            push(x1, base);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Item;

    #[test]
    fn markup_strokes_follow_lines() {
        let r = [10.0, 100.0, 200.0, 112.0];
        let h = markup_strokes(MarkupKind::Highlight, &[r], Rgba::rgb(255, 255, 0), "x");
        assert_eq!(h.len(), 1);
        let s = &h[0];
        assert_eq!(s.style.pen, PenKind::Highlighter);
        assert!(s.style.color.a < 255, "Textmarker halbtransparent");
        // Strich deckt genau die Zeile (runde Enden eingerechnet).
        let b = s.bounds();
        assert!(
            (b.min.x - 10.0).abs() < 0.01 && (b.max.x - 200.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(
            (b.min.y - 100.0).abs() < 0.01 && (b.max.y - 112.0).abs() < 0.01,
            "{b:?}"
        );

        let u = &markup_strokes(MarkupKind::Underline, &[r], Rgba::BLACK, "x")[0];
        assert!(u.points.iter().all(|p| p.y > 110.0 && p.y <= 112.0));
        let st = &markup_strokes(MarkupKind::Strikeout, &[r], Rgba::BLACK, "x")[0];
        assert!(st.points.iter().all(|p| (p.y - 106.0).abs() < 0.01));
        let w = &markup_strokes(MarkupKind::Squiggly, &[r], Rgba::BLACK, "x")[0];
        assert!(w.points.len() > 10, "Welle hat viele Punkte");
        let ys: Vec<f32> = w.points.iter().map(|p| p.y).collect();
        assert!(ys.iter().any(|&y| y < 111.0) && ys.iter().all(|&y| y <= 112.01));
        // Leere Rechtecke ergeben nichts.
        assert!(
            markup_strokes(
                MarkupKind::Underline,
                &[[5.0, 5.0, 5.0, 9.0]],
                Rgba::BLACK,
                ""
            )
            .is_empty()
        );
    }

    #[test]
    fn markup_strokes_share_group_and_text() {
        let v = markup_strokes(
            MarkupKind::Strikeout,
            &[[0.0, 0.0, 10.0, 10.0], [0.0, 12.0, 10.0, 22.0]],
            Rgba::BLACK,
            "zwei Zeilen",
        );
        assert_eq!(v.len(), 2);
        assert!(v[0].extra.group().is_some());
        assert_eq!(v[0].extra.group(), v[1].extra.group());
        assert_eq!(
            v[1].extra.markup().map(|m| m.text.as_str()),
            Some("zwei Zeilen")
        );
        assert_eq!(
            v[1].extra.markup().map(|m| m.kind),
            Some(MarkupKind::Strikeout)
        );
    }

    #[test]
    fn markup_survives_serialization_and_old_items_load() {
        let s = markup_strokes(
            MarkupKind::Squiggly,
            &[[0.0, 0.0, 30.0, 10.0]],
            Rgba::BLACK,
            "Wort",
        )
        .remove(0);
        let item = Item::Stroke(s);
        let bytes = rmp_serde::to_vec_named(&item).unwrap();
        let back: Item = rmp_serde::from_slice(&bytes).unwrap();
        assert_eq!(item, back);
        // Strich ohne Zusatzangaben (wie in alten Dateien): keine Markierung.
        let plain = Item::Stroke(Stroke::new(StrokeStyle::default()));
        let bytes = rmp_serde::to_vec_named(&plain).unwrap();
        let back: Item = rmp_serde::from_slice(&bytes).unwrap();
        assert!(back.extra().markup().is_none());
        // Unbekannte Art aus einer neueren Version: gilt als Markierung.
        let m: TextMarkup = serde_json::from_str(r#"{"kind":"zukunft","text":"t"}"#).unwrap();
        assert_eq!(m.kind, MarkupKind::Highlight);
    }
}
