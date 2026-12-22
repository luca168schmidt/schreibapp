//! SVG-Export (Geometrie in `ink_core::svg`). Eine PDF-Seite als Hintergrund
//! wird hier mit pdfium gerastert und als PNG eingebettet.

use crate::engine::Engine;
use crate::{PdfError, PixelRegion, Result};
use ink_core::document::Document;
use ink_core::id::ItemId;
use std::collections::HashSet;

/// Auflösung des gerasterten PDF-Hintergrunds (Pixel je Punkt, ≈ 216 dpi).
const PDF_SCALE: f32 = 3.0;
/// Längste Kante des PDF-Hintergrunds in Pixeln.
const PDF_MAX_PX: f32 = 4000.0;

impl Engine {
    /// Seite `page_index` als SVG; mit `items` nur diese Elemente der Seite
    /// (ohne Papier, zugeschnitten auf die Auswahl).
    pub fn export_svg(
        &mut self,
        doc: &Document,
        page_index: usize,
        items: Option<&[ItemId]>,
    ) -> Result<Vec<u8>> {
        let page = doc.pages.get(page_index).ok_or(PdfError::NoSuchPage(
            u32::try_from(page_index).unwrap_or(u32::MAX),
        ))?;
        if let Some(ids) = items {
            let ids: HashSet<ItemId> = ids.iter().copied().collect();
            if ink_core::redact::hides_any(page, &ids) {
                return Err(PdfError::Image(
                    "Die Auswahl liegt unter einer Schwärzung. Bitte die ganze Seite exportieren"
                        .into(),
                ));
            }
            let items = ink_core::selection::collect_items(page, &ids);
            return ink_core::svg::items_svg(doc, &items)
                .map(String::into_bytes)
                .ok_or_else(|| PdfError::Image("Die Auswahl ist leer".into()));
        }
        if ink_core::redact::page_has_redaction(page) {
            // Wie beim PDF-Export: nur als Bild, sonst stünde der Inhalt unter der
            // Schwärzung (PDF-Bild und Striche) weiter lesbar in der SVG.
            let (w, h) = page.size.dimensions();
            let scale = PDF_SCALE.min(PDF_MAX_PX / w.max(h).max(1.0));
            let png = self.export_png(doc, page_index, scale * 72.0)?;
            let mut flat = page.clone();
            for layer in &mut flat.layers {
                layer.items.clear();
            }
            return Ok(ink_core::svg::page_svg(doc, &flat, Some(&png)).into_bytes());
        }
        let png = match page.background.pdf() {
            Some((id, src_page)) => {
                let asset = doc.assets.get(id).ok_or(PdfError::MissingAsset)?;
                self.open(asset)?;
                let (w, h) = page.size.dimensions();
                let scale = PDF_SCALE.min(PDF_MAX_PX / w.max(h).max(1.0));
                let px = |v: f32| (v * scale).round().max(1.0) as u32;
                let (pw, ph) = (px(w), px(h));
                let rgba = self.render_region(
                    id,
                    src_page,
                    scale,
                    PixelRegion {
                        x: 0,
                        y: 0,
                        w: pw,
                        h: ph,
                    },
                )?;
                let img = image::RgbaImage::from_raw(pw, ph, rgba)
                    .ok_or_else(|| PdfError::Image("PDF-Seite nicht lesbar".into()))?;
                let mut bytes = Vec::new();
                img.write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageFormat::Png,
                )
                .map_err(|e| PdfError::Image(e.to_string()))?;
                Some(bytes)
            }
            None => None,
        };
        Ok(ink_core::svg::page_svg(doc, page, png.as_deref()).into_bytes())
    }
}
