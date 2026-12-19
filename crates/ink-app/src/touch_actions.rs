//! Aktionen des Kontextmenüs bei langem Fingerdruck: welche es gibt, zu
//! welchem Kontext sie gehören und wie das Menü sie anordnet (Symbolzeile
//! oben, darunter Zeilen, der Rest unter „Mehr“). Welche Aktionen in der
//! Symbolzeile stehen bzw. ausgeblendet sind, ist einstellbar.

use serde::{Deserialize, Deserializer, Serialize};

/// Wo lange gedrückt wurde.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuContext {
    /// Leere Fläche einer Seite.
    Empty,
    /// Die Seite selbst (aus dem Flächenmenü unter „Seite“).
    Page,
    /// Auswahl oder einzelnes Element.
    Selection,
}

/// Eine Aktion im Langdruck-Menü.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuItem {
    // Leere Fläche
    Paste,
    Image,
    Text,
    StickyNote,
    Shape,
    Table,
    Formula,
    Coords,
    SelectAll,
    Snip,
    Measure,
    Callout,
    Stamp,
    Redact,
    // Seite
    PageBefore,
    PageAfter,
    PageDuplicate,
    PageDelete,
    PageRotate,
    PageTemplate,
    PagePaper,
    PageToOther,
    PageBookmark,
    PageMark,
    PageExportPdf,
    PageExportImage,
    // Auswahl
    Copy,
    Cut,
    Duplicate,
    Delete,
    Color,
    Width,
    Opacity,
    Front,
    Back,
    Group,
    Sticker,
    Link,
    Signature,
    RedactSelection,
}

/// Höchstens so viele Symbole in der Symbolzeile.
pub const MAX_QUICK: usize = 5;
/// Höchstens so viele Zeilen unter der Symbolzeile, sonst „Mehr“.
pub const MAX_ROWS: usize = 6;

impl MenuItem {
    pub const ALL: [Self; 40] = [
        Self::Paste,
        Self::Image,
        Self::Text,
        Self::StickyNote,
        Self::Shape,
        Self::Table,
        Self::Formula,
        Self::Coords,
        Self::SelectAll,
        Self::Snip,
        Self::Measure,
        Self::Callout,
        Self::Stamp,
        Self::Redact,
        Self::PageBefore,
        Self::PageAfter,
        Self::PageDuplicate,
        Self::PageDelete,
        Self::PageRotate,
        Self::PageTemplate,
        Self::PagePaper,
        Self::PageToOther,
        Self::PageBookmark,
        Self::PageMark,
        Self::PageExportPdf,
        Self::PageExportImage,
        Self::Copy,
        Self::Cut,
        Self::Duplicate,
        Self::Delete,
        Self::Color,
        Self::Width,
        Self::Opacity,
        Self::Front,
        Self::Back,
        Self::Group,
        Self::Sticker,
        Self::Link,
        Self::Signature,
        Self::RedactSelection,
    ];

    pub const fn context(self) -> MenuContext {
        match self {
            Self::Paste
            | Self::Image
            | Self::Text
            | Self::StickyNote
            | Self::Shape
            | Self::Table
            | Self::Formula
            | Self::Coords
            | Self::SelectAll
            | Self::Snip
            | Self::Measure
            | Self::Callout
            | Self::Stamp
            | Self::Redact => MenuContext::Empty,
            Self::PageBefore
            | Self::PageAfter
            | Self::PageDuplicate
            | Self::PageDelete
            | Self::PageRotate
            | Self::PageTemplate
            | Self::PagePaper
            | Self::PageToOther
            | Self::PageBookmark
            | Self::PageMark
            | Self::PageExportPdf
            | Self::PageExportImage => MenuContext::Page,
            Self::Copy
            | Self::Cut
            | Self::Duplicate
            | Self::Delete
            | Self::Color
            | Self::Width
            | Self::Opacity
            | Self::Front
            | Self::Back
            | Self::Group
            | Self::Sticker
            | Self::Link
            | Self::Signature
            | Self::RedactSelection => MenuContext::Selection,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Paste => "Einfügen",
            Self::Image => "Bild einfügen …",
            Self::Text => "Textfeld hier einfügen",
            Self::StickyNote => "Haftnotiz hier einfügen",
            Self::Shape => "Form hier einfügen",
            Self::Table => "Tabelle hier einfügen …",
            Self::Formula => "Formel/Rechnung hier einfügen …",
            Self::Coords => "Koordinatensystem hier einfügen …",
            Self::SelectAll => "Alles auswählen",
            Self::Snip => "Bildschirmausschnitt einfügen",
            Self::Measure => "Messen (Länge, Fläche, Winkel)",
            Self::Callout => "Legende hier einfügen",
            Self::Stamp => "Stempel/Unterschrift hier einfügen",
            Self::Redact => "Bereich schwärzen",
            Self::PageBefore => "Neue Seite davor",
            Self::PageAfter => "Neue Seite danach",
            Self::PageDuplicate => "Seite duplizieren",
            Self::PageDelete => "Seite löschen",
            Self::PageRotate => "Seite drehen (Hoch/Quer)",
            Self::PageTemplate => "Vorlage ändern",
            Self::PagePaper => "Papierfarbe ändern",
            Self::PageToOther => "In anderes Dokument …",
            Self::PageBookmark => "Lesezeichen (Seitentitel) …",
            Self::PageMark => "Markieren",
            Self::PageExportPdf => "Seite als PDF exportieren …",
            Self::PageExportImage => "Seite als Bild exportieren …",
            Self::Copy => "Kopieren",
            Self::Cut => "Ausschneiden",
            Self::Duplicate => "Duplizieren",
            Self::Delete => "Löschen",
            Self::Color => "Farbe",
            Self::Width => "Dicke",
            Self::Opacity => "Deckkraft",
            Self::Front => "In den Vordergrund",
            Self::Back => "In den Hintergrund",
            Self::Group => "Gruppieren / aufheben",
            Self::Sticker => "Als Sticker speichern",
            Self::Link => "Link …",
            Self::Signature => "Als Unterschrift speichern",
            Self::RedactSelection => "Schwärzen",
        }
    }

    /// Name in der Einstellungsdatei.
    fn key(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|i| i.key() == key)
    }
}

/// Standard der Symbolzeile.
pub fn default_quick() -> Vec<MenuItem> {
    use MenuItem::{
        Color, Copy, Cut, Delete, Duplicate, PageAfter, PageBefore, PageDelete, PageDuplicate,
        PageMark, Paste, SelectAll, StickyNote, Text,
    };
    vec![
        Paste,
        Text,
        StickyNote,
        SelectAll,
        PageBefore,
        PageAfter,
        PageDuplicate,
        PageDelete,
        PageMark,
        Copy,
        Cut,
        Duplicate,
        Delete,
        Color,
    ]
}

/// Liest eine Liste von Aktionen; unbekannte Namen (z. B. aus einer neueren
/// Version) werden übersprungen, statt die ganze Einstellungsdatei zu verwerfen.
pub fn de_items<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<MenuItem>, D::Error> {
    let keys = Vec::<String>::deserialize(d)?;
    let mut out: Vec<MenuItem> = Vec::new();
    for k in keys {
        if let Some(i) = MenuItem::from_key(&k)
            && !out.contains(&i)
        {
            out.push(i);
        }
    }
    Ok(out)
}

/// Anordnung eines Menüs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MenuLayout {
    /// Symbolzeile oben.
    pub quick: Vec<MenuItem>,
    /// Zeilen darunter.
    pub rows: Vec<MenuItem>,
    /// Unter „Mehr“ (leer: kein „Mehr“).
    pub more: Vec<MenuItem>,
}

/// Sichtbare Aktionen eines Kontexts nach Symbolzeile, Zeilen und „Mehr“.
pub fn layout(ctx: MenuContext, quick: &[MenuItem], hidden: &[MenuItem]) -> MenuLayout {
    let visible: Vec<MenuItem> = MenuItem::ALL
        .into_iter()
        .filter(|i| i.context() == ctx && !hidden.contains(i))
        .collect();
    let mut out = MenuLayout::default();
    for i in visible {
        if quick.contains(&i) && out.quick.len() < MAX_QUICK {
            out.quick.push(i);
        } else {
            out.rows.push(i);
        }
    }
    if out.rows.len() > MAX_ROWS {
        out.more = out.rows.split_off(MAX_ROWS - 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_context_offers_lucas_actions() {
        let ctx_of = |c: MenuContext| -> Vec<MenuItem> {
            MenuItem::ALL
                .into_iter()
                .filter(|i| i.context() == c)
                .collect()
        };
        let empty = ctx_of(MenuContext::Empty);
        for i in [
            MenuItem::Paste,
            MenuItem::Image,
            MenuItem::Text,
            MenuItem::StickyNote,
            MenuItem::Shape,
            MenuItem::Table,
            MenuItem::Formula,
            MenuItem::Coords,
            MenuItem::SelectAll,
            MenuItem::Measure,
            MenuItem::Callout,
            MenuItem::Stamp,
            MenuItem::Redact,
        ] {
            assert!(empty.contains(&i), "{i:?}");
        }
        assert_eq!(ctx_of(MenuContext::Page).len(), 12);
        assert_eq!(ctx_of(MenuContext::Selection).len(), 14);
        // Jede Aktion genau einmal und mit eigenem Namen.
        let mut keys: Vec<String> = MenuItem::ALL.iter().map(|i| i.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), MenuItem::ALL.len());
    }

    #[test]
    fn layout_puts_quick_actions_on_top_and_rest_under_more() {
        let l = layout(MenuContext::Selection, &default_quick(), &[]);
        assert_eq!(
            l.quick,
            vec![
                MenuItem::Copy,
                MenuItem::Cut,
                MenuItem::Duplicate,
                MenuItem::Delete,
                MenuItem::Color
            ]
        );
        assert_eq!(l.rows.len(), MAX_ROWS - 1);
        assert_eq!(l.rows.len() + l.more.len(), 9);
        assert!(l.more.contains(&MenuItem::Link));
        // Ausgeblendete fehlen; passt alles in die Zeilen, gibt es kein „Mehr“.
        let hidden = [
            MenuItem::Link,
            MenuItem::Sticker,
            MenuItem::Signature,
            MenuItem::RedactSelection,
        ];
        let l = layout(MenuContext::Selection, &default_quick(), &hidden);
        assert!(l.more.is_empty());
        assert!(!l.rows.contains(&MenuItem::Link));
        // Symbolzeile ist begrenzt; der Rest wandert in die Zeilen.
        let all: Vec<MenuItem> = MenuItem::ALL.to_vec();
        let l = layout(MenuContext::Page, &all, &[]);
        assert_eq!(l.quick.len(), MAX_QUICK);
        assert_eq!(l.quick.len() + l.rows.len() + l.more.len(), 12);
        // Leere Fläche mit Standard.
        let l = layout(MenuContext::Empty, &default_quick(), &[]);
        assert_eq!(l.quick[0], MenuItem::Paste);
        assert!(l.rows.contains(&MenuItem::Image));
    }

    #[test]
    fn unknown_item_names_are_skipped() {
        #[derive(Deserialize)]
        struct S {
            #[serde(deserialize_with = "de_items")]
            items: Vec<MenuItem>,
        }
        let s: S =
            serde_json::from_str(r#"{"items": ["copy", "zaubern", "copy", "page_mark"]}"#).unwrap();
        assert_eq!(s.items, vec![MenuItem::Copy, MenuItem::PageMark]);
    }
}
