//! Synchroner Kern: geöffnete PDFs, Rendern, Suchen. Gehört genau einem Thread.

use crate::geom::PageGeom;
use crate::{PdfError, Result, pdfium};
use ink_core::asset::{Asset, AssetId};
use pdfium_render::prelude::*;
use std::collections::HashMap;

/// Kennzahlen eines geöffneten PDFs.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfInfo {
    /// Angezeigte Seitengröße in Punkt (nach Drehung).
    pub page_sizes: Vec<(f32, f32)>,
}

impl PdfInfo {
    #[must_use]
    pub fn page_count(&self) -> usize {
        self.page_sizes.len()
    }
}

/// Ausschnitt in Pixeln der mit `scale` gerenderten Seite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// Fundstelle der Textsuche: PDF-Seite und Rechtecke in Seitenpunkten.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchHit {
    pub page: u32,
    pub rects: Vec<[f32; 4]>,
}

/// Geöffnete PDFs eines Threads.
pub struct Engine {
    pdfium: &'static Pdfium,
    docs: HashMap<AssetId, PdfDocument<'static>>,
}

impl Engine {
    /// Lädt pdfium (falls noch nicht geschehen).
    pub fn new() -> Result<Self> {
        Ok(Self {
            pdfium: pdfium()?,
            docs: HashMap::new(),
        })
    }

    pub(crate) fn pdfium(&self) -> &'static Pdfium {
        self.pdfium
    }

    /// Öffnet rohe PDF-Bytes nur zur Prüfung und liefert Seitengrößen.
    pub fn inspect(&self, bytes: &[u8]) -> Result<PdfInfo> {
        let doc = self
            .pdfium
            .load_pdf_from_byte_vec(bytes.to_vec(), None)
            .map_err(open_error)?;
        Ok(info_of(&doc))
    }

    /// Öffnet ein Asset (einmal pro Asset; weitere Aufrufe nutzen den Cache).
    pub fn open(&mut self, asset: &Asset) -> Result<PdfInfo> {
        if !self.docs.contains_key(&asset.id) {
            let doc = self
                .pdfium
                .load_pdf_from_byte_vec(asset.data.to_vec(), None)
                .map_err(open_error)?;
            self.docs.insert(asset.id.clone(), doc);
        }
        self.docs
            .get(&asset.id)
            .map(info_of)
            .ok_or(PdfError::MissingAsset)
    }

    #[must_use]
    pub fn is_open(&self, id: &AssetId) -> bool {
        self.docs.contains_key(id)
    }

    pub(crate) fn doc(&self, id: &AssetId) -> Result<&PdfDocument<'static>> {
        self.docs.get(id).ok_or(PdfError::MissingAsset)
    }

    /// Rendert einen Ausschnitt einer Seite: Die Seite wird mit `scale`
    /// Pixeln pro Punkt gerendert, davon das Rechteck ab (`x_px`, `y_px`) mit
    /// `w`×`h` Pixeln. Ergebnis: RGBA, Zeile für Zeile.
    pub fn render_region(
        &self,
        id: &AssetId,
        page: u32,
        scale: f32,
        region: PixelRegion,
    ) -> Result<Vec<u8>> {
        let PixelRegion {
            x: x_px,
            y: y_px,
            w,
            h,
        } = region;
        let doc = self.doc(id)?;
        let p = page_of(doc, page)?;
        let w_i = i32::try_from(w).map_err(|_| PdfError::Pdfium("Kachel zu groß".into()))?;
        let h_i = i32::try_from(h).map_err(|_| PdfError::Pdfium("Kachel zu groß".into()))?;
        let mut bitmap = PdfBitmap::empty(w_i, h_i, PdfBitmapFormat::BGRA)?;
        let config = PdfRenderConfig::new()
            .scale_page_by_factor(scale)
            .set_origin(-x_px, -y_px)
            .set_clear_color(PdfColor::WHITE)
            .render_annotations(true);
        p.render_into_bitmap_with_config(&mut bitmap, &config)?;
        Ok(bitmap.as_rgba_bytes())
    }

    /// Volltextsuche (ohne Groß-/Kleinschreibung) über alle Seiten.
    pub fn search(&self, id: &AssetId, query: &str) -> Result<Vec<SearchHit>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let doc = self.doc(id)?;
        let options = PdfSearchOptions::new();
        let mut hits = Vec::new();
        for (i, page) in doc.pages().iter().enumerate() {
            let Ok(page_no) = u32::try_from(i) else { break };
            let geom = geom_of(&page);
            let text = page.text()?;
            let search = text.search(query, &options)?;
            while let Some(segments) = search.find_next() {
                let rects = segments
                    .iter()
                    .map(|s| {
                        let b = s.bounds();
                        geom.pdf_rect_to_app(
                            b.left().value,
                            b.bottom().value,
                            b.right().value,
                            b.top().value,
                        )
                    })
                    .collect();
                hits.push(SearchHit {
                    page: page_no,
                    rects,
                });
            }
        }
        Ok(hits)
    }

    /// Alle Zeichen einer Seite mit ihren Boxen (Seitenpunkte der App), in
    /// Lesereihenfolge. Grundlage für Textauswahl und Markieren.
    pub fn page_chars(&self, id: &AssetId, page: u32) -> Result<Vec<crate::text::PageChar>> {
        let doc = self.doc(id)?;
        let p = page_of(doc, page)?;
        let geom = geom_of(&p);
        let text = p.text()?;
        let chars = text.chars();
        let mut out = Vec::with_capacity(chars.len());
        for c in chars.iter() {
            let Some(ch) = c.unicode_char() else {
                continue;
            };
            let rect = c.loose_bounds().map_or([0.0; 4], |b| {
                geom.pdf_rect_to_app(
                    b.left().value,
                    b.bottom().value,
                    b.right().value,
                    b.top().value,
                )
            });
            out.push(crate::text::PageChar { ch, rect });
        }
        Ok(out)
    }

    /// Gesamter Text einer Seite (für Tests und Diagnose).
    pub fn page_text(&self, id: &AssetId, page: u32) -> Result<String> {
        let doc = self.doc(id)?;
        Ok(page_of(doc, page)?.text()?.all())
    }
}

pub(crate) fn open_error(e: PdfiumError) -> PdfError {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            PdfError::Password
        }
        other => PdfError::Open(format!("{other:?}")),
    }
}

pub(crate) fn page_of<'a>(doc: &'a PdfDocument<'static>, page: u32) -> Result<PdfPage<'a>> {
    let idx = PdfPageIndex::try_from(page).map_err(|_| PdfError::NoSuchPage(page))?;
    if idx >= doc.pages().len() {
        return Err(PdfError::NoSuchPage(page));
    }
    Ok(doc.pages().get(idx)?)
}

pub(crate) fn info_of(doc: &PdfDocument<'_>) -> PdfInfo {
    PdfInfo {
        page_sizes: doc
            .pages()
            .iter()
            .map(|p| (p.width().value, p.height().value))
            .collect(),
    }
}

/// Sichtbarer Rahmen und Drehung einer Seite.
pub(crate) fn geom_of(page: &PdfPage<'_>) -> PageGeom {
    let rect = page
        .boundaries()
        .crop()
        .or_else(|_| page.boundaries().media())
        .map(|b| b.bounds);
    let rotation = match page.rotation() {
        Ok(PdfPageRenderRotation::Degrees90) => 90,
        Ok(PdfPageRenderRotation::Degrees180) => 180,
        Ok(PdfPageRenderRotation::Degrees270) => 270,
        _ => 0,
    };
    match rect {
        Ok(r) => PageGeom {
            left: r.left().value,
            bottom: r.bottom().value,
            right: r.right().value,
            top: r.top().value,
            rotation,
        },
        Err(_) => {
            let g = PageGeom::unrotated(page.width().value, page.height().value);
            PageGeom { rotation, ..g }
        }
    }
}
