//! PDFs mit Notizen direkt bearbeiten.
//!
//! Eine geöffnete PDF wird beim Speichern wieder als PDF geschrieben:
//! Striche, Text und Bilder als sichtbare Vektorobjekte (damit Edge oder
//! Acrobat sie zeigen) und zusätzlich die vollständige Notiz als eingebettete
//! Datei [`EMBED_NAME`]. Beim erneuten Öffnen wird diese Notiz geladen, die
//! Striche bleiben also bearbeitbar. Die Notiz enthält die *unveränderte*
//! Original-PDF als Hintergrund, so werden Striche nie doppelt gezeichnet.

use crate::engine::{Engine, info_of, open_error};
use crate::export::write_page;
use crate::{PdfError, Result};
use ink_core::PageSize;
use ink_core::asset::{Asset, AssetId, AssetKind};
use ink_core::document::{Document, Item, Page};
use ink_core::id::{DocumentId, LayerId, PageId};
use ink_core::paper::{Background, PaperTemplate};
use ink_format::SaveMarker;
use pdfium_render::prelude::*;

/// Name der eingebetteten Notizdatei in der PDF.
pub const EMBED_NAME: &str = "schreibapp-notizen.snote";

/// Ergebnis von [`Engine::load_pdf_document`].
#[derive(Debug)]
pub struct LoadedPdf {
    pub doc: Document,
    pub marker: Option<SaveMarker>,
    /// Die PDF enthielt bereits Notizen der Schreibapp.
    pub embedded: bool,
}

/// Feste ID je Asset und Rolle (gleiche PDF → gleiche IDs beim erneuten Öffnen).
fn seed(asset: &AssetId, what: &str, i: usize) -> String {
    format!("{}/{what}/{i}", asset.as_str())
}

/// Neues Dokument, dessen Seiten die PDF-Seiten zeigen. Alle IDs leiten sich
/// aus dem Inhalt der PDF ab, damit ein Absturz-Journal auch vor dem ersten
/// Speichern wieder auf dieselben Seiten passt.
#[must_use]
pub fn document_for_pdf(
    title: &str,
    file_name: &str,
    bytes: Vec<u8>,
    page_sizes: &[(f32, f32)],
) -> Document {
    let asset = Asset::new(AssetKind::Pdf, file_name, bytes);
    let aid = asset.id.clone();
    let mut doc = Document::new(title);
    doc.id = DocumentId::derived(&seed(&aid, "doc", 0));
    doc.pages = page_sizes
        .iter()
        .enumerate()
        .map(|(i, &(w, h))| {
            let mut p = Page::new(
                PageSize::from_dimensions(w, h),
                Background::Pdf {
                    asset: aid.clone(),
                    page: u32::try_from(i).unwrap_or(u32::MAX),
                    paper: PaperTemplate::blank(),
                },
            );
            p.id = PageId::derived(&seed(&aid, "page", i));
            for (k, l) in p.layers.iter_mut().enumerate() {
                l.id = LayerId::derived(&seed(&aid, &format!("layer{k}"), i));
            }
            p
        })
        .collect();
    doc.add_asset(asset);
    doc
}

/// Asset, dessen Seiten das Dokument 1:1 in Originalreihenfolge zeigt
/// (dann wird direkt in die Original-PDF geschrieben und Lesezeichen,
/// Links und Formulare bleiben erhalten).
fn same_layout_asset(doc: &Document) -> Option<&Asset> {
    let (first, _) = doc.pages.first()?.background.pdf()?;
    for (i, p) in doc.pages.iter().enumerate() {
        let (id, page) = p.background.pdf()?;
        if id != first || usize::try_from(page).ok()? != i {
            return None;
        }
    }
    doc.assets.get(first)
}

impl Engine {
    /// Lädt eine PDF-Datei als Dokument: mit eingebetteter Notiz, sonst frisch.
    pub fn load_pdf_document(
        &self,
        bytes: Vec<u8>,
        title: &str,
        file_name: &str,
    ) -> Result<LoadedPdf> {
        let pdf = self
            .pdfium()
            .load_pdf_from_byte_vec(bytes.clone(), None)
            .map_err(open_error)?;
        for a in pdf.attachments().iter() {
            if a.name() != EMBED_NAME {
                continue;
            }
            match a.save_to_bytes().map_err(PdfError::from).and_then(|data| {
                ink_format::read_marked_from(std::io::Cursor::new(data))
                    .map_err(|e| PdfError::Format(e.to_string()))
            }) {
                Ok((doc, marker)) => {
                    return Ok(LoadedPdf {
                        doc,
                        marker,
                        embedded: true,
                    });
                }
                Err(e) => tracing::warn!("Eingebettete Notiz unlesbar, öffne PDF neu: {e}"),
            }
        }
        let info = info_of(&pdf);
        drop(pdf);
        if info.page_count() == 0 {
            return Err(PdfError::Open("Die PDF hat keine Seiten".into()));
        }
        Ok(LoadedPdf {
            doc: document_for_pdf(title, file_name, bytes, &info.page_sizes),
            marker: None,
            embedded: false,
        })
    }

    /// Das Dokument als PDF mit sichtbaren Notizen und eingebetteter Notizdatei.
    pub fn pdf_with_notes(
        &mut self,
        doc: &Document,
        marker: Option<&SaveMarker>,
    ) -> Result<Vec<u8>> {
        let snote =
            ink_format::to_bytes(doc, marker).map_err(|e| PdfError::Format(e.to_string()))?;
        let mut out = match same_layout_asset(doc) {
            Some(asset) => {
                let mut out = self
                    .pdfium()
                    .load_pdf_from_byte_vec(asset.data.to_vec(), None)
                    .map_err(open_error)?;
                if usize::try_from(out.pages().len()).ok() == Some(doc.pages.len()) {
                    self.write_notes_in_place(&mut out, doc)?;
                    out
                } else {
                    drop(out);
                    self.build_export(doc, &(0..doc.pages.len()).collect::<Vec<_>>())?
                }
            }
            None => self.build_export(doc, &(0..doc.pages.len()).collect::<Vec<_>>())?,
        };
        // Alte eingebettete Notiz ersetzen.
        let mut k = out.attachments().len();
        while k > 0 {
            k -= 1;
            if out
                .attachments()
                .get(k)
                .is_ok_and(|a| a.name() == EMBED_NAME)
            {
                out.attachments_mut().delete_at_index(k)?;
            }
        }
        out.attachments_mut()
            .create_attachment_from_bytes(EMBED_NAME, &snote)?;
        Ok(out.save_to_bytes()?)
    }

    fn write_notes_in_place(&self, out: &mut PdfDocument<'static>, doc: &Document) -> Result<()> {
        let has_text = doc
            .pages
            .iter()
            .any(|p| p.visible_items().any(|it| matches!(it, Item::Text(_))));
        let font = if has_text {
            Some(
                out.fonts_mut()
                    .load_true_type_from_bytes(epaint_default_fonts::UBUNTU_LIGHT, true)?,
            )
        } else {
            None
        };
        for (i, page) in doc.pages.iter().enumerate() {
            let idx = PdfPageIndex::try_from(i).map_err(|_| PdfError::NoSuchPage(u32::MAX))?;
            let mut target = out.pages().get(idx)?;
            target.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
            let geom = crate::engine::geom_of(&target);
            write_page(out, &mut target, doc, page, font, &geom)?;
            target.regenerate_content()?;
        }
        Ok(())
    }
}
