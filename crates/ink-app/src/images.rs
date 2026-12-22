//! Bilder: Einlesen beim Einfügen und Texturen zum Zeichnen.
//!
//! PNG und JPEG werden unverändert eingebettet, andere Formate (GIF, BMP,
//! WebP, Zwischenablage) als PNG. Zum Anzeigen werden Bilder in einem
//! Hintergrund-Thread dekodiert und auf höchstens [`MAX_TEXTURE_SIDE`] Pixel
//! verkleinert.

use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, ColorImage, Pos2, TextureHandle, TextureOptions, pos2};
use image::ImageDecoder as _;
use ink_core::Point;
use ink_core::asset::{AssetId, AssetKind};
use ink_core::document::{Document, ImageItem, Item, Page};
use std::collections::HashMap;
use std::io::Cursor;

/// Längste Seite einer Bildtextur (GPU-Grenze und Speicher).
const MAX_TEXTURE_SIDE: u32 = 4096;
/// Größte Bilddatei, die eingefügt wird.
const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;

/// JPEG-Qualität beim Aufrichten gedrehter Fotos.
const UPRIGHT_QUALITY: u8 = 93;
/// Grenze für alle Bildtexturen zusammen; darüber werden Bilder freigegeben,
/// die gerade nicht zu sehen sind (beim nächsten Anzeigen neu dekodiert).
const TEXTURE_BUDGET: usize = 512 * 1024 * 1024;

/// Bilddateien, die eingefügt werden können (Endungen, klein).
pub(crate) const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "bmp", "webp", "jfif"];

/// Eingelesenes Bild, bereit zum Einbetten.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub(crate) kind: AssetKind,
    pub(crate) data: Vec<u8>,
    pub(crate) px: [u32; 2],
}

/// Prüft und wandelt Bilddaten für das Einbetten um.
pub(crate) fn prepare(data: Vec<u8>) -> Result<Prepared, String> {
    if data.len() > MAX_FILE_BYTES {
        return Err("Bild ist größer als 64 MB".to_owned());
    }
    if let Some(kind) = AssetKind::sniff_image(&data) {
        if kind == AssetKind::Jpeg
            && let Some(upright) = upright_jpeg(&data)
        {
            return Ok(upright);
        }
        let (w, h) = image::ImageReader::new(Cursor::new(&data))
            .with_guessed_format()
            .map_err(|e| e.to_string())?
            .into_dimensions()
            .map_err(|e| format!("Bild nicht lesbar: {e}"))?;
        return Ok(Prepared {
            kind,
            data,
            px: [w, h],
        });
    }
    let img = image::load_from_memory(&data).map_err(|e| format!("Bild nicht lesbar: {e}"))?;
    encode_png(&img.to_rgba8())
}

/// Handyfotos liegen oft gedreht in der Datei, die richtige Lage steht nur in
/// den Zusatzdaten (EXIF). Weder die Anzeige noch der PDF-Export beachten die,
/// deshalb wird das Bild einmal beim Einfügen aufgerichtet. `None`: Das Bild
/// steht schon richtig (oder ist nicht lesbar) und bleibt unverändert.
fn upright_jpeg(data: &[u8]) -> Option<Prepared> {
    let mut decoder = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_decoder()
        .ok()?;
    let orientation = decoder.orientation().ok()?;
    if orientation == image::metadata::Orientation::NoTransforms {
        return None;
    }
    let mut img = image::DynamicImage::from_decoder(decoder).ok()?;
    img.apply_orientation(orientation);
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, UPRIGHT_QUALITY);
    img.to_rgb8().write_with_encoder(enc).ok()?;
    Some(Prepared {
        kind: AssetKind::Jpeg,
        data: out,
        px: [img.width(), img.height()],
    })
}

/// Bild aus der Zwischenablage (RGBA) als PNG.
pub(crate) fn prepare_color_image(img: &ColorImage) -> Result<Prepared, String> {
    let [w, h] = img.resolution();
    let (w, h) = (
        u32::try_from(w).map_err(|e| e.to_string())?,
        u32::try_from(h).map_err(|e| e.to_string())?,
    );
    let rgba: Vec<u8> = img
        .pixels()
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let buf = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "Zwischenablage: ungültige Bildgröße".to_owned())?;
    encode_png(&buf)
}

/// Rohes RGBA (Bildschirmausschnitt, System-Zwischenablage) als PNG.
pub(crate) fn prepare_rgba(w: u32, h: u32, rgba: Vec<u8>) -> Result<Prepared, String> {
    let buf =
        image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| "Bild: ungültige Größe".to_owned())?;
    encode_png(&buf)
}

fn encode_png(img: &image::RgbaImage) -> Result<Prepared, String> {
    let mut data = Vec::new();
    img.write_to(&mut Cursor::new(&mut data), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(Prepared {
        kind: AssetKind::Png,
        data,
        px: [img.width(), img.height()],
    })
}

fn decode_for_texture(data: &[u8]) -> Result<ColorImage, String> {
    let img = image::load_from_memory(data).map_err(|e| e.to_string())?;
    let img = if img.width().max(img.height()) > MAX_TEXTURE_SIDE {
        img.resize(
            MAX_TEXTURE_SIDE,
            MAX_TEXTURE_SIDE,
            image::imageops::FilterType::Triangle,
        )
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

enum Entry {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// Welche Bilder werden freigegeben? `sizes`: (zuletzt benutzt, Bytes). Liefert
/// Indizes, am längsten unbenutzte zuerst, nie im Frame `frame` benutzte.
fn to_evict(sizes: &[(u64, usize)], frame: u64, budget: usize) -> Vec<usize> {
    let mut total: usize = sizes.iter().map(|(_, b)| b).sum();
    let mut order: Vec<usize> = (0..sizes.len()).filter(|&i| sizes[i].0 < frame).collect();
    order.sort_by_key(|&i| sizes[i].0);
    order.retain(|&i| {
        let over = total > budget;
        if over {
            total -= sizes[i].1;
        }
        over
    });
    order
}

/// Texturen der Bilder aller offenen Notizen (nach Asset, also Inhalt).
pub(crate) struct ImageCache {
    entries: HashMap<AssetId, Entry>,
    /// Wann (Frame) ein Bild zuletzt gebraucht wurde.
    last_used: HashMap<AssetId, u64>,
    frame: u64,
    tx: Sender<(AssetId, Result<ColorImage, String>)>,
    rx: Receiver<(AssetId, Result<ColorImage, String>)>,
}

impl Default for ImageCache {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self {
            entries: HashMap::new(),
            last_used: HashMap::new(),
            frame: 0,
            tx,
            rx,
        }
    }
}

impl ImageCache {
    /// Fertig dekodierte Bilder als Texturen übernehmen.
    /// Einmal zu Beginn jedes Frames aufrufen.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        self.evict();
        self.frame += 1;
        while let Ok((id, result)) = self.rx.try_recv() {
            let entry = match result {
                Ok(img) => Entry::Ready(ctx.load_texture(
                    format!("bild-{}", &id.as_str()[..12]),
                    img,
                    TextureOptions::LINEAR,
                )),
                Err(e) => {
                    tracing::warn!(asset = %id, "Bild nicht lesbar: {e}");
                    Entry::Failed
                }
            };
            self.last_used.insert(id.clone(), self.frame);
            self.entries.insert(id, entry);
        }
    }

    /// Gibt lange nicht gezeigte Bilder frei, wenn zu viel Speicher belegt ist.
    fn evict(&mut self) {
        let mut ids = Vec::new();
        let mut sizes = Vec::new();
        for (id, e) in &self.entries {
            if let Entry::Ready(tex) = e {
                let [w, h] = tex.resolution();
                ids.push(id.clone());
                sizes.push((self.last_used.get(id).copied().unwrap_or(0), w * h * 4));
            }
        }
        for i in to_evict(&sizes, self.frame, TEXTURE_BUDGET) {
            if let Some(id) = ids.get(i) {
                self.entries.remove(id);
                self.last_used.remove(id);
            }
        }
    }

    fn texture(&mut self, ctx: &egui::Context, doc: &Document, id: &AssetId) -> Option<&Entry> {
        self.texture_of(ctx, doc.assets.get(id), id)
    }

    /// Textur zu `asset` (`None`: Bilddaten fehlen); dekodiert beim ersten Mal
    /// im Hintergrund.
    fn texture_of(
        &mut self,
        ctx: &egui::Context,
        asset: Option<&ink_core::asset::Asset>,
        id: &AssetId,
    ) -> Option<&Entry> {
        match self.last_used.get_mut(id) {
            Some(f) => *f = self.frame,
            None => {
                self.last_used.insert(id.clone(), self.frame);
            }
        }
        if !self.entries.contains_key(id) {
            let Some(asset) = asset else {
                self.entries.insert(id.clone(), Entry::Failed);
                return self.entries.get(id);
            };
            self.entries.insert(id.clone(), Entry::Loading);
            let data = asset.data.clone();
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let id = id.clone();
            let spawned = std::thread::Builder::new()
                .name("bild-dekodieren".to_owned())
                .spawn(move || {
                    let result = decode_for_texture(&data);
                    let _ = tx.send((id, result));
                    ctx.request_repaint();
                });
            if let Err(e) = spawned {
                tracing::error!("Bild-Thread nicht gestartet: {e}");
            }
            return None;
        }
        self.entries.get(id)
    }

    /// Zeichnet die Bilder einer Seite. `to_screen` bildet Seitenpunkte auf den
    /// Bildschirm ab.
    pub(crate) fn paint_page(
        &mut self,
        painter: &egui::Painter,
        doc: &Document,
        page: &Page,
        to_screen: impl Fn(Point) -> Pos2,
    ) {
        for item in page.visible_items() {
            let Item::Image(img) = item else { continue };
            let corners = img.corners().map(&to_screen);
            let mut bb = egui::Rect::NOTHING;
            for c in corners {
                bb.extend_with(c);
            }
            if !bb.intersects(painter.clip_rect()) {
                continue;
            }
            match self.texture(painter.ctx(), doc, &img.asset) {
                Some(Entry::Ready(tex)) => paint_quad(painter, tex.id(), img, corners),
                Some(Entry::Failed) => {
                    painter.add(egui::Shape::convex_polygon(
                        corners.to_vec(),
                        Color32::from_rgb(0xF4, 0xE1, 0xE1),
                        egui::Stroke::new(1.0, Color32::from_rgb(0xC0, 0x60, 0x60)),
                    ));
                }
                _ => {
                    painter.add(egui::Shape::convex_polygon(
                        corners.to_vec(),
                        Color32::from_gray(0xEC),
                        egui::Stroke::NONE,
                    ));
                }
            }
        }
    }

    /// Zeichnet ein einzelnes Bild (z. B. in einer Sticker-Vorschau) mit den
    /// Bilddaten `asset`; solange es dekodiert wird, eine graue Fläche.
    pub(crate) fn paint_image(
        &mut self,
        painter: &egui::Painter,
        asset: Option<&ink_core::asset::Asset>,
        img: &ImageItem,
        corners: [Pos2; 4],
    ) {
        match self.texture_of(painter.ctx(), asset, &img.asset) {
            Some(Entry::Ready(tex)) => paint_quad(painter, tex.id(), img, corners),
            _ => {
                painter.add(egui::Shape::convex_polygon(
                    corners.to_vec(),
                    Color32::from_gray(0xEC),
                    egui::Stroke::new(1.0, Color32::from_gray(0xC8)),
                ));
            }
        }
    }

    /// Die vollständige (unbeschnittene) Fläche eines Bildes halbtransparent
    /// zeichnen – als Hilfe beim Zuschneiden.
    pub(crate) fn paint_uncropped(
        &mut self,
        painter: &egui::Painter,
        doc: &Document,
        img: &ImageItem,
        to_screen: impl Fn(Point) -> Pos2,
    ) {
        let full = img.with_crop(ImageItem::FULL);
        let corners = full.corners().map(to_screen);
        if let Some(Entry::Ready(tex)) = self.texture(painter.ctx(), doc, &img.asset) {
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uv = [
                pos2(0.0, 0.0),
                pos2(1.0, 0.0),
                pos2(1.0, 1.0),
                pos2(0.0, 1.0),
            ];
            for (p, t) in corners.iter().zip(uv) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *p,
                    uv: t,
                    color: Color32::from_white_alpha(90),
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}

fn paint_quad(painter: &egui::Painter, tex: egui::TextureId, img: &ImageItem, corners: [Pos2; 4]) {
    let [u0, v0, u1, v1] = img.crop;
    let uv = [pos2(u0, v0), pos2(u1, v0), pos2(u1, v1), pos2(u0, v1)];
    let mut mesh = egui::Mesh::with_texture(tex);
    for (p, t) in corners.iter().zip(uv) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *p,
            uv: t,
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        let mut out = Vec::new();
        assert!(
            img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
                .is_ok()
        );
        out
    }

    #[test]
    fn png_is_embedded_unchanged_and_bmp_converted() {
        let data = png(30, 20);
        let p = prepare(data.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((p.kind, p.px), (AssetKind::Png, [30, 20]));
        assert_eq!(p.data, data);

        let img = image::RgbaImage::from_pixel(7, 5, image::Rgba([1, 2, 3, 255]));
        let mut bmp = Vec::new();
        assert!(
            img.write_to(&mut Cursor::new(&mut bmp), image::ImageFormat::Bmp)
                .is_ok()
        );
        let p = prepare(bmp).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((p.kind, p.px), (AssetKind::Png, [7, 5]));
        assert!(AssetKind::sniff_image(&p.data) == Some(AssetKind::Png));

        assert!(prepare(b"kein Bild".to_vec()).is_err());
    }

    /// Hochkantfoto wie vom Handy: quer gespeichert, EXIF sagt „90° drehen“.
    #[test]
    fn rotated_phone_photos_are_set_upright() {
        // Links rot, rechts blau.
        let img = image::RgbImage::from_fn(64, 32, |x, _| {
            image::Rgb(if x < 32 { [220, 0, 0] } else { [0, 0, 220] })
        });
        let mut plain = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut plain, 95);
        assert!(img.write_with_encoder(enc).is_ok());
        // Ohne EXIF unverändert.
        let p = prepare(plain.clone()).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((p.px, &p.data), ([64, 32], &plain));

        // APP1 mit einem einzigen Eintrag: Orientierung (0x0112) = 6.
        let mut app1 = b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01".to_vec();
        app1.extend([0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0, 0, 0, 0, 0]);
        let len = u16::try_from(app1.len() + 2).unwrap_or(0).to_be_bytes();
        let mut turned = plain[..2].to_vec();
        turned.extend([0xFF, 0xE1, len[0], len[1]]);
        turned.extend(&app1);
        turned.extend(&plain[2..]);
        let p = prepare(turned).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((p.kind, p.px), (AssetKind::Jpeg, [32, 64]));
        let up = image::load_from_memory(&p.data).map(|i| i.to_rgb8());
        let up = up.unwrap_or_else(|e| panic!("{e}"));
        // Im Uhrzeigersinn gedreht: links (rot) ist jetzt oben.
        assert!(up.get_pixel(16, 8).0[0] > 150 && up.get_pixel(16, 56).0[2] > 150);
    }

    #[test]
    fn unused_images_are_freed_first() {
        // Frame 9: Bild 1 wird gerade gezeigt, 2 ist am längsten unbenutzt.
        let sizes = [(5, 100), (9, 100), (3, 100)];
        assert!(to_evict(&sizes, 9, 300).is_empty());
        assert_eq!(to_evict(&sizes, 9, 250), vec![2]);
        assert_eq!(to_evict(&sizes, 9, 0), vec![2, 0], "Sichtbares bleibt");
    }

    #[test]
    fn clipboard_image_becomes_png_and_large_images_shrink() {
        let ci = ColorImage::new([3, 2], vec![Color32::RED; 6]);
        let p = prepare_color_image(&ci).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p.px, [3, 2]);
        let big = png(5000, 10);
        let t = decode_for_texture(&big).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(t.resolution()[0], 4096);
    }
}
