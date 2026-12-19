//! Anmerkungen der App als bearbeitbare PDF-Anmerkungen (Export-Modus
//! „bearbeitbar“): Handschrift → `/Ink`, Textmarker-Markierungen von PDF-Text →
//! `/Highlight`, Textfelder und Haftnotizen → `/FreeText`.
//!
//! Jede Anmerkung bekommt eine eigene Darstellung (`/AP`), damit sie in allen
//! Programmen genauso aussieht wie eingebrannt; die Angaben im Wörterbuch
//! (`/InkList`, `/QuadPoints`, `/Contents`, `/DA`) erlauben das Bearbeiten.
//! Was sich nicht verlustfrei als Anmerkung schreiben lässt (gestrichelte Linien,
//! Pfeilenden, gefüllte Formen, Abdeckband, Bilder), bleibt eingebrannt.

use crate::geom::PageGeom;
use crate::pdf_annots::{Annot, Appearance, PdfRect, pdf_rect};
use ink_core::annot::MarkupKind;
use ink_core::document::{Document, Item, TextItem};
use ink_core::geom::Point;
use ink_core::line_style::is_plain;
use ink_core::{PenKind, Rgba, Stroke};
use lopdf::{Dictionary, Object, StringFormat};
use std::fmt::Write as _;

/// Wird `item` im Modus „bearbeitbar“ als Anmerkung statt eingebrannt geschrieben?
pub(crate) fn is_editable(item: &Item) -> bool {
    match item {
        Item::Stroke(s) => !s.points.is_empty() && is_plain(&s.style) && s.style.fill.is_none(),
        Item::Text(t) => !t.tape && !text_lines(t).is_empty(),
        _ => false,
    }
}

/// Bearbeitbare Anmerkungen der exportierten Seiten (Reihenfolge wie `indices`).
pub(crate) fn editable(doc: &Document, indices: &[usize], geoms: &[PageGeom]) -> Vec<Vec<Annot>> {
    indices
        .iter()
        .zip(geoms)
        .map(|(&i, geom)| {
            let Some(page) = doc.pages.get(i) else {
                return Vec::new();
            };
            // Wie eingebrannt: Striche unter dem Text.
            let items: Vec<&Item> = page.visible_items().filter(|it| is_editable(it)).collect();
            let strokes = items.iter().filter_map(|it| match it {
                Item::Stroke(s) => Some(stroke_annot(s, geom)),
                _ => None,
            });
            let texts = items.iter().filter_map(|it| match it {
                Item::Text(t) => Some(text_annot(t, geom)),
                _ => None,
            });
            strokes.chain(texts).collect()
        })
        .collect()
}

fn name(n: &str) -> Object {
    Object::Name(n.as_bytes().to_vec())
}

fn real(v: f32) -> Object {
    Object::Real(f64::from((v * 1000.0).round() / 1000.0))
}

fn reals(v: &[f32]) -> Object {
    Object::Array(v.iter().copied().map(real).collect())
}

/// PDF-Textzeichenkette (UTF-16BE mit BOM, sobald Nicht-ASCII vorkommt).
fn text_string(s: &str) -> Object {
    if s.is_ascii() {
        Object::String(s.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut b = vec![0xFE, 0xFF];
        for u in s.encode_utf16() {
            b.extend_from_slice(&u.to_be_bytes());
        }
        Object::String(b, StringFormat::Hexadecimal)
    }
}

fn rgb(c: Rgba) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| f32::from(v) / 255.0)
}

/// Zahl für Inhaltsströme (kurz, ohne Exponent).
fn num(out: &mut String, v: f32) {
    let v = if v.is_finite() { v } else { 0.0 };
    let _ = write!(out, "{} ", (v * 1000.0).round() / 1000.0);
}

/// Grafikzustand mit Deckkraft (und Multiplizieren für Textmarker).
fn gs_resources(alpha: f32, multiply: bool) -> Dictionary {
    let mut gs = Dictionary::from_iter(vec![
        ("Type", name("ExtGState")),
        ("CA", real(alpha)),
        ("ca", real(alpha)),
    ]);
    if multiply {
        gs.set("BM", name("Multiply"));
    }
    Dictionary::from_iter(vec![(
        "ExtGState",
        Object::Dictionary(Dictionary::from_iter(vec![("G0", Object::Dictionary(gs))])),
    )])
}

fn base_dict(subtype: &str, rect: PdfRect, color: Rgba, contents: &str) -> Dictionary {
    let mut d = Dictionary::from_iter(vec![
        ("Subtype", name(subtype)),
        ("Rect", reals(&rect)),
        ("C", reals(&rgb(color))),
        ("F", Object::Integer(4)),
        ("CA", real(f32::from(color.a) / 255.0)),
        ("T", text_string("Schreibapp")),
    ]);
    if !contents.is_empty() {
        d.set("Contents", text_string(contents));
    }
    d
}

fn grow(r: PdfRect, m: f32) -> PdfRect {
    [r[0] - m, r[1] - m, r[2] + m, r[3] + m]
}

fn stroke_annot(s: &Stroke, geom: &PageGeom) -> Annot {
    let markup = s.extra.markup();
    let mut color = s.style.color;
    if s.style.pen == PenKind::Pencil {
        // Wie eingebrannt: Körnung als leichte Transparenz.
        color.a = color.a.min(220);
    }
    let highlighter = s.style.pen == PenKind::Highlighter;
    let contents = markup.map_or("", |m| m.text.as_str());
    // Markierter PDF-Text: echte Textmarker-Anmerkung über der Zeile.
    if let Some(m) = markup
        && m.kind == MarkupKind::Highlight
    {
        let b = s.bounds();
        let q = [
            geom.app_to_pdf(b.min.x, b.min.y),
            geom.app_to_pdf(b.max.x, b.min.y),
            geom.app_to_pdf(b.min.x, b.max.y),
            geom.app_to_pdf(b.max.x, b.max.y),
        ];
        let rect = pdf_rect(geom, b);
        let mut d = base_dict("Highlight", rect, color, contents);
        d.set(
            "QuadPoints",
            reals(&[
                q[0].0, q[0].1, q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1,
            ]),
        );
        let [r, g, bl] = rgb(color);
        let mut c = String::from("q /G0 gs ");
        for v in [r, g, bl] {
            num(&mut c, v);
        }
        c.push_str("rg ");
        for (i, (x, y)) in [q[0], q[1], q[3], q[2]].iter().enumerate() {
            num(&mut c, *x);
            num(&mut c, *y);
            c.push_str(if i == 0 { "m " } else { "l " });
        }
        c.push_str("h f Q");
        return Annot::Markup {
            dict: d,
            ap: Appearance {
                bbox: rect,
                content: c.into_bytes(),
                resources: gs_resources(f32::from(color.a) / 255.0, true),
            },
        };
    }
    // Sonst: Handschrift als Freihand-Anmerkung mit mittlerer Strichbreite.
    let pts: Vec<(f32, f32)> = s.points.iter().map(|p| geom.app_to_pdf(p.x, p.y)).collect();
    let n = s.points.len().max(1) as f32;
    let width = (s
        .points
        .iter()
        .map(|p| s.style.width_at(p.pressure))
        .sum::<f32>()
        / n)
        .max(0.1);
    let mut bb = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for &(x, y) in &pts {
        bb = [bb[0].min(x), bb[1].min(y), bb[2].max(x), bb[3].max(y)];
    }
    let rect = grow(bb, width * 0.5 + 1.0);
    let mut d = base_dict("Ink", rect, color, contents);
    let flat: Vec<f32> = pts.iter().flat_map(|&(x, y)| [x, y]).collect();
    d.set("InkList", Object::Array(vec![reals(&flat)]));
    d.set(
        "BS",
        Object::Dictionary(Dictionary::from_iter(vec![
            ("Type", name("Border")),
            ("W", real(width)),
            ("S", name("S")),
        ])),
    );
    let [r, g, b] = rgb(color);
    let mut c = String::from("q /G0 gs 1 J 1 j ");
    for v in [r, g, b] {
        num(&mut c, v);
    }
    c.push_str("RG ");
    num(&mut c, width);
    c.push_str("w ");
    for (i, (x, y)) in pts.iter().enumerate() {
        num(&mut c, *x);
        num(&mut c, *y);
        c.push_str(if i == 0 { "m " } else { "l " });
    }
    if pts.len() == 1 {
        // Einzelner Punkt: runde Kappe zeichnet einen Punkt.
        num(&mut c, pts[0].0);
        num(&mut c, pts[0].1);
        c.push_str("l ");
    }
    c.push_str("S Q");
    Annot::Markup {
        dict: d,
        ap: Appearance {
            bbox: rect,
            content: c.into_bytes(),
            resources: gs_resources(f32::from(color.a) / 255.0, highlighter),
        },
    }
}

fn text_lines(t: &TextItem) -> Vec<String> {
    let lines: Vec<String> = if t.lines.is_empty() {
        t.text.lines().map(str::to_owned).collect()
    } else {
        t.lines
            .iter()
            .map(|l| l.trim_end_matches(['\n', '\r']).to_owned())
            .collect()
    };
    if lines.iter().all(|l| l.trim().is_empty()) {
        Vec::new()
    } else {
        lines
    }
}

/// Zeichen in WinAnsi (Standardschrift Helvetica); Unbekanntes wird „?“.
fn win_ansi(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| match c as u32 {
            0x20..=0x7E | 0xA0..=0xFF => c as u32 as u8,
            0x20AC => 0x80,
            0x201E => 0x84,
            0x201C => 0x93,
            0x201D => 0x94,
            0x2013 => 0x96,
            0x2014 => 0x97,
            0x2018 => 0x91,
            0x2019 => 0x92,
            0x2026 => 0x85,
            _ => b'?',
        })
        .collect()
}

/// Literal-Zeichenkette für einen Inhaltsstrom.
fn literal(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![b'('];
    for &b in bytes {
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
    out
}

fn text_annot(t: &TextItem, geom: &PageGeom) -> Annot {
    let rect = grow(pdf_rect(geom, t.bounds()), 1.0);
    let lines = text_lines(t);
    let contents = lines.join("\n");
    let mut d = base_dict("FreeText", rect, t.color, &contents);
    d.remove(b"CA");
    let [r, g, b] = rgb(t.color);
    let mut da = String::from("/Helv ");
    num(&mut da, t.font_size);
    da.push_str("Tf ");
    for v in [r, g, b] {
        num(&mut da, v);
    }
    da.push_str("rg");
    d.set("DA", Object::String(da.into_bytes(), StringFormat::Literal));
    d.set("Border", reals(&[0.0, 0.0, 0.0]));
    let mut c: Vec<u8> = Vec::new();
    let mut s = String::new();
    if let Some(fill) = t.fill {
        let [fr, fg, fb] = rgb(fill);
        d.set("IC", reals(&[fr, fg, fb]));
        s.push_str("q ");
        for v in [fr, fg, fb] {
            num(&mut s, v);
        }
        s.push_str("rg ");
        for (i, p) in t.fill_corners().iter().enumerate() {
            let (x, y) = geom.app_to_pdf(p.x, p.y);
            num(&mut s, x);
            num(&mut s, y);
            s.push_str(if i == 0 { "m " } else { "l " });
        }
        s.push_str("h f Q ");
    }
    c.extend_from_slice(s.as_bytes());
    let to_pdf = |x: f32, y: f32| {
        let q = t.placement.apply(Point::new(x, y));
        geom.app_to_pdf(q.x, q.y)
    };
    let lh = t.line_height();
    for (i, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        // Grundlinie wie im eingebrannten Export.
        let base = i as f32 * lh + t.font_size * 0.8 + (lh - t.font_size) * 0.5;
        let o = to_pdf(0.0, base);
        let ex = to_pdf(1.0, base);
        let up = to_pdf(0.0, base - 1.0);
        let mut s = String::from("BT /Helv ");
        num(&mut s, t.font_size);
        s.push_str("Tf ");
        for v in [r, g, b] {
            num(&mut s, v);
        }
        s.push_str("rg ");
        for v in [ex.0 - o.0, ex.1 - o.1, up.0 - o.0, up.1 - o.1, o.0, o.1] {
            num(&mut s, v);
        }
        s.push_str("Tm ");
        c.extend_from_slice(s.as_bytes());
        c.extend_from_slice(&literal(&win_ansi(line)));
        c.extend_from_slice(b" Tj ET ");
    }
    let font = Dictionary::from_iter(vec![
        ("Type", name("Font")),
        ("Subtype", name("Type1")),
        ("BaseFont", name("Helvetica")),
        ("Encoding", name("WinAnsiEncoding")),
    ]);
    let resources = Dictionary::from_iter(vec![(
        "Font",
        Object::Dictionary(Dictionary::from_iter(vec![(
            "Helv",
            Object::Dictionary(font),
        )])),
    )]);
    Annot::Markup {
        dict: d,
        ap: Appearance {
            bbox: rect,
            content: c,
            resources,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_ansi_keeps_umlauts_and_escapes() {
        assert_eq!(win_ansi("Grüße €"), b"Gr\xFC\xDFe \x80".to_vec());
        assert_eq!(literal(b"a(b)\\"), b"(a\\(b\\)\\\\)".to_vec());
    }

    #[test]
    fn only_plain_strokes_and_text_become_annotations() {
        let mut s = Stroke::new(ink_core::StrokeStyle::default());
        assert!(!is_editable(&Item::Stroke(s.clone())), "leerer Strich");
        s.points.push(ink_core::StrokePoint {
            x: 1.0,
            y: 1.0,
            pressure: 0.5,
            tilt_x: 0,
            tilt_y: 0,
            t_ms: 0,
        });
        assert!(is_editable(&Item::Stroke(s.clone())));
        s.style.dash = ink_core::line_style::LineDash::Dashed;
        assert!(
            !is_editable(&Item::Stroke(s)),
            "gestrichelt bleibt eingebrannt"
        );
        let t = TextItem::new(
            "Hallo".into(),
            Vec::new(),
            12.0,
            Rgba::BLACK,
            100.0,
            Point::ZERO,
        );
        assert!(is_editable(&Item::Text(t)));
        let tape = TextItem::tape_over(
            ink_core::geom::Rect::new(Point::ZERO, Point::new(10.0, 10.0)),
            Rgba::BLACK,
        );
        assert!(!is_editable(&Item::Text(tape)));
    }
}
