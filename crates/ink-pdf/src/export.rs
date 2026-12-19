//! Export als PDF (Striche als Vektorpfade) und PNG.
//!
//! PDF-Seiten werden aus dem eingebetteten Original übernommen, Papierseiten
//! neu angelegt (Papierfarbe und Muster als Vektoren). Striche werden als
//! gefüllte Pfade mit Nonzero-Regel geschrieben: ein Pfadobjekt pro Strich.

use crate::engine::{Engine, geom_of};
use crate::geom::PageGeom;
use crate::{PdfError, Result};
use ink_core::asset::AssetKind;
use ink_core::document::{Document, ImageItem, Item, Page, TextItem};
use ink_core::geom::{Point, Rect};
use ink_core::outline::{Shape, circle_beziers, styled_compact_shapes};
use ink_core::paper::PaperMark;
use ink_core::{PaperKind, PenKind, Rgba, Stroke};
use pdfium_render::prelude::*;

/// Einstellungen für den Export.
#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// Zu exportierende Seiten (Indizes); `None` = alle.
    pub pages: Option<Vec<usize>>,
    /// Große Bilder für den Export auf ~150 dpi verkleinern (Fotos als JPEG).
    /// Gilt nur für diesen Export, nie für die Arbeitsdatei.
    pub shrink_images: bool,
    /// Handschrift, Markierungen und Textfelder als bearbeitbare PDF-Anmerkungen
    /// (`/Ink`, `/Highlight`, `/FreeText`) statt eingebrannt schreiben.
    pub editable_annots: bool,
}

/// Zielauflösung beim Verkleinern von Bildern im Export.
const SHRINK_DPI: f32 = 150.0;

/// Auflösung, mit der geschwärzte Seiten als Bild eingebettet werden.
const REDACT_DPI: f32 = 200.0;

/// Erlaubte Abweichung des PDF-Umrisses vom Strich in Punkt.
const OUTLINE_TOLERANCE: f32 = 0.1;

fn color(c: Rgba) -> PdfColor {
    PdfColor::new(c.r, c.g, c.b, c.a)
}

/// Koordinaten auf 1/100 pt (3,5 µm) runden: weit unter jeder Druck- oder
/// Bildschirmauflösung, aber deutlich kürzere Zahlen im PDF-Inhalt.
fn pts(v: f32) -> PdfPoints {
    PdfPoints::new((v * 100.0).round() / 100.0)
}

impl Engine {
    /// Exportiert das Dokument als PDF und gibt die Bytes zurück.
    /// Seiten mit Schwärzung werden nur als Bild eingebettet (siehe `ink_core::redact`).
    pub fn export_pdf(&mut self, doc: &Document, opts: &ExportOptions) -> Result<Vec<u8>> {
        self.export_pdf_with(doc, opts, true)
    }

    /// Wie [`Self::export_pdf`]; `redact = false` bettet geschwärzte Seiten
    /// normal ein (nur für das Rendern als Bild, nie für Dateien).
    fn export_pdf_with(
        &mut self,
        doc: &Document,
        opts: &ExportOptions,
        redact: bool,
    ) -> Result<Vec<u8>> {
        let indices: Vec<usize> = match &opts.pages {
            Some(v) => v.iter().copied().filter(|&i| i < doc.pages.len()).collect(),
            None => (0..doc.pages.len()).collect(),
        };
        // Geschwärzte Seiten vorab als Bild rendern; das Original kommt nie in die Ausgabe.
        let mut raster = Vec::new();
        if redact {
            for &i in &indices {
                if ink_core::redact::page_has_redaction(&doc.pages[i]) {
                    raster.push((i, self.redacted_page_jpeg(doc, i)?));
                }
            }
        }
        let build = BuildOpts {
            shrink_images: opts.shrink_images,
            editable_annots: opts.editable_annots,
            raster: &raster,
        };
        let (pdf, geoms) = self.build_export_geoms(doc, &indices, &build)?;
        let bytes = pdf.save_to_bytes()?;
        drop(pdf);
        // Verlinkte Elemente: echte Link-Anmerkungen über dem Element.
        let mut annots = crate::pdf_annots::links(doc, &indices, &geoms);
        if opts.editable_annots {
            let editable = crate::markup_annots::editable(doc, &indices, &geoms);
            for (list, more) in annots.iter_mut().zip(editable) {
                list.extend(more);
            }
        }
        // Geschwärzte Seiten bekommen keine Anmerkungen (nichts darf durchscheinen).
        for (list, i) in annots.iter_mut().zip(&indices) {
            if raster.iter().any(|(r, _)| r == i) {
                list.clear();
            }
        }
        crate::pdf_annots::add_annotations(bytes, &annots)
    }

    /// Seite `i` wie im Export (mit schwarzen Flächen) als JPEG mit [`REDACT_DPI`].
    fn redacted_page_jpeg(&mut self, doc: &Document, i: usize) -> Result<Vec<u8>> {
        let rgb = self.render_page(doc, i, REDACT_DPI / 72.0)?.to_rgb8();
        let mut jpg = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 90);
        rgb.write_with_encoder(enc)
            .map_err(|e| PdfError::Image(e.to_string()))?;
        Ok(jpg)
    }

    /// Baut die Export-PDF der Seiten `indices` (noch nicht gespeichert).
    pub(crate) fn build_export(
        &mut self,
        doc: &Document,
        indices: &[usize],
        shrink_images: bool,
    ) -> Result<PdfDocument<'static>> {
        let opts = BuildOpts {
            shrink_images,
            ..BuildOpts::default()
        };
        Ok(self.build_export_geoms(doc, indices, &opts)?.0)
    }

    /// Wie [`Self::build_export`], dazu die Lage jeder exportierten Seite.
    fn build_export_geoms(
        &mut self,
        doc: &Document,
        indices: &[usize],
        opts: &BuildOpts<'_>,
    ) -> Result<(PdfDocument<'static>, Vec<PageGeom>)> {
        let raster_of = |i: usize| opts.raster.iter().find(|(r, _)| *r == i).map(|(_, j)| j);
        let indices: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|&i| i < doc.pages.len())
            .collect();
        // Benötigte PDFs öffnen.
        for i in &indices {
            if raster_of(*i).is_some() {
                continue;
            }
            if let Some((id, _)) = doc.pages[*i].background.pdf() {
                let asset = doc.assets.get(id).ok_or(PdfError::MissingAsset)?;
                self.open(asset)?;
            }
        }
        let pdfium = self.pdfium();
        let mut out = pdfium.create_new_pdf()?;
        let mut geoms = Vec::with_capacity(indices.len());
        // Schrift nur einbetten, wenn es Textfelder gibt (dieselbe wie in der App).
        let has_text = indices.iter().any(|&i| {
            doc.pages[i]
                .visible_items()
                .any(|it| matches!(it, Item::Text(_)))
        });
        let font = if has_text {
            Some(
                out.fonts_mut()
                    .load_true_type_from_bytes(epaint_default_fonts::UBUNTU_LIGHT, true)?,
            )
        } else {
            None
        };
        for &i in &indices {
            let page = &doc.pages[i];
            if let Some(jpg) = raster_of(i) {
                // Geschwärzt: neue Seite, nur das Bild.
                let (w, h) = page.size.dimensions();
                let mut target = out
                    .pages_mut()
                    .create_page_at_end(PdfPagePaperSize::Custom(pts(w), pts(h)))?;
                target
                    .set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
                let mut obj = PdfPageImageObject::new_from_jpeg_reader(
                    &out,
                    std::io::Cursor::new(jpg.clone()),
                )?;
                obj.transform(w, 0.0, 0.0, h, 0.0, 0.0)?;
                target.objects_mut().add_image_object(obj)?;
                target.regenerate_content()?;
                geoms.push(PageGeom::unrotated(w, h));
                continue;
            }
            let dest = out.pages().len();
            let mut target = match page.background.pdf() {
                Some((id, src_page)) => {
                    let src = self.doc(id)?;
                    let idx = PdfPageIndex::try_from(src_page)
                        .map_err(|_| PdfError::NoSuchPage(src_page))?;
                    out.pages_mut().copy_page_from_document(src, idx, dest)?;
                    out.pages().get(dest)?
                }
                None => {
                    let (w, h) = page.size.dimensions();
                    out.pages_mut()
                        .create_page_at_end(PdfPagePaperSize::Custom(pts(w), pts(h)))?
                }
            };
            target.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
            let geom = if page.background.pdf().is_some() {
                geom_of(&target)
            } else {
                let (w, h) = page.size.dimensions();
                PageGeom::unrotated(w, h)
            };
            let page_opts = PageOpts {
                shrink_images: opts.shrink_images,
                editable_annots: opts.editable_annots,
            };
            write_page(&out, &mut target, doc, page, font, &geom, page_opts)?;
            target.regenerate_content()?;
            geoms.push(geom);
        }
        Ok((out, geoms))
    }

    /// Rendert eine Seite des Dokuments (wie im Export) als PNG mit `dpi`.
    pub fn export_png(&mut self, doc: &Document, page_index: usize, dpi: f32) -> Result<Vec<u8>> {
        let image = self.render_page(doc, page_index, dpi.clamp(36.0, 1200.0) / 72.0)?;
        let mut png = Vec::new();
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| PdfError::Image(e.to_string()))?;
        Ok(png)
    }

    /// Rendert eine Seite als JPG (auf weißem Grund, `quality` 1–100).
    pub fn export_jpg(
        &mut self,
        doc: &Document,
        page_index: usize,
        dpi: f32,
        quality: u8,
    ) -> Result<Vec<u8>> {
        let image = self.render_page(doc, page_index, dpi.clamp(36.0, 1200.0) / 72.0)?;
        let rgba = image.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut rgb = image::RgbImage::new(w, h);
        for (x, y, p) in rgba.enumerate_pixels() {
            let [r, g, b, a] = p.0;
            let a = u16::from(a);
            let mix = |c: u8| ((u16::from(c) * a + 255 * (255 - a)) / 255) as u8;
            rgb.put_pixel(x, y, image::Rgb([mix(r), mix(g), mix(b)]));
        }
        let mut jpg = Vec::new();
        let enc =
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality.clamp(1, 100));
        rgb.write_with_encoder(enc)
            .map_err(|e| PdfError::Image(e.to_string()))?;
        Ok(jpg)
    }

    /// Vorschaubild einer Seite mit `width_px` Pixeln Breite (RGBA).
    pub fn thumbnail(
        &mut self,
        doc: &Document,
        page_index: usize,
        width_px: u32,
    ) -> Result<image::RgbaImage> {
        let page = doc.pages.get(page_index).ok_or(PdfError::NoSuchPage(
            u32::try_from(page_index).unwrap_or(u32::MAX),
        ))?;
        let (w, _) = page.size.dimensions();
        let scale = (width_px as f32 / w.max(1.0)).clamp(0.01, 4.0);
        Ok(self.render_page(doc, page_index, scale)?.to_rgba8())
    }

    /// Bereich `rect` (`x0, y0, x1, y1` in Seitenpunkten) einer Seite wie im
    /// Export (PDF und Notizen) als RGBA-Bild; die längere Kante hat höchstens
    /// `max_px` Pixel (und höchstens 4 Pixel je Punkt).
    pub fn render_area(
        &mut self,
        doc: &Document,
        page_index: usize,
        rect: [f32; 4],
        max_px: u32,
    ) -> Result<image::RgbaImage> {
        let page = doc.pages.get(page_index).ok_or(PdfError::NoSuchPage(
            u32::try_from(page_index).unwrap_or(u32::MAX),
        ))?;
        let (pw, ph) = page.size.dimensions();
        let x0 = rect[0].min(rect[2]).clamp(0.0, pw);
        let y0 = rect[1].min(rect[3]).clamp(0.0, ph);
        let x1 = rect[0].max(rect[2]).clamp(0.0, pw);
        let y1 = rect[1].max(rect[3]).clamp(0.0, ph);
        if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
            return Err(PdfError::Image("Bereich ist leer".into()));
        }
        let scale = (max_px as f32 / (x1 - x0).max(y1 - y0)).clamp(0.25, 4.0);
        let img = self.render_page(doc, page_index, scale)?.to_rgba8();
        let px = |v: f32| (v * scale).round().max(0.0) as u32;
        let (ix, iy) = (px(x0).min(img.width()), px(y0).min(img.height()));
        let w = px(x1).min(img.width()).saturating_sub(ix).max(1);
        let h = px(y1).min(img.height()).saturating_sub(iy).max(1);
        Ok(image::imageops::crop_imm(&img, ix, iy, w, h).to_image())
    }

    /// Seite wie im Export (Papier, Muster, PDF, Striche) als Bild; `scale` in Pixel je Punkt.
    fn render_page(
        &mut self,
        doc: &Document,
        page_index: usize,
        scale: f32,
    ) -> Result<image::DynamicImage> {
        let bytes = self.export_pdf_with(
            doc,
            &ExportOptions {
                pages: Some(vec![page_index]),
                ..ExportOptions::default()
            },
            false,
        )?;
        let pdf = self
            .pdfium()
            .load_pdf_from_byte_vec(bytes, None)
            .map_err(|e| PdfError::Pdfium(format!("{e:?}")))?;
        let page = pdf.pages().get(0)?;
        let config = PdfRenderConfig::new()
            .scale_page_by_factor(scale)
            .set_clear_color(PdfColor::WHITE)
            .render_annotations(true);
        Ok(page.render_with_config(&config)?.as_image()?)
    }
}

/// Einstellungen für den Aufbau der Export-PDF.
#[derive(Debug, Clone, Copy, Default)]
struct BuildOpts<'r> {
    shrink_images: bool,
    editable_annots: bool,
    /// Seiten (Index im Dokument), die nur als JPEG eingebettet werden.
    raster: &'r [(usize, Vec<u8>)],
}

/// Einstellungen für [`write_page`].
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PageOpts {
    pub shrink_images: bool,
    /// Elemente, die als bearbeitbare Anmerkung kommen, nicht einbrennen.
    pub editable_annots: bool,
}

/// Papier, Muster und Striche einer Seite schreiben.
pub(crate) fn write_page<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    doc: &Document,
    page: &Page,
    font: Option<PdfFontToken>,
    geom: &PageGeom,
    opts: PageOpts,
) -> Result<()> {
    let shrink_images = opts.shrink_images;
    let burn = |item: &Item| !(opts.editable_annots && crate::markup_annots::is_editable(item));
    let tpl = page.background.template();
    let (w, h) = page.size.dimensions();
    let is_pdf = page.background.pdf().is_some();
    // Papierfarbe (nur bei Papierseiten und nicht-weißem Papier).
    if !is_pdf && tpl.paper_color != Rgba::WHITE {
        let mut rect = PdfPagePathObject::new(
            out,
            pts(0.0),
            pts(0.0),
            None,
            None,
            Some(color(tpl.paper_color)),
        )?;
        polygon(
            &mut rect,
            geom,
            &[
                Point::new(0.0, 0.0),
                Point::new(w, 0.0),
                Point::new(w, h),
                Point::new(0.0, h),
            ],
        )?;
        target.objects_mut().add_path_object(rect)?;
    }
    // Muster.
    if tpl.kind != PaperKind::Blank {
        let full = Rect::new(Point::ZERO, Point::new(w, h));
        let marks = tpl.marks(w, h, full, 0.0);
        write_marks(out, target, &marks, geom)?;
    }
    // Bilder liegen (wie in der App) unter der Handschrift.
    for layer in page.layers.iter().filter(|l| l.visible) {
        for item in &layer.items {
            if let Item::Image(img) = item {
                write_image(out, target, doc, img, geom, shrink_images)?;
            }
        }
    }
    // Striche, Ebene für Ebene.
    for layer in page.layers.iter().filter(|l| l.visible) {
        for item in &layer.items {
            if let Item::Stroke(s) = item
                && burn(item)
            {
                write_stroke(out, target, s, geom)?;
            }
        }
    }
    // Text liegt (wie in der App) über der Handschrift.
    if let Some(font) = font {
        for layer in page.layers.iter().filter(|l| l.visible) {
            for item in &layer.items {
                if let Item::Text(t) = item
                    && burn(item)
                {
                    if let Some(fill) = t.fill {
                        let mut bg = PdfPagePathObject::new(
                            out,
                            pts(0.0),
                            pts(0.0),
                            None,
                            None,
                            Some(color(fill)),
                        )?;
                        polygon(&mut bg, geom, &t.fill_corners())?;
                        target.objects_mut().add_path_object(bg)?;
                    }
                    write_text(out, target, t, font, geom)?;
                }
            }
        }
    }
    Ok(())
}

/// Textfeld Zeile für Zeile. Die Matrix bildet den Textraum (Grundlinie,
/// y nach oben) über die Platzierung auf die PDF-Seite ab.
fn write_text<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    t: &TextItem,
    font: PdfFontToken,
    geom: &PageGeom,
) -> Result<()> {
    let lh = t.line_height();
    let to_pdf = |x: f32, y: f32| {
        let q = t.placement.apply(Point::new(x, y));
        geom.app_to_pdf(q.x, q.y)
    };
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
        // Grundlinie: Zeilenoberkante + Oberlänge (≈ 0,8 × Schriftgröße) + halber Zusatzabstand.
        let base = i as f32 * lh + t.font_size * 0.8 + (lh - t.font_size) * 0.5;
        let o = to_pdf(0.0, base);
        let ex = to_pdf(1.0, base);
        let up = to_pdf(0.0, base - 1.0);
        let mut obj = PdfPageTextObject::new(out, line, font, pts(t.font_size))?;
        obj.set_fill_color(color(t.color))?;
        obj.transform(ex.0 - o.0, ex.1 - o.1, up.0 - o.0, up.1 - o.1, o.0, o.1)?;
        target.objects_mut().add_text_object(obj)?;
    }
    Ok(())
}

/// Bild (zugeschnitten) als Bildobjekt; die Matrix bildet das Einheitsquadrat
/// des PDF-Bildraums (Ursprung unten links) auf die Seite ab.
fn write_image<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    doc: &Document,
    img: &ImageItem,
    geom: &PageGeom,
    shrink: bool,
) -> Result<()> {
    let Some(asset) = doc.assets.get(&img.asset) else {
        // Fehlende Bilddaten überspringen statt den ganzen Export abzubrechen.
        tracing::warn!(asset = %img.asset, "Bild fehlt im Dokument");
        return Ok(());
    };
    let to_pdf = |x: f32, y: f32| {
        let q = img.placement.apply(Point::new(x, y));
        geom.app_to_pdf(q.x, q.y)
    };
    let o = to_pdf(0.0, 1.0);
    let ex = to_pdf(1.0, 1.0);
    let ey = to_pdf(0.0, 0.0);
    let place = |mut obj: PdfPageImageObject<'a>, target: &mut PdfPage<'a>| -> Result<()> {
        obj.transform(ex.0 - o.0, ex.1 - o.1, ey.0 - o.0, ey.1 - o.1, o.0, o.1)?;
        target.objects_mut().add_image_object(obj)?;
        Ok(())
    };
    // JPEG ohne Zuschnitt: Originaldaten unverändert übernehmen (kein erneutes Kodieren).
    if !shrink && asset.kind == AssetKind::Jpeg && img.crop == ImageItem::FULL {
        let obj = PdfPageImageObject::new_from_jpeg_reader(
            out,
            std::io::Cursor::new(asset.data.to_vec()),
        )?;
        return place(obj, target);
    }
    let decoded = image::load_from_memory(&asset.data)
        .map_err(|e| PdfError::Image(format!("Bild nicht lesbar: {e}")))?;
    let (w, h) = (decoded.width(), decoded.height());
    let [u0, v0, u1, v1] = img.crop;
    let x0 = ((u0 * w as f32).floor() as u32).min(w.saturating_sub(1));
    let y0 = ((v0 * h as f32).floor() as u32).min(h.saturating_sub(1));
    let x1 = ((u1 * w as f32).ceil() as u32).clamp(x0 + 1, w);
    let y1 = ((v1 * h as f32).ceil() as u32).clamp(y0 + 1, h);
    let cropped = decoded.crop_imm(x0, y0, x1 - x0, y1 - y0);
    if shrink {
        // Platzierte Größe in Zoll → Pixel bei SHRINK_DPI.
        let len = |a: (f32, f32)| ((a.0 - o.0).powi(2) + (a.1 - o.1).powi(2)).sqrt();
        let want_w = (len(ex) / 72.0 * SHRINK_DPI).ceil().max(1.0) as u32;
        let want_h = (len(ey) / 72.0 * SHRINK_DPI).ceil().max(1.0) as u32;
        let small =
            if cropped.width() > want_w + want_w / 5 || cropped.height() > want_h + want_h / 5 {
                cropped.resize_exact(want_w, want_h, image::imageops::FilterType::Triangle)
            } else {
                cropped
            };
        if !small.color().has_alpha() || small.to_rgba8().pixels().all(|p| p.0[3] == 255) {
            let mut jpg = Vec::new();
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 85);
            small
                .to_rgb8()
                .write_with_encoder(enc)
                .map_err(|e| PdfError::Image(e.to_string()))?;
            let obj = PdfPageImageObject::new_from_jpeg_reader(out, std::io::Cursor::new(jpg))?;
            return place(obj, target);
        }
        return place(PdfPageImageObject::new(out, &small)?, target);
    }
    place(PdfPageImageObject::new(out, &cropped)?, target)
}

fn move_to(p: &mut PdfPagePathObject<'_>, geom: &PageGeom, q: Point) -> Result<()> {
    let (x, y) = geom.app_to_pdf(q.x, q.y);
    Ok(p.move_to(pts(x), pts(y))?)
}

fn line_to(p: &mut PdfPagePathObject<'_>, geom: &PageGeom, q: Point) -> Result<()> {
    let (x, y) = geom.app_to_pdf(q.x, q.y);
    Ok(p.line_to(pts(x), pts(y))?)
}

fn polygon(p: &mut PdfPagePathObject<'_>, geom: &PageGeom, poly: &[Point]) -> Result<()> {
    let Some((first, rest)) = poly.split_first() else {
        return Ok(());
    };
    move_to(p, geom, *first)?;
    for q in rest {
        line_to(p, geom, *q)?;
    }
    Ok(p.close_path()?)
}

fn circle(p: &mut PdfPagePathObject<'_>, geom: &PageGeom, c: Point, r: f32) -> Result<()> {
    let (start, segs) = circle_beziers(c, r);
    move_to(p, geom, start)?;
    for [c1, c2, e] in segs {
        let (x1, y1) = geom.app_to_pdf(c1.x, c1.y);
        let (x2, y2) = geom.app_to_pdf(c2.x, c2.y);
        let (x3, y3) = geom.app_to_pdf(e.x, e.y);
        p.bezier_to(pts(x3), pts(y3), pts(x1), pts(y1), pts(x2), pts(y2))?;
    }
    Ok(p.close_path()?)
}

fn write_stroke<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    s: &Stroke,
    geom: &PageGeom,
) -> Result<()> {
    if s.points.is_empty() {
        return Ok(());
    }
    if let Some(f) = &s.style.fill {
        write_fill(out, target, s, f, geom)?;
    }
    let c = s.style.color;
    let fill = match s.style.pen {
        // Bleistift: Körnung als leichte Transparenz angenähert.
        PenKind::Pencil => Rgba { a: 220, ..c },
        _ => c,
    };
    let mut path = PdfPagePathObject::new(out, pts(0.0), pts(0.0), None, None, Some(color(fill)))?;
    path.set_fill_and_stroke_mode(PdfPathFillMode::Winding, false)?;
    // Vereinfachter Umriss: höchstens 0,1 pt (≈ 0,035 mm) Abweichung, aber nur
    // ein Bruchteil der Pfaddaten (wichtig für PDFs mit viel Handschrift).
    for shape in styled_compact_shapes(s, OUTLINE_TOLERANCE) {
        match shape {
            Shape::Disc { center, radius } => circle(&mut path, geom, center, radius)?,
            Shape::Quad(q) => polygon(&mut path, geom, &q)?,
        }
    }
    if s.style.pen == PenKind::Highlighter {
        path.set_blend_mode(PdfPageObjectBlendMode::Multiply)?;
    }
    target.objects_mut().add_path_object(path)?;
    Ok(())
}

/// Füllung einer geschlossenen Form als eigenes Pfadobjekt unter dem Umriss.
/// Schraffurlinien liegen in einem Pfad (nichtnull-Regel), damit sich Kreuzungen
/// nicht doppelt abdunkeln.
fn write_fill<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    s: &Stroke,
    f: &ink_core::fill::ShapeFill,
    geom: &PageGeom,
) -> Result<()> {
    let g = ink_core::fill::geometry(&s.points, f, s.style.width);
    if g.is_empty() {
        return Ok(());
    }
    let mut path =
        PdfPagePathObject::new(out, pts(0.0), pts(0.0), None, None, Some(color(f.color)))?;
    path.set_fill_and_stroke_mode(PdfPathFillMode::Winding, false)?;
    if !g.polygon.is_empty() {
        polygon(&mut path, geom, &g.polygon)?;
    }
    for q in &g.quads {
        let mut q = *q;
        if signed_area(&q) < 0.0 {
            q.reverse();
        }
        polygon(&mut path, geom, &q)?;
    }
    if s.style.pen == PenKind::Highlighter {
        path.set_blend_mode(PdfPageObjectBlendMode::Multiply)?;
    }
    target.objects_mut().add_path_object(path)?;
    Ok(())
}

fn signed_area(q: &[Point]) -> f32 {
    let n = q.len();
    (0..n)
        .map(|i| q[i].x * q[(i + 1) % n].y - q[(i + 1) % n].x * q[i].y)
        .sum()
}

/// Linien gleicher Farbe/Stärke und Punkte gleicher Farbe in je einem Pfadobjekt.
fn write_marks<'a>(
    out: &PdfDocument<'a>,
    target: &mut PdfPage<'a>,
    marks: &[PaperMark],
    geom: &PageGeom,
) -> Result<()> {
    let mut groups: Vec<(Rgba, Option<u32>, Vec<PaperMark>)> = Vec::new();
    for m in marks {
        let key = match *m {
            PaperMark::Line { width, color, .. } => (color, Some(width.to_bits())),
            PaperMark::Dot { color, .. } => (color, None),
        };
        match groups.iter_mut().find(|g| g.0 == key.0 && g.1 == key.1) {
            Some(g) => g.2.push(*m),
            None => groups.push((key.0, key.1, vec![*m])),
        }
    }
    for (c, width, items) in groups {
        let mut path = match width {
            Some(bits) => PdfPagePathObject::new(
                out,
                pts(0.0),
                pts(0.0),
                Some(color(c)),
                Some(pts(f32::from_bits(bits))),
                None,
            )?,
            None => PdfPagePathObject::new(out, pts(0.0), pts(0.0), None, None, Some(color(c)))?,
        };
        for m in items {
            match m {
                PaperMark::Line { a, b, .. } => {
                    move_to(&mut path, geom, a)?;
                    line_to(&mut path, geom, b)?;
                }
                PaperMark::Dot { c, r, .. } => circle(&mut path, geom, c, r)?,
            }
        }
        target.objects_mut().add_path_object(path)?;
    }
    Ok(())
}
