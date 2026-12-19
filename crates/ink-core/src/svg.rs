//! Export einer Seite oder einer Auswahl als SVG.
//!
//! Gleiche Geometrie wie der PDF-Export: Striche als gefüllte Umrisse
//! (`styled_compact_shapes`, Nonzero-Regel, ein Pfad je Strich), Füllungen als
//! eigener Pfad darunter, Papiermuster als Linien/Punkte, Bilder eingebettet
//! (Base64, Zuschnitt über eine verschachtelte `viewBox`), Textfelder als
//! `<text>`-Zeilen. Eine PDF-Seite selbst kann nicht als Vektor übernommen
//! werden; der Aufrufer übergibt sie als gerendertes PNG.

use crate::asset::AssetKind;
use crate::color::Rgba;
use crate::document::{Document, ImageItem, Item, Page, TextItem};
use crate::geom::{Affine, Point, Rect};
use crate::outline::{Shape, circle_beziers, styled_compact_shapes};
use crate::paper::{PaperKind, PaperMark};
use crate::stroke::{PenKind, Stroke};
use std::fmt::Write as _;

/// Erlaubte Abweichung des Umrisses vom Strich in Punkt (wie im PDF-Export).
const OUTLINE_TOLERANCE: f32 = 0.1;
/// Rand um eine exportierte Auswahl in Punkt.
const SELECTION_MARGIN: f32 = 6.0;

/// Ganze Seite: Papier (oder `pdf_png` als Hintergrund), Muster und alle
/// sichtbaren Elemente.
#[must_use]
pub fn page_svg(doc: &Document, page: &Page, pdf_png: Option<&[u8]>) -> String {
    let (w, h) = page.size.dimensions();
    let mut out = header(Rect::new(Point::ZERO, Point::new(w, h)));
    let tpl = page.background.template();
    if let Some(png) = pdf_png {
        let _ = writeln!(
            out,
            r#"<image x="0" y="0" width="{}" height="{}" preserveAspectRatio="none" xlink:href="data:image/png;base64,{}"/>"#,
            n(w),
            n(h),
            base64(png)
        );
    } else {
        let _ = writeln!(
            out,
            r#"<rect x="0" y="0" width="{}" height="{}"{}/>"#,
            n(w),
            n(h),
            paint("fill", tpl.paper_color)
        );
        if tpl.kind != PaperKind::Blank {
            let full = Rect::new(Point::ZERO, Point::new(w, h));
            write_marks(&mut out, &tpl.marks(w, h, full, 0.0));
        }
    }
    let items: Vec<&Item> = page.visible_items().collect();
    write_items(&mut out, doc, &items);
    out.push_str("</svg>\n");
    out
}

/// Nur die Elemente `items` auf transparentem Grund, zugeschnitten auf ihre
/// Ausdehnung (plus kleinem Rand). `None`, wenn nichts Sichtbares dabei ist.
#[must_use]
pub fn items_svg(doc: &Document, items: &[Item]) -> Option<String> {
    let mut bounds = Rect::EMPTY;
    for b in items.iter().map(Item::bounds).filter(|b| !b.is_empty()) {
        bounds.include_point(b.min);
        bounds.include_point(b.max);
    }
    if bounds.is_empty() {
        return None;
    }
    let view = bounds.expand(SELECTION_MARGIN);
    let mut out = header(view);
    let refs: Vec<&Item> = items.iter().collect();
    write_items(&mut out, doc, &refs);
    out.push_str("</svg>\n");
    Some(out)
}

fn header(view: Rect) -> String {
    let (w, h) = (view.max.x - view.min.x, view.max.y - view.min.y);
    // Breite/Höhe in Punkt, damit Programme die echte Größe kennen.
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         version=\"1.1\" width=\"{}pt\" height=\"{}pt\" viewBox=\"{} {} {} {}\">\n",
        n(w),
        n(h),
        n(view.min.x),
        n(view.min.y),
        n(w),
        n(h)
    )
}

/// Reihenfolge wie in App und PDF: Bilder, dann Striche, dann Text.
fn write_items(out: &mut String, doc: &Document, items: &[&Item]) {
    for it in items {
        if let Item::Image(img) = it {
            write_image(out, doc, img);
        }
    }
    for it in items {
        if let Item::Stroke(s) = it {
            write_stroke(out, s);
        }
    }
    for it in items {
        if let Item::Text(t) = it {
            write_text(out, t);
        }
    }
}

/// Zahl mit höchstens zwei Nachkommastellen, ohne überflüssige Nullen.
fn n(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{:.2}", (v * 100.0).round() / 100.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_owned()
    } else {
        s.to_owned()
    }
}

fn hex(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
}

/// ` fill="#rrggbb"` (plus Deckkraft, wenn nicht deckend).
fn paint(attr: &str, c: Rgba) -> String {
    let mut s = format!(r#" {attr}="{}""#, hex(c));
    if c.a < 255 {
        let _ = write!(s, r#" {attr}-opacity="{}""#, n(f32::from(c.a) / 255.0));
    }
    s
}

fn matrix(m: &Affine) -> String {
    format!(
        "matrix({} {} {} {} {} {})",
        n(m.a),
        n(m.b),
        n(m.c),
        n(m.d),
        n(m.tx),
        n(m.ty)
    )
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Steuerzeichen sind in XML 1.0 nicht erlaubt.
            c if (c as u32) < 0x20 && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let v = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[((v >> (18 - 6 * i)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn polygon_d(d: &mut String, poly: &[Point]) {
    let Some((first, rest)) = poly.split_first() else {
        return;
    };
    let _ = write!(d, "M{} {}", n(first.x), n(first.y));
    for q in rest {
        let _ = write!(d, "L{} {}", n(q.x), n(q.y));
    }
    d.push('Z');
}

fn circle_d(d: &mut String, c: Point, r: f32) {
    // Gleiche Umlaufrichtung wie die Vierecke (wichtig für die Nonzero-Regel).
    let (start, segs) = circle_beziers(c, r);
    let _ = write!(d, "M{} {}", n(start.x), n(start.y));
    for [c1, c2, e] in segs {
        let _ = write!(
            d,
            "C{} {} {} {} {} {}",
            n(c1.x),
            n(c1.y),
            n(c2.x),
            n(c2.y),
            n(e.x),
            n(e.y)
        );
    }
    d.push('Z');
}

fn signed_area(q: &[Point]) -> f32 {
    let k = q.len();
    (0..k)
        .map(|i| q[i].x * q[(i + 1) % k].y - q[(i + 1) % k].x * q[i].y)
        .sum()
}

fn write_stroke(out: &mut String, s: &Stroke) {
    if s.points.is_empty() {
        return;
    }
    let blend = if s.style.pen == PenKind::Highlighter {
        r#" style="mix-blend-mode:multiply""#
    } else {
        ""
    };
    if let Some(f) = &s.style.fill {
        let g = crate::fill::geometry(&s.points, f, s.style.width);
        if !g.is_empty() {
            let mut d = String::new();
            if !g.polygon.is_empty() {
                polygon_d(&mut d, &g.polygon);
            }
            for q in &g.quads {
                let mut q = *q;
                if signed_area(&q) < 0.0 {
                    q.reverse();
                }
                polygon_d(&mut d, &q);
            }
            let _ = writeln!(out, r#"<path d="{d}"{}{blend}/>"#, paint("fill", f.color));
        }
    }
    let c = s.style.color;
    let fill = match s.style.pen {
        // Bleistift: Körnung als leichte Transparenz angenähert (wie im PDF).
        PenKind::Pencil => Rgba { a: 220, ..c },
        _ => c,
    };
    let mut d = String::new();
    for shape in styled_compact_shapes(s, OUTLINE_TOLERANCE) {
        match shape {
            Shape::Disc { center, radius } => circle_d(&mut d, center, radius),
            Shape::Quad(q) => polygon_d(&mut d, &q),
        }
    }
    if !d.is_empty() {
        let _ = writeln!(out, r#"<path d="{d}"{}{blend}/>"#, paint("fill", fill));
    }
}

/// Linien gleicher Farbe/Stärke und Punkte gleicher Farbe in je einem Pfad.
fn write_marks(out: &mut String, marks: &[PaperMark]) {
    let mut groups: Vec<(Rgba, Option<u32>, String)> = Vec::new();
    for m in marks {
        let key = match *m {
            PaperMark::Line { width, color, .. } => (color, Some(width.to_bits())),
            PaperMark::Dot { color, .. } => (color, None),
        };
        let idx = if let Some(i) = groups.iter().position(|g| g.0 == key.0 && g.1 == key.1) {
            i
        } else {
            groups.push((key.0, key.1, String::new()));
            groups.len() - 1
        };
        let d = &mut groups[idx].2;
        match *m {
            PaperMark::Line { a, b, .. } => {
                let _ = write!(d, "M{} {}L{} {}", n(a.x), n(a.y), n(b.x), n(b.y));
            }
            PaperMark::Dot { c, r, .. } => circle_d(d, c, r),
        }
    }
    for (c, width, d) in groups {
        match width {
            Some(bits) => {
                let _ = writeln!(
                    out,
                    r#"<path d="{d}" fill="none"{} stroke-width="{}"/>"#,
                    paint("stroke", c),
                    n(f32::from_bits(bits))
                );
            }
            None => {
                let _ = writeln!(out, r#"<path d="{d}"{}/>"#, paint("fill", c));
            }
        }
    }
}

fn write_image(out: &mut String, doc: &Document, img: &ImageItem) {
    let Some(asset) = doc.assets.get(&img.asset) else {
        return;
    };
    let mime = match asset.kind {
        AssetKind::Png => "image/png",
        AssetKind::Jpeg => "image/jpeg",
        AssetKind::Pdf => return,
    };
    let [u0, v0, u1, v1] = img.crop;
    let (du, dv) = ((u1 - u0).max(1e-4), (v1 - v0).max(1e-4));
    // Das Einheitsquadrat (= sichtbarer Ausschnitt) wird über `placement` auf
    // die Seite gelegt; die innere viewBox wählt den Ausschnitt des Bildes.
    let _ = writeln!(
        out,
        r#"<g transform="{}"><svg x="0" y="0" width="1" height="1" viewBox="{} {} {} {}" preserveAspectRatio="none" overflow="hidden"><image x="0" y="0" width="1" height="1" preserveAspectRatio="none" xlink:href="data:{mime};base64,{}"/></svg></g>"#,
        matrix(&img.placement),
        u0,
        v0,
        du,
        dv,
        base64(&asset.data)
    );
}

fn write_text(out: &mut String, t: &TextItem) {
    let _ = writeln!(out, r#"<g transform="{}">"#, matrix(&t.placement));
    if let Some(fill) = t.fill {
        let mut d = String::new();
        polygon_d(&mut d, &t.fill_corners());
        let _ = writeln!(out, r#"<path d="{d}"{}/>"#, paint("fill", fill));
    }
    let lh = t.line_height();
    let lines: Vec<&str> = if t.lines.is_empty() {
        t.text.lines().collect()
    } else {
        t.lines.iter().map(String::as_str).collect()
    };
    for (i, line) in lines.iter().enumerate() {
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            continue;
        }
        // Grundlinie wie im PDF-Export.
        let base = i as f32 * lh + t.font_size * 0.8 + (lh - t.font_size) * 0.5;
        let _ = writeln!(
            out,
            r#"<text x="0" y="{}" font-family="Ubuntu, 'Segoe UI', sans-serif" font-weight="300" font-size="{}"{} xml:space="preserve">{}</text>"#,
            n(base),
            n(t.font_size),
            paint("fill", t.color),
            xml_escape(line)
        );
    }
    out.push_str("</g>\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::Asset;
    use crate::document::PageSize;
    use crate::paper::{Background, PaperTemplate};
    use crate::stroke::{StrokePoint, StrokeStyle};

    fn stroke(pen: PenKind) -> Item {
        let mut s = Stroke::new(StrokeStyle {
            pen,
            ..StrokeStyle::default()
        });
        for i in 0..5 {
            s.points.push(StrokePoint {
                x: 100.0 + i as f32 * 10.0,
                y: 120.0,
                pressure: 0.5,
                tilt_x: 0,
                tilt_y: 0,
                t_ms: 0,
            });
        }
        Item::Stroke(s)
    }

    #[test]
    fn base64_matches_reference() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
    }

    #[test]
    fn numbers_and_escaping() {
        assert_eq!(n(1.0), "1");
        assert_eq!(n(1.256), "1.26");
        assert_eq!(n(-0.001), "0");
        assert_eq!(n(f32::NAN), "0");
        assert_eq!(xml_escape("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
    }

    #[test]
    fn page_with_strokes_text_and_image() {
        let mut doc = Document::new("Test");
        let id = doc.add_asset(Asset::new(AssetKind::Png, "a.png", b"\x89PNGxx".to_vec()));
        let mut page = Page::new(
            PageSize::A4,
            Background::Paper(PaperTemplate::of_kind(PaperKind::Grid)),
        );
        let layer = page.active_layer_mut();
        layer.items.push(stroke(PenKind::Ballpoint));
        layer.items.push(stroke(PenKind::Highlighter));
        let mut img = ImageItem::new(id, [10, 10], Point::new(200.0, 200.0), 50.0);
        img.crop = [0.25, 0.0, 1.0, 0.5];
        layer.items.push(Item::Image(img));
        layer.items.push(Item::Text(TextItem::new(
            "Hallo <Welt> & du".into(),
            vec!["Hallo <Welt> & du".into()],
            12.0,
            Rgba::rgb(0, 0, 0),
            200.0,
            Point::new(50.0, 50.0),
        )));
        let svg = page_svg(&doc, &page, None);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.trim_end().ends_with("</svg>"));
        let (w, _) = PageSize::A4.dimensions();
        assert!(svg.contains(&format!("viewBox=\"0 0 {}", n(w))));
        // Muster, zwei Striche (einer mit Multiplizieren), Bild mit Zuschnitt, Text.
        assert!(svg.contains("stroke-width"));
        assert!(svg.matches("<path d=\"M").count() >= 3);
        assert_eq!(svg.matches("mix-blend-mode:multiply").count(), 1);
        assert!(svg.contains("viewBox=\"0.25 0 0.75 0.5\""));
        assert!(svg.contains("data:image/png;base64,iVBOR3h4"));
        assert!(svg.contains("Hallo &lt;Welt&gt; &amp; du</text>"));
        // Bilder vor Strichen vor Text.
        let i_img = svg.find("<image").unwrap();
        let i_text = svg.find("<text").unwrap();
        let i_multiply = svg.find("mix-blend-mode").unwrap();
        assert!(i_img < i_multiply && i_multiply < i_text);
        // PDF-Hintergrund ersetzt Papier und Muster.
        let svg = page_svg(&doc, &page, Some(b"png"));
        assert!(svg.contains("data:image/png;base64,cG5n"));
        assert!(!svg.contains("stroke-width"));
    }

    #[test]
    fn selection_is_cropped_to_items() {
        let doc = Document::new("Test");
        let items = vec![stroke(PenKind::Ballpoint)];
        let b = items[0].bounds();
        let svg = items_svg(&doc, &items).unwrap();
        let m = SELECTION_MARGIN;
        assert!(svg.contains(&format!(
            "viewBox=\"{} {} {} {}\"",
            n(b.min.x - m),
            n(b.min.y - m),
            n(b.max.x - b.min.x + 2.0 * m),
            n(b.max.y - b.min.y + 2.0 * m)
        )));
        // Kein Papier bei der Auswahl.
        assert!(!svg.contains("<rect"));
        assert!(items_svg(&doc, &[]).is_none());
    }
}
