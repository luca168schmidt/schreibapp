//! Dokument, Seiten, Ebenen und Elemente.

use crate::asset::AssetId;
use crate::geom::{Affine, Point, Rect};
use crate::id::{DocumentId, ItemId, LayerId, PageId};
use crate::paper::Background;
use crate::stroke::Stroke;
use serde::{Deserialize, Serialize};

/// Millimeter → PDF-Punkte.
pub const PT_PER_MM: f32 = 72.0 / 25.4;

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PageSize {
    #[default]
    A4,
    A5,
    Letter,
    /// Freie Größe in Punkt.
    Custom {
        width: f32,
        height: f32,
    },
    /// Endlos-Seite: feste Breite, die Höhe wächst beim Schreiben mit.
    Endless {
        width: f32,
        height: f32,
    },
}

impl PageSize {
    /// Breite und Höhe in Punkt (Hochformat).
    #[must_use]
    pub fn dimensions(self) -> (f32, f32) {
        match self {
            Self::A4 => (210.0 * PT_PER_MM, 297.0 * PT_PER_MM),
            Self::A5 => (148.0 * PT_PER_MM, 210.0 * PT_PER_MM),
            Self::Letter => (612.0, 792.0),
            Self::Custom { width, height } | Self::Endless { width, height } => {
                (width.max(1.0), height.max(1.0))
            }
        }
    }

    /// Endlos-Seite in A4-Breite mit Starthöhe A4.
    #[must_use]
    pub fn endless() -> Self {
        let (width, height) = Self::A4.dimensions();
        Self::Endless { width, height }
    }

    /// Formate für die Auswahl in der Oberfläche.
    #[must_use]
    pub fn presets() -> [Self; 4] {
        [Self::A4, Self::A5, Self::Letter, Self::endless()]
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A5 => "A5",
            Self::Letter => "US Letter",
            Self::Custom { .. } => "Benutzerdefiniert",
            Self::Endless { .. } => "Endlos",
        }
    }

    /// Format aus Breite und Höhe (Punkt): bekannte Formate im Hochformat werden
    /// wieder als solche erkannt, alles andere wird `Custom`.
    #[must_use]
    pub fn from_dimensions(width: f32, height: f32) -> Self {
        let close = |a: (f32, f32)| (a.0 - width).abs() < 0.5 && (a.1 - height).abs() < 0.5;
        [Self::A4, Self::A5, Self::Letter]
            .into_iter()
            .find(|p| close(p.dimensions()))
            .unwrap_or(Self::Custom {
                width: width.max(1.0),
                height: height.max(1.0),
            })
    }

    /// Querformat (breiter als hoch). Endlos-Seiten gelten als quer, wenn sie
    /// breiter als eine A4-Seite im Hochformat sind.
    #[must_use]
    pub fn is_landscape(self) -> bool {
        let (w, h) = self.dimensions();
        match self {
            Self::Endless { .. } => w > Self::A4.dimensions().0 + 0.5,
            _ => w > h,
        }
    }

    /// Dasselbe Format in der gewünschten Ausrichtung. Endlos-Seiten bekommen
    /// A4-Breite (hoch) bzw. A4-Höhe als Breite (quer), ihre Länge bleibt.
    #[must_use]
    pub fn oriented(self, landscape: bool) -> Self {
        if let Self::Endless { height, .. } = self {
            let (a4w, a4h) = Self::A4.dimensions();
            let width = if landscape { a4h } else { a4w };
            return Self::Endless { width, height };
        }
        if self.is_landscape() == landscape {
            return self;
        }
        let (w, h) = self.dimensions();
        Self::from_dimensions(h, w)
    }

    /// Passt das Format zu einem Eintrag der Auswahl (unabhängig von der Ausrichtung)?
    #[must_use]
    pub fn matches_preset(self, preset: Self) -> bool {
        if matches!(preset, Self::Endless { .. }) || matches!(self, Self::Endless { .. }) {
            return self.same_kind(preset);
        }
        let (a, b) = self.dimensions();
        let (c, d) = preset.dimensions();
        let eq = |x: f32, y: f32| (x - y).abs() < 0.5;
        (eq(a, c) && eq(b, d)) || (eq(a, d) && eq(b, c))
    }

    /// Kurzbeschreibung, z. B. „A4 quer“ oder „200 × 120 mm“.
    #[must_use]
    pub fn describe(self) -> String {
        let quer = if self.is_landscape() { " quer" } else { "" };
        if let Some(p) = [Self::A4, Self::A5, Self::Letter]
            .into_iter()
            .find(|p| self.matches_preset(*p))
        {
            return format!("{}{quer}", p.label());
        }
        let (w, h) = self.dimensions();
        match self {
            Self::Endless { .. } => format!("Endlos{quer}"),
            _ => format!("{:.0} × {:.0} mm", w / PT_PER_MM, h / PT_PER_MM),
        }
    }

    /// Gleiche Art von Format (Endlos-Seiten unabhängig von ihrer aktuellen Höhe).
    #[must_use]
    pub fn same_kind(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
            && (matches!(self, Self::Endless { .. }) || self == other)
    }

    /// Für eine Endlos-Seite: neue Höhe, falls Inhalt bis `content_bottom` (Punkt)
    /// in das letzte Viertel reicht. Sie wächst dann um eine A4-Höhe.
    #[must_use]
    pub fn grown_for(self, content_bottom: f32) -> Option<Self> {
        let Self::Endless { width, height } = self else {
            return None;
        };
        let step = Self::A4.dimensions().1;
        if content_bottom < height - step * 0.25 {
            return None;
        }
        let mut h = height;
        while content_bottom >= h - step * 0.25 {
            h += step;
        }
        Some(Self::Endless { width, height: h })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Item {
    Stroke(Stroke),
    Image(ImageItem),
    Text(TextItem),
}

/// Textfeld. `lines` sind die umbrochenen Zeilen (von der App beim Bearbeiten
/// berechnet), damit Anzeige und Export dieselben Zeilen haben.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub id: ItemId,
    pub text: String,
    #[serde(default)]
    pub lines: Vec<String>,
    /// Schriftgröße in Punkt (vor der Platzierung).
    pub font_size: f32,
    pub color: crate::color::Rgba,
    /// Umbruchbreite in lokalen Punkten.
    pub width: f32,
    /// Bildet lokale Koordinaten (Punkt, Ursprung oben links, y nach unten) auf die Seite ab.
    pub placement: Affine,
    /// Hintergrundfarbe (Haftnotiz). Ältere Programmversionen ignorieren das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<crate::color::Rgba>,
    /// Klebeband: deckt den Bereich ab, Antippen deckt auf (Lernmodus).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tape: bool,
    /// Gruppe und Link (ältere Programme ignorieren das Feld).
    #[serde(default, skip_serializing_if = "ItemExtra::is_empty")]
    pub extra: ItemExtra,
}

/// Zusatzangaben eines Elements: Gruppe (Elemente einer Gruppe werden immer
/// zusammen ausgewählt) und Link (Adresse oder Seite). Bleiben beim Verschieben,
/// Umfärben und Kopieren erhalten (sie hängen nicht an der Element-ID).
/// Geboxt, damit Elemente ohne Zusatzangaben (fast alle) klein bleiben.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ItemExtra(Option<Box<ExtraData>>);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ExtraData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    group: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    /// Markierter PDF-Text (siehe `annot`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    markup: Option<crate::annot::TextMarkup>,
    /// Schwärzung (siehe `redact`): beim Export wird die Seite als Bild eingebettet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    redact: bool,
}

impl ItemExtra {
    #[must_use]
    pub fn new(group: Option<ItemId>, link: Option<String>) -> Self {
        let mut e = Self::default();
        e.set_group(group);
        e.set_link(link);
        e
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.as_ref().is_none_or(|d| {
            d.group.is_none() && d.link.is_none() && d.markup.is_none() && !d.redact
        })
    }

    #[must_use]
    pub fn group(&self) -> Option<ItemId> {
        self.0.as_ref().and_then(|d| d.group)
    }

    #[must_use]
    pub fn link(&self) -> Option<&str> {
        self.0.as_ref().and_then(|d| d.link.as_deref())
    }

    pub fn set_group(&mut self, group: Option<ItemId>) {
        self.0.get_or_insert_with(Box::default).group = group;
        self.normalize();
    }

    pub fn set_link(&mut self, link: Option<String>) {
        self.0.get_or_insert_with(Box::default).link = link;
        self.normalize();
    }

    /// Markierter PDF-Text (Markieren, Unterstreichen …), falls der Strich einer ist.
    #[must_use]
    pub fn markup(&self) -> Option<&crate::annot::TextMarkup> {
        self.0.as_ref().and_then(|d| d.markup.as_ref())
    }

    pub fn set_markup(&mut self, markup: Option<crate::annot::TextMarkup>) {
        self.0.get_or_insert_with(Box::default).markup = markup;
        self.normalize();
    }

    /// Ist das Element eine Schwärzung?
    #[must_use]
    pub fn redact(&self) -> bool {
        self.0.as_ref().is_some_and(|d| d.redact)
    }

    pub fn set_redact(&mut self, redact: bool) {
        self.0.get_or_insert_with(Box::default).redact = redact;
        self.normalize();
    }

    fn normalize(&mut self) {
        if self.is_empty() {
            self.0 = None;
        }
    }
}

impl TextItem {
    /// Innenabstand einer Haftnotiz (lokale Punkte).
    pub const NOTE_PADDING: f32 = 8.0;

    /// Haftnotiz mit Text an `at` (oben links des Textes).
    #[must_use]
    pub fn sticky_note(
        text: String,
        font_size: f32,
        width: f32,
        fill: crate::color::Rgba,
        at: Point,
    ) -> Self {
        let mut t = Self::new(
            text.clone(),
            vec![text],
            font_size,
            crate::color::Rgba::rgb(0x33, 0x2B, 0x00),
            width,
            at,
        );
        t.fill = Some(fill);
        t
    }

    /// Klebeband, das das Rechteck `r` abdeckt.
    #[must_use]
    pub fn tape_over(r: Rect, color: crate::color::Rgba) -> Self {
        let h = r.height().max(4.0);
        let mut t = Self::new(
            String::new(),
            Vec::new(),
            h / Self::LINE_HEIGHT,
            color,
            r.width().max(4.0),
            r.min,
        );
        t.fill = Some(color);
        t.tape = true;
        t
    }

    /// Ecken der Fläche (bei Haftnotizen inklusive Innenabstand).
    #[must_use]
    pub fn fill_corners(&self) -> [Point; 4] {
        let p = if self.fill.is_some() && !self.tape {
            Self::NOTE_PADDING
        } else {
            0.0
        };
        let (w, h) = (self.width, self.height());
        [
            Point::new(-p, -p),
            Point::new(w + p, -p),
            Point::new(w + p, h + p),
            Point::new(-p, h + p),
        ]
        .map(|c| self.placement.apply(c))
    }

    /// Zeilenabstand relativ zur Schriftgröße.
    pub const LINE_HEIGHT: f32 = 1.3;

    #[must_use]
    pub fn new(
        text: String,
        lines: Vec<String>,
        font_size: f32,
        color: crate::color::Rgba,
        width: f32,
        at: Point,
    ) -> Self {
        Self {
            id: ItemId::new(),
            text,
            lines,
            font_size,
            color,
            width,
            placement: Affine::translate(at),
            fill: None,
            tape: false,
            extra: ItemExtra::default(),
        }
    }

    #[must_use]
    pub fn line_height(&self) -> f32 {
        self.font_size * Self::LINE_HEIGHT
    }

    /// Höhe des Textblocks in lokalen Punkten (mindestens eine Zeile).
    #[must_use]
    pub fn height(&self) -> f32 {
        self.lines.len().max(1) as f32 * self.line_height()
    }

    /// Ecken des Textfelds auf der Seite (oben links, oben rechts, unten rechts, unten links).
    #[must_use]
    pub fn corners(&self) -> [Point; 4] {
        let (w, h) = (self.width, self.height());
        [
            self.placement.apply(Point::new(0.0, 0.0)),
            self.placement.apply(Point::new(w, 0.0)),
            self.placement.apply(Point::new(w, h)),
            self.placement.apply(Point::new(0.0, h)),
        ]
    }

    #[must_use]
    pub fn bounds(&self) -> Rect {
        let mut r = Rect::EMPTY;
        for c in self.fill_corners() {
            r.include_point(c);
        }
        r
    }

    /// Liegt der Seitenpunkt `p` im Textfeld?
    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        self.placement.inverse().is_some_and(|inv| {
            let q = inv.apply(p);
            (0.0..=self.width).contains(&q.x) && (0.0..=self.height()).contains(&q.y)
        })
    }
}

/// Eingefügtes Bild. Die Bilddaten liegen als Asset im Dokument.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageItem {
    pub id: ItemId,
    pub asset: AssetId,
    /// Pixelgröße des Originals.
    pub px: [u32; 2],
    /// Sichtbarer Ausschnitt in Bildkoordinaten `0..=1`: `[u0, v0, u1, v1]`.
    pub crop: [f32; 4],
    /// Bildet das Einheitsquadrat (den sichtbaren Ausschnitt) auf die Seite ab.
    pub placement: Affine,
    /// Gruppe und Link (ältere Programme ignorieren das Feld).
    #[serde(default, skip_serializing_if = "ItemExtra::is_empty")]
    pub extra: ItemExtra,
}

impl ImageItem {
    pub const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

    /// Bild mit der Breite `width` (Punkt), mittig bei `center`, Seitenverhältnis wie das Original.
    #[must_use]
    pub fn new(asset: AssetId, px: [u32; 2], center: Point, width: f32) -> Self {
        let aspect = px[1].max(1) as f32 / px[0].max(1) as f32;
        let height = width * aspect;
        Self {
            id: ItemId::new(),
            asset,
            px,
            crop: Self::FULL,
            placement: Affine {
                a: width,
                b: 0.0,
                c: 0.0,
                d: height,
                tx: center.x - width * 0.5,
                ty: center.y - height * 0.5,
            },
            extra: ItemExtra::default(),
        }
    }

    /// Ecken des sichtbaren Ausschnitts auf der Seite (oben links, oben rechts,
    /// unten rechts, unten links).
    #[must_use]
    pub fn corners(&self) -> [Point; 4] {
        [
            self.placement.apply(Point::new(0.0, 0.0)),
            self.placement.apply(Point::new(1.0, 0.0)),
            self.placement.apply(Point::new(1.0, 1.0)),
            self.placement.apply(Point::new(0.0, 1.0)),
        ]
    }

    #[must_use]
    pub fn bounds(&self) -> Rect {
        let mut r = Rect::EMPTY;
        for c in self.corners() {
            r.include_point(c);
        }
        r
    }

    /// Liegt der Seitenpunkt `p` auf dem sichtbaren Bild?
    #[must_use]
    pub fn contains(&self, p: Point) -> bool {
        self.placement.inverse().is_some_and(|inv| {
            let q = inv.apply(p);
            (0.0..=1.0).contains(&q.x) && (0.0..=1.0).contains(&q.y)
        })
    }

    /// Neuer Ausschnitt `crop`; das Bild bleibt dabei an seiner Stelle auf der Seite
    /// (nur der Rand wandert).
    #[must_use]
    pub fn with_crop(&self, crop: [f32; 4]) -> Self {
        let [u0, v0, u1, v1] = self.crop;
        let (cw, ch) = ((u1 - u0).max(1e-6), (v1 - v0).max(1e-6));
        // Abbildung Bildkoordinaten → Seite für das unbeschnittene Bild.
        let full = Affine {
            a: 1.0 / cw,
            b: 0.0,
            c: 0.0,
            d: 1.0 / ch,
            tx: -u0 / cw,
            ty: -v0 / ch,
        }
        .then(self.placement);
        let mut c = crop;
        c[0] = c[0].clamp(0.0, 1.0);
        c[1] = c[1].clamp(0.0, 1.0);
        c[2] = c[2].clamp(c[0] + 0.01, 1.0);
        c[3] = c[3].clamp(c[1] + 0.01, 1.0);
        let unit_to_crop = Affine {
            a: c[2] - c[0],
            b: 0.0,
            c: 0.0,
            d: c[3] - c[1],
            tx: c[0],
            ty: c[1],
        };
        Self {
            crop: c,
            placement: unit_to_crop.then(full),
            ..self.clone()
        }
    }
}

impl Item {
    /// Der Strich, falls das Element einer ist.
    #[must_use]
    pub fn as_stroke(&self) -> Option<&Stroke> {
        match self {
            Self::Stroke(s) => Some(s),
            _ => None,
        }
    }

    #[must_use]
    pub fn id(&self) -> crate::id::ItemId {
        match self {
            Self::Stroke(s) => s.id,
            Self::Image(i) => i.id,
            Self::Text(t) => t.id,
        }
    }

    /// Gruppe und Link.
    #[must_use]
    pub fn extra(&self) -> &ItemExtra {
        match self {
            Self::Stroke(s) => &s.extra,
            Self::Image(i) => &i.extra,
            Self::Text(t) => &t.extra,
        }
    }

    pub fn extra_mut(&mut self) -> &mut ItemExtra {
        match self {
            Self::Stroke(s) => &mut s.extra,
            Self::Image(i) => &mut i.extra,
            Self::Text(t) => &mut t.extra,
        }
    }

    #[must_use]
    pub fn bounds(&self) -> Rect {
        match self {
            Self::Stroke(s) => s.bounds(),
            Self::Image(i) => i.bounds(),
            Self::Text(t) => t.bounds(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub items: Vec<Item>,
}

impl Default for Layer {
    fn default() -> Self {
        Self {
            id: LayerId::new(),
            name: "Ebene 1".to_owned(),
            visible: true,
            items: Vec::new(),
        }
    }
}

/// Lern-Markierung einer Seite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageMark {
    Important,
    Unclear,
    Exam,
}

impl PageMark {
    pub const ALL: [Self; 3] = [Self::Important, Self::Unclear, Self::Exam];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Important => "Wichtig",
            Self::Unclear => "Unklar",
            Self::Exam => "Prüfungsrelevant",
        }
    }

    #[must_use]
    pub const fn color(self) -> crate::color::Rgba {
        match self {
            Self::Important => crate::color::Rgba::rgb(0xE5, 0x39, 0x35),
            Self::Unclear => crate::color::Rgba::rgb(0xF5, 0x9E, 0x0B),
            Self::Exam => crate::color::Rgba::rgb(0x7C, 0x4D, 0xFF),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub id: PageId,
    pub size: PageSize,
    pub background: Background,
    pub layers: Vec<Layer>,
    /// Lern-Markierungen (sortiert, ohne Doppelte).
    #[serde(default)]
    pub marks: Vec<PageMark>,
    /// Seitentitel fürs Inhaltsverzeichnis (leer = kein Eintrag).
    #[serde(default)]
    pub title: String,
    /// Farbe des Lesezeichens (nur mit Titel; `None` = Standardfarbe).
    /// Ältere Dateien: keine; ältere Programme ignorieren das Feld.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bookmark_color: Option<crate::color::Rgba>,
    /// Maßstab fürs Messwerkzeug (keiner = cm auf dem Papier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<crate::measure::MeasureScale>,
}

impl Default for Page {
    fn default() -> Self {
        Self::new(PageSize::default(), Background::default())
    }
}

impl Page {
    #[must_use]
    pub fn new(size: PageSize, background: Background) -> Self {
        Self {
            id: PageId::new(),
            size,
            background,
            layers: vec![Layer::default()],
            marks: Vec::new(),
            title: String::new(),
            bookmark_color: None,
            scale: None,
        }
    }

    #[must_use]
    pub fn rect(&self) -> Rect {
        let (w, h) = self.size.dimensions();
        Rect::new(Point::ZERO, Point::new(w, h))
    }

    /// Die Ebene, auf die neue Elemente geschrieben werden (die oberste).
    /// Legt eine Ebene an, falls keine existiert.
    pub fn active_layer_mut(&mut self) -> &mut Layer {
        if self.layers.is_empty() {
            self.layers.push(Layer::default());
        }
        let last = self.layers.len() - 1;
        &mut self.layers[last]
    }

    /// Alle sichtbaren Elemente von unten nach oben.
    pub fn visible_items(&self) -> impl Iterator<Item = &Item> {
        self.layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(|l| l.items.iter())
    }

    /// Sichtbare Elemente in der Reihenfolge, in der sie auf dem Bildschirm
    /// übereinander liegen, oberstes zuerst: Text über Handschrift über Bildern
    /// (so zeichnen App und Export), innerhalb einer Art das zuletzt gezeichnete zuerst.
    pub fn items_top_down(&self) -> impl Iterator<Item = &Item> {
        let rank = |it: &Item| match it {
            Item::Text(_) => 0,
            Item::Stroke(_) => 1,
            Item::Image(_) => 2,
        };
        (0..3).flat_map(move |r| {
            let items: Vec<&Item> = self.visible_items().collect();
            items.into_iter().rev().filter(move |it| rank(it) == r)
        })
    }

    #[must_use]
    pub fn item_count(&self) -> usize {
        self.layers.iter().map(|l| l.items.len()).sum()
    }
}

/// Seite mit Copy-on-write: Kopien des Dokuments (Autosave, Export) teilen
/// sich unveränderte Seiten, statt alle Striche zu kopieren. Lesen geht wie
/// bei einer normalen Seite; der erste Schreibzugriff auf eine geteilte Seite
/// kopiert nur diese eine Seite (`Arc::make_mut`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SharedPage(std::sync::Arc<Page>);

impl SharedPage {
    /// Die Seite als Wert (kopiert nur, wenn sie geteilt ist).
    #[must_use]
    pub fn into_inner(self) -> Page {
        std::sync::Arc::unwrap_or_clone(self.0)
    }

    /// Teilen sich beide dieselben Daten (ohne Kopie)?
    #[must_use]
    pub fn ptr_eq(a: &Self, b: &Self) -> bool {
        std::sync::Arc::ptr_eq(&a.0, &b.0)
    }
}

impl From<Page> for SharedPage {
    fn from(p: Page) -> Self {
        Self(std::sync::Arc::new(p))
    }
}

impl std::ops::Deref for SharedPage {
    type Target = Page;
    fn deref(&self) -> &Page {
        &self.0
    }
}

impl std::ops::DerefMut for SharedPage {
    fn deref_mut(&mut self) -> &mut Page {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

impl PartialEq<Page> for SharedPage {
    fn eq(&self, other: &Page) -> bool {
        *self.0 == *other
    }
}

impl Serialize for SharedPage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for SharedPage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Page::deserialize(d).map(Self::from)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: DocumentId,
    pub title: String,
    pub pages: Vec<SharedPage>,
    /// Eingebettete Dateien (PDFs); werden separat gespeichert.
    #[serde(skip)]
    pub assets: crate::asset::AssetTable,
    /// Lernstatistik (Klebeband richtig/falsch). Fehlt in älteren Dateien.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learn: Option<crate::learn::LearnStats>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new("Unbenannt")
    }
}

impl Document {
    /// Neues Dokument mit einer leeren A4-Seite.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: DocumentId::new(),
            title: title.into(),
            pages: vec![Page::default().into()],
            assets: crate::asset::AssetTable::new(),
            learn: None,
        }
    }

    /// Fügt ein Asset hinzu (gleicher Inhalt wird nur einmal gespeichert).
    pub fn add_asset(&mut self, asset: crate::asset::Asset) -> crate::asset::AssetId {
        let id = asset.id.clone();
        self.assets.entry(id.clone()).or_insert(asset);
        id
    }

    /// Assets, auf die mindestens eine Seite (Hintergrund oder Bild) verweist.
    #[must_use]
    pub fn used_assets(&self) -> Vec<&crate::asset::Asset> {
        let mut used = std::collections::HashSet::new();
        for p in &self.pages {
            if let Some((id, _)) = p.background.pdf() {
                used.insert(id);
            }
            for l in &p.layers {
                for it in &l.items {
                    if let Item::Image(img) = it {
                        used.insert(&img.asset);
                    }
                }
            }
        }
        self.assets
            .values()
            .filter(|a| used.contains(&a.id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{StrokePoint, StrokeStyle};

    #[test]
    fn a4_dimensions() {
        let (w, h) = PageSize::A4.dimensions();
        assert!((w - 595.28).abs() < 0.01);
        assert!((h - 841.89).abs() < 0.01);
    }

    #[test]
    fn endless_page_grows_with_content() {
        let s = PageSize::endless();
        let (_, h) = s.dimensions();
        assert_eq!(s.grown_for(100.0), None);
        let grown = s.grown_for(h - 50.0).unwrap();
        assert!((grown.dimensions().1 - 2.0 * h).abs() < 0.01);
        assert!(grown.same_kind(s));
        assert!(!grown.same_kind(PageSize::A4));
        assert_eq!(PageSize::A4.grown_for(10_000.0), None);
    }

    #[test]
    fn active_layer_created_on_demand() {
        let mut p = Page::default();
        p.layers.clear();
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(1.0, 1.0, 1.0), 0.0);
        p.active_layer_mut().items.push(Item::Stroke(s));
        assert_eq!(p.layers.len(), 1);
        assert_eq!(p.item_count(), 1);
    }

    #[test]
    fn hidden_layers_are_skipped() {
        let mut p = Page::default();
        p.active_layer_mut()
            .items
            .push(Item::Stroke(Stroke::new(StrokeStyle::default())));
        p.layers[0].visible = false;
        assert_eq!(p.visible_items().count(), 0);
    }

    #[test]
    fn image_crop_keeps_position_on_page() {
        let img = ImageItem::new(
            crate::asset::AssetId::of(b"x"),
            [200, 100],
            Point::new(100.0, 100.0),
            200.0,
        );
        let b = img.bounds();
        assert_eq!(
            (b.min.x, b.min.y, b.max.x, b.max.y),
            (0.0, 50.0, 200.0, 150.0)
        );
        // Rechte Hälfte abschneiden: linker Rand bleibt, Bild wird halb so breit.
        let half = img.with_crop([0.0, 0.0, 0.5, 1.0]);
        let b = half.bounds();
        assert!(
            (b.min.x - 0.0).abs() < 1e-3 && (b.max.x - 100.0).abs() < 1e-3,
            "{b:?}"
        );
        // Wieder ganz: ursprüngliche Lage.
        let full = half.with_crop(ImageItem::FULL);
        let b = full.bounds();
        assert!(
            (b.max.x - 200.0).abs() < 1e-3 && (b.max.y - 150.0).abs() < 1e-3,
            "{b:?}"
        );
        assert!(full.contains(Point::new(150.0, 100.0)));
        assert!(!half.contains(Point::new(150.0, 100.0)));
    }

    #[test]
    fn used_assets_include_images() {
        use crate::asset::{Asset, AssetKind};
        let mut doc = Document::default();
        let id = doc.add_asset(Asset::new(AssetKind::Png, "a.png", b"\x89PNGxx".to_vec()));
        let _unused = doc.add_asset(Asset::new(AssetKind::Png, "b.png", b"other".to_vec()));
        doc.pages[0]
            .active_layer_mut()
            .items
            .push(Item::Image(ImageItem::new(
                id.clone(),
                [10, 10],
                Point::ZERO,
                10.0,
            )));
        let used: Vec<_> = doc.used_assets().iter().map(|a| a.id.clone()).collect();
        assert_eq!(used, vec![id]);
    }

    #[test]
    fn document_copies_share_pages_until_written() {
        let mut doc = Document::default();
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(1.0, 1.0, 1.0), 0.0);
        doc.pages[0].active_layer_mut().items.push(Item::Stroke(s));
        doc.pages.push(Page::default().into());
        // Schnappschuss fürs Speichern: teilt alle Seiten.
        let snapshot = doc.clone();
        assert!(SharedPage::ptr_eq(&doc.pages[0], &snapshot.pages[0]));
        // Schreiben kopiert nur die betroffene Seite; der Schnappschuss bleibt unverändert.
        doc.pages[0].layers[0].items.clear();
        assert!(!SharedPage::ptr_eq(&doc.pages[0], &snapshot.pages[0]));
        assert!(SharedPage::ptr_eq(&doc.pages[1], &snapshot.pages[1]));
        assert_eq!(snapshot.pages[0].item_count(), 1);
        assert_eq!(doc.pages[0].item_count(), 0);
        // Serialisiert wie eine normale Seite.
        let json = serde_json::to_string(&snapshot.pages[0]).unwrap();
        let back: Page = serde_json::from_str(&json).unwrap();
        assert_eq!(snapshot.pages[0], back);
    }
}
