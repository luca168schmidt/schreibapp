//! Anmerkungen zu PDF-Text: Markieren, Unterstreichen, Durchstreichen und
//! wellig Unterstreichen sowie die Annotationsliste (Seitenleiste, Export).
//!
//! Markierungen sind gewöhnliche Striche (Textmarker bzw. Kugelschreiber), je
//! Textzeile einer, alle einer Markierung in einer Gruppe. Der markierte Text
//! und die Art stehen als optionale Zusatzangabe (`ItemExtra::markup`) an jedem
//! dieser Striche. So radieren, verschieben, exportieren und rendern sie sich
//! wie jeder andere Strich, und ältere Programme zeigen sie einfach als Striche.

use crate::color::Rgba;
use crate::document::{Document, Item, ItemExtra, PageMark};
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
        ..StrokeStyle::default()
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

/// Art eines Eintrags der Annotationsliste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnotationKind {
    /// Seitentitel (Lesezeichen fürs Inhaltsverzeichnis).
    Bookmark,
    /// Lern-Markierung einer Seite.
    PageMark(PageMark),
    /// Markierter PDF-Text.
    Markup(MarkupKind),
    /// Haftnotiz.
    Note,
}

impl AnnotationKind {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Bookmark => "Lesezeichen",
            Self::PageMark(m) => m.label(),
            Self::Markup(k) => k.label(),
            Self::Note => "Notiz",
        }
    }
}

/// Eintrag der Annotationsliste.
#[derive(Debug, Clone, PartialEq)]
pub struct Annotation {
    /// Seite (0-basiert).
    pub page: usize,
    pub kind: AnnotationKind,
    pub text: String,
    pub color: Rgba,
    /// Oberkante auf der Seite (Punkt), zum Hinspringen.
    pub y: f32,
}

/// Alle Lesezeichen, Seitenmarkierungen, Text-Markierungen und Haftnotizen
/// in Dokumentreihenfolge (je Seite: Lesezeichen, Seitenmarkierungen, dann
/// Markierungen und Notizen von oben nach unten). Striche einer Markierung
/// (eine Gruppe) ergeben einen Eintrag.
#[must_use]
pub fn collect(doc: &Document) -> Vec<Annotation> {
    let mut out = Vec::new();
    for (i, page) in doc.pages.iter().enumerate() {
        if !page.title.is_empty() {
            out.push(Annotation {
                page: i,
                kind: AnnotationKind::Bookmark,
                text: page.title.clone(),
                color: Rgba::rgb(0x3B, 0x82, 0xF6),
                y: 0.0,
            });
        }
        for m in &page.marks {
            out.push(Annotation {
                page: i,
                kind: AnnotationKind::PageMark(*m),
                text: String::new(),
                color: m.color(),
                y: 0.0,
            });
        }
        let mut items: Vec<Annotation> = Vec::new();
        let mut groups: Vec<ItemId> = Vec::new();
        for it in page.visible_items() {
            match it {
                Item::Stroke(s) => {
                    let Some(m) = s.extra.markup() else { continue };
                    if let Some(g) = s.extra.group() {
                        if groups.contains(&g) {
                            continue;
                        }
                        groups.push(g);
                    }
                    items.push(Annotation {
                        page: i,
                        kind: AnnotationKind::Markup(m.kind),
                        text: m.text.clone(),
                        color: s.style.color,
                        y: s.bounds().min.y,
                    });
                }
                Item::Text(t) if t.fill.is_some() && !t.tape => {
                    items.push(Annotation {
                        page: i,
                        kind: AnnotationKind::Note,
                        text: t.text.clone(),
                        color: t.fill.unwrap_or(Rgba::WHITE),
                        y: t.bounds().min.y,
                    });
                }
                _ => {}
            }
        }
        items.sort_by(|a, b| a.y.total_cmp(&b.y));
        out.extend(items);
    }
    out
}

/// Platzhalter für Text unter einer Schwärzung.
pub const REDACTED_TEXT: &str = "[geschwärzt]";

/// Wie [`collect`], aber für den Export: Texte von Markierungen und Notizen,
/// die unter einer Schwärzung liegen, werden durch [`REDACTED_TEXT`] ersetzt.
#[must_use]
pub fn collect_for_export(doc: &Document) -> Vec<Annotation> {
    let mut clean = doc.clone();
    for page in &mut clean.pages {
        let rects = crate::redact::redaction_rects(page);
        if rects.is_empty() {
            continue;
        }
        let covered = |it: &Item| rects.iter().any(|r| r.intersects(&it.bounds()));
        // Markierungen über mehrere Zeilen: eine verdeckte Zeile genügt.
        let groups: Vec<ItemId> = page
            .visible_items()
            .filter(|it| covered(it))
            .filter_map(|it| it.extra().group())
            .collect();
        for it in page.layers.iter_mut().flat_map(|l| &mut l.items) {
            if !covered(it) && !it.extra().group().is_some_and(|g| groups.contains(&g)) {
                continue;
            }
            match it {
                Item::Stroke(s) => {
                    if let Some(mut m) = s.extra.markup().cloned() {
                        REDACTED_TEXT.clone_into(&mut m.text);
                        s.extra.set_markup(Some(m));
                    }
                }
                Item::Text(t) => REDACTED_TEXT.clone_into(&mut t.text),
                Item::Image(_) => {}
            }
        }
    }
    collect(&clean)
}

/// Ausgabeformat des Anmerkungs-Exports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Txt,
    Csv,
    Markdown,
}

impl ExportFormat {
    pub const ALL: [Self; 3] = [Self::Txt, Self::Csv, Self::Markdown];

    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Txt => "txt",
            Self::Csv => "csv",
            Self::Markdown => "md",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Txt => "Text (TXT)",
            Self::Csv => "Tabelle (CSV)",
            Self::Markdown => "Markdown",
        }
    }
}

/// Text eines Eintrags in einer Zeile (Zeilenumbrüche → Leerzeichen).
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Exportiert die Anmerkungen. CSV: Semikolon getrennt (deutsches Excel),
/// Felder in Anführungszeichen, UTF-8 mit BOM.
#[must_use]
pub fn export(title: &str, list: &[Annotation], format: ExportFormat) -> String {
    let mut out = String::new();
    match format {
        ExportFormat::Txt => {
            out.push_str(&format!("Anmerkungen – {title}\n"));
            let mut last = None;
            for a in list {
                if last != Some(a.page) {
                    out.push_str(&format!("\nSeite {}\n", a.page + 1));
                    last = Some(a.page);
                }
                let text = one_line(&a.text);
                if text.is_empty() {
                    out.push_str(&format!("  [{}]\n", a.kind.label()));
                } else {
                    out.push_str(&format!("  [{}] {text}\n", a.kind.label()));
                }
            }
        }
        ExportFormat::Csv => {
            out.push('\u{FEFF}');
            out.push_str("Seite;Art;Text\r\n");
            let field = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
            for a in list {
                out.push_str(&format!(
                    "{};{};{}\r\n",
                    a.page + 1,
                    field(a.kind.label()),
                    field(&one_line(&a.text))
                ));
            }
        }
        ExportFormat::Markdown => {
            out.push_str(&format!("# Anmerkungen – {}\n", md_escape(title)));
            let mut last = None;
            for a in list {
                if last != Some(a.page) {
                    out.push_str(&format!("\n## Seite {}\n\n", a.page + 1));
                    last = Some(a.page);
                }
                let text = md_escape(&one_line(&a.text));
                let line = match a.kind {
                    AnnotationKind::Bookmark => format!("- **Lesezeichen:** {text}"),
                    AnnotationKind::PageMark(m) => format!("- **Seite: {}**", m.label()),
                    AnnotationKind::Markup(MarkupKind::Highlight) => format!("- =={text}=="),
                    AnnotationKind::Markup(MarkupKind::Strikeout) => format!("- ~~{text}~~"),
                    AnnotationKind::Markup(MarkupKind::Underline | MarkupKind::Squiggly) => {
                        format!("- <u>{text}</u>")
                    }
                    AnnotationKind::Note => format!("- > {text}"),
                };
                out.push_str(&line);
                out.push('\n');
            }
        }
    }
    out
}

/// Markdown-Sonderzeichen entschärfen, damit PDF-Text nicht als Formatierung gilt.
fn md_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '*' | '_' | '`' | '[' | ']' | '#' | '<' | '>' | '=' | '~' | '|'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Page, TextItem};
    use crate::geom::Point;

    fn doc_with_markup() -> Document {
        let mut doc = Document::default();
        doc.pages.push(Page::default().into());
        let strokes = markup_strokes(
            MarkupKind::Highlight,
            &[[10.0, 100.0, 200.0, 112.0], [10.0, 114.0, 80.0, 126.0]],
            Rgba::rgb(255, 220, 0),
            "Hallo\nWelt",
        );
        let layer = doc.pages[1].active_layer_mut();
        for s in strokes {
            layer.items.push(Item::Stroke(s));
        }
        let under = markup_strokes(
            MarkupKind::Underline,
            &[[10.0, 40.0, 50.0, 52.0]],
            Rgba::rgb(200, 0, 0),
            "oben \"zitiert\"; ja",
        );
        for s in under {
            layer.items.push(Item::Stroke(s));
        }
        layer.items.push(Item::Text(TextItem::sticky_note(
            "Merken!".into(),
            12.0,
            100.0,
            Rgba::rgb(255, 240, 150),
            Point::new(300.0, 300.0),
        )));
        doc.pages[0].title = "Einleitung".into();
        doc.pages[1].marks = vec![PageMark::Exam];
        doc
    }

    #[test]
    fn export_hides_text_under_redactions() {
        let mut doc = doc_with_markup();
        // Deckt nur die zweite Zeile der Markierung „Hallo Welt“.
        doc.pages[1]
            .active_layer_mut()
            .items
            .push(Item::Stroke(crate::redact::redaction(
                crate::geom::Rect::new(Point::new(0.0, 118.0), Point::new(90.0, 130.0)),
            )));
        let texts = |l: Vec<Annotation>| l.into_iter().map(|a| a.text).collect::<Vec<_>>();
        let shown = texts(collect_for_export(&doc));
        assert!(!shown.iter().any(|t| t.contains("Welt")), "{shown:?}");
        assert!(shown.iter().any(|t| t == REDACTED_TEXT));
        assert!(shown.iter().any(|t| t == "Merken!"));
        assert!(shown.iter().any(|t| t.contains("zitiert")));
        // In der App bleibt der Text sichtbar.
        assert!(texts(collect(&doc)).iter().any(|t| t.contains("Welt")));
    }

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
    fn collect_lists_bookmarks_marks_markups_and_notes() {
        let doc = doc_with_markup();
        let list = collect(&doc);
        let kinds: Vec<(usize, AnnotationKind)> = list.iter().map(|a| (a.page, a.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                (0, AnnotationKind::Bookmark),
                (1, AnnotationKind::PageMark(PageMark::Exam)),
                (1, AnnotationKind::Markup(MarkupKind::Underline)),
                (1, AnnotationKind::Markup(MarkupKind::Highlight)),
                (1, AnnotationKind::Note),
            ]
        );
        // Zwei Zeilen einer Markierung = ein Eintrag mit dem ganzen Text.
        assert_eq!(list[3].text, "Hallo\nWelt");
        assert_eq!(list[4].text, "Merken!");
    }

    #[test]
    fn export_formats() {
        let doc = doc_with_markup();
        let list = collect(&doc);
        let txt = export("Skript", &list, ExportFormat::Txt);
        assert!(txt.starts_with("Anmerkungen – Skript\n"));
        assert!(txt.contains("\nSeite 1\n  [Lesezeichen] Einleitung\n"));
        assert!(txt.contains("\nSeite 2\n  [Prüfungsrelevant]\n"));
        assert!(txt.contains("  [Markiert] Hallo Welt\n"));
        assert!(txt.contains("  [Notiz] Merken!\n"));

        let csv = export("Skript", &list, ExportFormat::Csv);
        assert!(csv.starts_with("\u{FEFF}Seite;Art;Text\r\n"));
        assert!(csv.contains("2;\"Unterstrichen\";\"oben \"\"zitiert\"\"; ja\"\r\n"));
        assert!(csv.contains("2;\"Markiert\";\"Hallo Welt\"\r\n"));
        assert_eq!(csv.matches("\r\n").count(), list.len() + 1);

        let md = export("Skript", &list, ExportFormat::Markdown);
        assert!(md.starts_with("# Anmerkungen – Skript\n"));
        assert!(md.contains("\n## Seite 2\n\n"));
        assert!(md.contains("- ==Hallo Welt==\n"));
        assert!(md.contains("- <u>oben \"zitiert\"; ja</u>\n"));
        assert!(md.contains("- > Merken!\n"));
        assert!(md.contains("- **Lesezeichen:** Einleitung\n"));
        assert_eq!(md_escape("a*b_[c]"), "a\\*b\\_\\[c\\]");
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
