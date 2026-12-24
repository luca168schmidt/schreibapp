//! Zoom-Box: vergrößerte Schreibzone unten auf der Fläche. Ein Rahmen auf der
//! Seite zeigt den Bereich; was im Feld geschrieben wird, landet (in
//! Seitenkoordinaten zurückgerechnet) im Rahmen. Der Rahmen wandert beim
//! Schreiben nach rechts und am Zeilenende in die nächste Zeile.

use super::{InputSource, SchreibApp};
use crate::canvas::PageSlot;
use crate::settings::Tool;
use egui::{Color32, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use ink_core::Point;
use ink_render::{CanvasFrame, PageDraw, PageView};

/// Schreibt man rechts von diesem Anteil der Rahmenbreite, wandert der Rahmen.
pub(crate) const ADVANCE_AT: f32 = 0.7;
/// Nach dem Weiterwandern steht das Strichende bei diesem Anteil.
pub(crate) const KEEP_AT: f32 = 0.3;
/// Am rechten Seitenrand: Schreiben rechts von diesem Anteil beginnt die nächste Zeile.
pub(crate) const WRAP_AT: f32 = 0.9;
/// Zeilenvorschub in Rahmenhöhen.
pub(crate) const LINE_STEP: f32 = 0.5;
/// Vergrößerung (Feld gegenüber der Ansicht): Grenzen und Voreinstellung.
pub(crate) const MAG_RANGE: std::ops::RangeInclusive<f32> = 1.5..=6.0;
const DEFAULT_MAG: f32 = 2.5;
/// Breite des Randes, an dem der Rahmen auf der Seite gezogen wird (Bildschirmpunkte).
const GRIP: f32 = 12.0;
/// Oberfläche für den Renderer (≠ 0 = Hauptfläche, Miniaturen nutzen ungerade IDs).
const SURFACE: u64 = 2;

/// Rahmen auf der Seite (reine Geometrie, testbar).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ZoomFrame {
    pub page: usize,
    /// Obere linke Ecke in Seitenpunkten.
    pub min: Point,
    /// Höhe in Seitenpunkten (die Breite folgt aus dem Seitenverhältnis des Felds).
    pub h: f32,
    /// Zeilenanfang (x) für den Zeilenumbruch.
    pub line_start: f32,
}

/// Was nach einem Strich mit dem Rahmen geschah.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Advance {
    Stay,
    Right,
    NextLine,
}

impl ZoomFrame {
    /// Bildschirmpunkte im Feld je Seitenpunkt.
    #[must_use]
    pub(crate) fn scale(&self, panel: Vec2) -> f32 {
        panel.y / self.h.max(1.0)
    }

    #[must_use]
    pub(crate) fn width(&self, panel: Vec2) -> f32 {
        panel.x / self.scale(panel)
    }

    /// Feldpunkt → Seitenpunkt.
    #[must_use]
    pub(crate) fn to_page(self, panel: Rect, screen: Pos2) -> Point {
        let s = self.scale(panel.size());
        Point::new(
            self.min.x + (screen.x - panel.min.x) / s,
            self.min.y + (screen.y - panel.min.y) / s,
        )
    }

    /// Seitenpunkt → Feldpunkt.
    #[must_use]
    pub(crate) fn to_panel(self, panel: Rect, p: Point) -> Pos2 {
        let s = self.scale(panel.size());
        pos2(
            panel.min.x + (p.x - self.min.x) * s,
            panel.min.y + (p.y - self.min.y) * s,
        )
    }

    /// Rahmen innerhalb der Seite halten (Breite/Höhe höchstens Seitengröße).
    pub(crate) fn clamp(&mut self, page: (f32, f32), panel: Vec2) {
        let (pw, ph) = page;
        // Die Breite darf die Seite nicht übersteigen.
        let max_h = pw * panel.y / panel.x.max(1.0);
        self.h = self.h.min(max_h).min(ph).max(4.0);
        let w = self.width(panel);
        self.min.x = self.min.x.clamp(0.0, (pw - w).max(0.0));
        self.min.y = self.min.y.clamp(0.0, (ph - self.h).max(0.0));
        self.line_start = self.line_start.clamp(0.0, (pw - w).max(0.0));
    }

    /// Nach einem Strich, der bis `right` (Seiten-x) reicht: weiterwandern.
    pub(crate) fn advance(&mut self, right: f32, page: (f32, f32), panel: Vec2) -> Advance {
        let w = self.width(panel);
        let max_x = (page.0 - w).max(0.0);
        if self.min.x >= max_x - 0.5 {
            // Am Seitenrand: erst ganz rechts beginnt die nächste Zeile.
            if right <= self.min.x + w * WRAP_AT {
                return Advance::Stay;
            }
            self.min.x = self.line_start;
            self.min.y = (self.min.y + self.h * LINE_STEP).min((page.1 - self.h).max(0.0));
            return Advance::NextLine;
        }
        if right <= self.min.x + w * ADVANCE_AT {
            return Advance::Stay;
        }
        self.min.x = (right - w * KEEP_AT).clamp(self.min.x, max_x);
        Advance::Right
    }

    /// Manueller Zeilenumbruch.
    pub(crate) fn next_line(&mut self, page: (f32, f32), panel: Vec2) {
        self.min.x = self.line_start;
        self.min.y += self.h * LINE_STEP;
        self.clamp(page, panel);
    }
}

/// Fläche des Felds unten auf der Zeichenfläche.
#[must_use]
pub(crate) fn panel_rect(canvas: Rect) -> Rect {
    let h = (canvas.height() * 0.3).clamp(140.0, 300.0);
    let margin = 12.0;
    // Platz rechts für die Bedienknöpfe.
    let controls = 104.0;
    Rect::from_min_max(
        pos2(canvas.min.x + margin, canvas.max.y - margin - h),
        pos2(canvas.max.x - margin - controls, canvas.max.y - margin),
    )
}

/// Rahmen auf der Seite in Bildschirmkoordinaten der Fläche.
fn frame_screen(
    camera: &crate::canvas::Camera,
    canvas: Rect,
    slot: &PageSlot,
    f: &ZoomFrame,
    panel: Vec2,
) -> Rect {
    let w = f.width(panel);
    let o = slot.rect.min;
    Rect::from_min_max(
        camera.doc_to_screen(canvas, o + vec2(f.min.x, f.min.y)),
        camera.doc_to_screen(canvas, o + vec2(f.min.x + w, f.min.y + f.h)),
    )
}

/// Verschiebung der Ansicht, damit `r` in `visible` liegt (oben/links hat Vorrang,
/// wenn `r` größer ist).
#[must_use]
pub(crate) fn follow_delta(r: Rect, visible: Rect) -> Vec2 {
    let axis = |lo: f32, hi: f32, vlo: f32, vhi: f32| {
        if lo < vlo || hi - lo > vhi - vlo {
            vlo - lo
        } else if hi > vhi {
            vhi - hi
        } else {
            0.0
        }
    };
    vec2(
        axis(r.min.x, r.max.x, visible.min.x, visible.max.x),
        axis(r.min.y, r.max.y, visible.min.y, visible.max.y),
    )
}

/// Laufendes Ziehen des Rahmens auf der Seite.
struct FrameDrag {
    source: InputSource,
    pointer_id: u64,
    /// Abstand Zeiger → Rahmenecke in Seitenpunkten.
    grab: Point,
}

/// Zustand der Zoom-Box (nur Sitzung).
pub(crate) struct ZoomBox {
    pub(crate) frame: ZoomFrame,
    /// Zeiger, der gerade im Feld schreibt/radiert.
    writing: Option<(InputSource, u64)>,
    drag: Option<FrameDrag>,
    /// Feld des letzten Frames.
    panel: Rect,
    /// Ansicht so verschieben, dass der Rahmen sichtbar ist (nach dem Weiterwandern).
    follow: bool,
}

impl SchreibApp {
    pub(crate) fn zoom_box_active(&self) -> bool {
        self.zoom_box.is_some()
    }

    /// Zoom-Box ein-/ausschalten. Der Rahmen beginnt links oben im sichtbaren
    /// Teil der aktuellen Seite.
    pub(crate) fn toggle_zoom_box(&mut self) {
        if self.zoom_box.take().is_some() {
            return;
        }
        self.commit_stroke();
        self.end_erase();
        let canvas = self.last_canvas;
        let panel = panel_rect(canvas);
        let slots = self.tab.slots();
        let page = self.tab.current_page;
        let (Some(slot), Some(p)) = (slots.get(page), self.tab.doc.pages.get(page)) else {
            return;
        };
        let size = p.size.dimensions();
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let top = self.tab.camera.page_point(canvas, slot, canvas.min).y;
        let x0 = size.0 * 0.06;
        let mut frame = ZoomFrame {
            page,
            min: Point::new(x0, top.max(0.0) + 40.0 / zoom),
            h: panel.height() / (DEFAULT_MAG * zoom),
            line_start: x0,
        };
        frame.clamp(size, panel.size());
        self.zoom_box = Some(ZoomBox {
            frame,
            writing: None,
            drag: None,
            panel,
            follow: true,
        });
    }

    fn zoom_page_size(&self) -> Option<(f32, f32)> {
        let z = self.zoom_box.as_ref()?;
        Some(self.tab.doc.pages.get(z.frame.page)?.size.dimensions())
    }

    /// Stift/Maus setzt auf: im Feld schreiben/radieren (`Write` mit Seitenpunkt),
    /// Rahmen am Rand greifen (`Ignored`, das Ziehen läuft hier) oder `Outside`.
    pub(super) fn zoom_down(
        &mut self,
        canvas: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        source: InputSource,
        pointer_id: u64,
    ) -> ZoomDown {
        // Ein liegengebliebener Zustand (verlorenes Abheben) gilt nicht weiter.
        if let Some(z) = &mut self.zoom_box {
            z.writing = None;
            z.drag = None;
        }
        let Some(z) = &self.zoom_box else {
            return ZoomDown::Outside;
        };
        if z.panel.contains(screen) {
            let tool = self.settings.tool;
            if !matches!(tool, Tool::Pen | Tool::Eraser) {
                return ZoomDown::Ignored;
            }
            let pt = z.frame.to_page(z.panel, screen);
            let page = z.frame.page;
            if let Some(z) = &mut self.zoom_box {
                z.writing = Some((source, pointer_id));
            }
            return ZoomDown::Write(page, pt);
        }
        // Rahmen am Rand greifen.
        let Some(slot) = slots.get(z.frame.page) else {
            return ZoomDown::Outside;
        };
        let r = self.zoom_frame_screen(canvas, slot);
        let near_edge = r.expand(GRIP * 0.5).contains(screen) && !r.shrink(GRIP).contains(screen);
        if near_edge {
            let pt = self.tab.camera.page_point(canvas, slot, screen);
            let grab = Point::new(pt.x - z.frame.min.x, pt.y - z.frame.min.y);
            if let Some(z) = &mut self.zoom_box {
                z.drag = Some(FrameDrag {
                    source,
                    pointer_id,
                    grab,
                });
            }
            return ZoomDown::Ignored;
        }
        ZoomDown::Outside
    }

    /// Schreibt dieser Zeiger im Feld? Dann der Seitenpunkt zu `screen`.
    pub(super) fn zoom_point(
        &self,
        source: InputSource,
        pointer_id: u64,
        screen: Pos2,
    ) -> Option<Point> {
        let z = self.zoom_box.as_ref()?;
        (z.writing == Some((source, pointer_id))).then(|| z.frame.to_page(z.panel, screen))
    }

    /// Vergrößerung beim Schreiben im Feld (für Glättung und Punktabstand), sonst 1.
    pub(super) fn zoom_writing_factor(&self) -> f32 {
        match &self.zoom_box {
            Some(z) if z.writing.is_some() => {
                (z.frame.scale(z.panel.size()) / self.tab.camera.zoom.max(f32::EPSILON)).max(1.0)
            }
            _ => 1.0,
        }
    }

    pub(super) fn zoom_dragging(&self, source: InputSource, pointer_id: u64) -> bool {
        self.zoom_box
            .as_ref()
            .and_then(|z| z.drag.as_ref())
            .is_some_and(|d| d.source == source && d.pointer_id == pointer_id)
    }

    pub(super) fn zoom_drag_move(&mut self, canvas: Rect, slots: &[PageSlot], screen: Pos2) {
        let size = self.zoom_page_size();
        let Some(z) = &mut self.zoom_box else {
            return;
        };
        let (Some(d), Some(slot), Some(size)) = (&z.drag, slots.get(z.frame.page), size) else {
            return;
        };
        let pt = self.tab.camera.page_point(canvas, slot, screen);
        z.frame.min = Point::new(pt.x - d.grab.x, pt.y - d.grab.y);
        z.frame.line_start = z.frame.min.x;
        z.frame.clamp(size, z.panel.size());
    }

    pub(super) fn zoom_drag_up(&mut self) {
        if let Some(z) = &mut self.zoom_box {
            z.drag = None;
        }
    }

    /// Schreiben im Feld endet: Strich übernehmen, dann den Rahmen weiterschieben.
    pub(super) fn zoom_commit_stroke(&mut self) {
        let right = self.active.as_ref().and_then(|a| {
            let z = self.zoom_box.as_ref()?;
            (z.writing.is_some() && a.page == z.frame.page && !a.stroke.points.is_empty())
                .then(|| a.stroke.bounds().max.x)
        });
        self.commit_stroke();
        let size = self.zoom_page_size();
        if let Some(z) = &mut self.zoom_box {
            z.writing = None;
            if let (Some(right), Some(size)) = (right, size)
                && z.frame.advance(right, size, z.panel.size()) != Advance::Stay
            {
                z.follow = true;
            }
        }
    }

    /// Radieren im Feld endet.
    pub(super) fn zoom_end_writing(&mut self) {
        if let Some(z) = &mut self.zoom_box {
            z.writing = None;
        }
    }

    fn zoom_frame_screen(&self, canvas: Rect, slot: &PageSlot) -> Rect {
        let Some(z) = &self.zoom_box else {
            return Rect::NOTHING;
        };
        frame_screen(&self.tab.camera, canvas, slot, &z.frame, z.panel.size())
    }

    /// Rahmen auf der Seite, Feld mit vergrößerter Seite und Bedienknöpfe.
    /// Läuft nach dem Zeichnen der Fläche (liegt darüber).
    pub(super) fn zoom_box_ui(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        canvas: Rect,
        slots: &[PageSlot],
        wet: Option<(usize, std::sync::Arc<ink_core::tessellate::LayeredMesh>)>,
    ) {
        let panel = panel_rect(canvas);
        let size = self.zoom_page_size();
        let Some(z) = &mut self.zoom_box else {
            return;
        };
        let Some(size) = size else {
            self.zoom_box = None;
            return;
        };
        // Feldgröße folgt dem Fenster; nicht während eines Strichs.
        if z.writing.is_none() {
            z.panel = panel;
            z.frame.clamp(size, panel.size());
        }
        let panel = z.panel;
        let frame = z.frame;
        let Some(slot) = slots.get(frame.page) else {
            return;
        };
        // Nach dem Weiterwandern: Ansicht nachführen, damit der Rahmen über dem
        // Feld sichtbar bleibt (einmalig, nicht während eines Strichs).
        if z.follow && z.writing.is_none() && z.drag.is_none() {
            z.follow = false;
            let r = frame_screen(&self.tab.camera, canvas, slot, &frame, panel.size());
            let visible = Rect::from_min_max(
                canvas.min + vec2(8.0, 8.0),
                pos2(canvas.max.x - 8.0, panel.min.y - 8.0),
            );
            let d = follow_delta(r, visible);
            if d != Vec2::ZERO {
                self.tab.camera.offset += d;
                ctx.request_repaint();
            }
        }
        let accent = crate::theme::accent();
        // Rahmen auf der Seite.
        let r = self.zoom_frame_screen(canvas, slot);
        painter.rect_filled(r, 3.0, accent.gamma_multiply(0.06));
        painter.rect_stroke(r, 3.0, Stroke::new(2.0, accent), egui::StrokeKind::Middle);

        // Feld: Papier, PDF, Linien, Bilder, Striche, Text – vergrößert.
        let Some(page) = self.tab.doc.pages.get(frame.page) else {
            return;
        };
        let s = frame.scale(panel.size());
        let page_screen = Rect::from_min_size(
            frame.to_panel(panel, Point::ZERO),
            vec2(size.0 * s, size.1 * s),
        );
        let pp = painter.with_clip_rect(panel.intersect(canvas));
        let pal = crate::theme::palette(ctx);
        pp.rect_filled(panel.expand(1.0), 8.0, Color32::from_black_alpha(40));
        let paper = page.background.paper_color();
        pp.rect_filled(panel, 6.0, Color32::from_rgb(paper.r, paper.g, paper.b));
        self.pdf.paint_page(
            &pp,
            &self.tab.doc,
            page,
            crate::pdf_view::OnScreen {
                screen: page_screen,
                clip: panel,
                zoom: s,
                ppp: ctx.pixels_per_point(),
                priority: 1,
            },
        );
        let visible = ink_core::Rect::new(
            frame.min,
            Point::new(
                frame.min.x + frame.width(panel.size()),
                frame.min.y + frame.h,
            ),
        );
        crate::pages_ui::paint_paper(&pp, page.background.template(), size, page_screen, visible);
        let origin = page_screen.min;
        self.images
            .paint_page(&pp, &self.tab.doc, page, |p: Point| {
                Pos2::new(origin.x + p.x * s, origin.y + p.y * s)
            });
        if self.renderer_ok {
            let chunks = self.page_chunks(frame.page);
            let view = PageView {
                origin: [origin.x - panel.min.x, origin.y - panel.min.y],
                zoom: s,
            };
            let wet = wet
                .filter(|(p, _)| *p == frame.page)
                .map(|(_, m)| (m, view));
            let f = CanvasFrame {
                surface: SURFACE,
                frame_nr: ctx.cumulative_pass_nr(),
                canvas_size: [panel.width(), panel.height()],
                pages: vec![PageDraw { chunks, view }],
                wet,
                prepared_at: None,
            };
            pp.add(f.into_paint_callback(panel));
        }
        let skip = self.editing_text_id();
        if let Some(page) = self.tab.doc.pages.get(frame.page) {
            super::text::paint_page_text(
                &pp,
                page,
                s,
                skip,
                Some(&self.revealed_tapes),
                |p: Point| Pos2::new(origin.x + p.x * s, origin.y + p.y * s),
            );
        }
        // Markierung „hier wandert der Rahmen weiter“.
        let x = panel.min.x + panel.width() * ADVANCE_AT;
        pp.line_segment(
            [pos2(x, panel.min.y + 6.0), pos2(x, panel.max.y - 6.0)],
            Stroke::new(1.0, accent.gamma_multiply(0.35)),
        );
        painter.rect_stroke(
            panel,
            6.0,
            Stroke::new(1.5, accent),
            egui::StrokeKind::Outside,
        );
        self.zoom_controls(ctx, pal, panel, s);
    }

    /// Knöpfe rechts neben dem Feld: Vergrößerung, Rahmen bewegen, Zeile, Schließen.
    fn zoom_controls(
        &mut self,
        ctx: &egui::Context,
        pal: &crate::theme::Palette,
        panel: Rect,
        scale: f32,
    ) {
        let size = self.zoom_page_size();
        let zoom = self.tab.camera.zoom.max(f32::EPSILON);
        let mut close = false;
        egui::Area::new(egui::Id::unique("zoom_box_knoepfe"))
            .fixed_pos(pos2(panel.max.x + 6.0, panel.min.y))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                crate::theme::float_frame(pal)
                    .inner_margin(egui::Margin::same(4))
                    .show(ui, |ui| {
                        let Some(z) = &mut self.zoom_box else {
                            return;
                        };
                        let Some(size) = size else {
                            return;
                        };
                        let btn = |ui: &mut egui::Ui, t: &str, tip: &str| {
                            ui.add(egui::Button::new(t).min_size(vec2(40.0, 30.0)))
                                .on_hover_text(tip)
                                .clicked()
                        };
                        let ps = z.panel.size();
                        let mag = scale / zoom;
                        let set_mag = |f: &mut ZoomFrame, m: f32| {
                            let m = m.clamp(*MAG_RANGE.start(), *MAG_RANGE.end());
                            f.h = ps.y / (m * zoom);
                            f.clamp(size, ps);
                        };
                        let mut moved = false;
                        egui::Grid::new("zoom_box_raster")
                            .spacing(vec2(4.0, 4.0))
                            .show(ui, |ui| {
                                if btn(ui, "×", "Zoom-Box schließen") {
                                    close = true;
                                }
                                ui.centered_and_justified(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}×",
                                            crate::theme::decimal(mag, 1)
                                        ))
                                        .small(),
                                    )
                                    .on_hover_text("Vergrößerung");
                                });
                                ui.end_row();
                                if btn(ui, "−", "Weniger vergrößern") {
                                    set_mag(&mut z.frame, mag / 1.25);
                                    moved = true;
                                }
                                if btn(ui, "+", "Stärker vergrößern") {
                                    set_mag(&mut z.frame, mag * 1.25);
                                    moved = true;
                                }
                                ui.end_row();
                                if btn(ui, "◀", "Rahmen nach links") {
                                    z.frame.min.x -= z.frame.width(ps) * 0.5;
                                    z.frame.line_start = z.frame.min.x;
                                    z.frame.clamp(size, ps);
                                    moved = true;
                                }
                                if btn(ui, "▶", "Rahmen nach rechts") {
                                    z.frame.min.x += z.frame.width(ps) * 0.5;
                                    z.frame.clamp(size, ps);
                                    moved = true;
                                }
                                ui.end_row();
                                if btn(ui, "↵", "Nächste Zeile") {
                                    z.frame.next_line(size, ps);
                                    moved = true;
                                }
                                ui.end_row();
                            });
                        if moved {
                            z.follow = true;
                        }
                    });
            });
        if close {
            self.zoom_box = None;
        }
    }
}

/// Ergebnis von [`SchreibApp::zoom_down`].
pub(super) enum ZoomDown {
    /// Nicht die Zoom-Box betroffen: normal weiter.
    Outside,
    /// Eingabe verbraucht (Rahmen ziehen oder Werkzeug im Feld nicht möglich).
    Ignored,
    /// Im Feld schreiben/radieren: Seite und Seitenpunkt.
    Write(usize, Point),
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: (f32, f32) = (600.0, 800.0);

    fn frame() -> ZoomFrame {
        ZoomFrame {
            page: 0,
            min: Point::new(50.0, 100.0),
            h: 50.0,
            line_start: 50.0,
        }
    }

    fn panel() -> Rect {
        // 400 × 100 Punkte, Maßstab 2 → Rahmen 200 × 50 Seitenpunkte.
        Rect::from_min_size(pos2(10.0, 500.0), vec2(400.0, 100.0))
    }

    #[test]
    fn panel_and_page_coordinates_roundtrip() {
        let f = frame();
        let p = panel();
        assert_eq!(f.scale(p.size()), 2.0);
        assert_eq!(f.width(p.size()), 200.0);
        assert_eq!(f.to_page(p, p.min), Point::new(50.0, 100.0));
        assert_eq!(f.to_page(p, p.max), Point::new(250.0, 150.0));
        let q = Point::new(123.0, 140.0);
        let back = f.to_page(p, f.to_panel(p, q));
        assert!((back.x - q.x).abs() < 1e-4 && (back.y - q.y).abs() < 1e-4);
    }

    #[test]
    fn frame_advances_right_then_wraps_to_next_line() {
        let mut f = frame();
        let ps = panel().size();
        // Links im Rahmen geschrieben: bleibt.
        assert_eq!(f.advance(150.0, PAGE, ps), Advance::Stay);
        // Rechts davon: Strichende landet bei 30 %.
        assert_eq!(f.advance(200.0, PAGE, ps), Advance::Right);
        assert_eq!(f.min.x, 200.0 - 200.0 * KEEP_AT);
        // Weiter bis zum Seitenrand (Rahmen höchstens bis 600 − 200).
        assert_eq!(f.advance(590.0, PAGE, ps), Advance::Right);
        assert_eq!(f.min.x, 400.0);
        // Am Rand: erst ganz rechts geschrieben → nächste Zeile am Zeilenanfang.
        assert_eq!(f.advance(500.0, PAGE, ps), Advance::Stay);
        assert_eq!(f.advance(590.0, PAGE, ps), Advance::NextLine);
        assert_eq!(f.min, Point::new(50.0, 100.0 + 50.0 * LINE_STEP));
    }

    #[test]
    fn view_follows_frame_above_panel() {
        let vis = Rect::from_min_max(pos2(0.0, 0.0), pos2(500.0, 300.0));
        let inside = Rect::from_min_size(pos2(10.0, 10.0), vec2(100.0, 50.0));
        assert_eq!(follow_delta(inside, vis), Vec2::ZERO);
        // Unter dem sichtbaren Bereich (hinter dem Feld): nach oben schieben.
        let below = Rect::from_min_size(pos2(10.0, 280.0), vec2(100.0, 50.0));
        assert_eq!(follow_delta(below, vis), vec2(0.0, -30.0));
        // Links außerhalb: nach rechts schieben.
        let left = Rect::from_min_size(pos2(-40.0, 10.0), vec2(100.0, 50.0));
        assert_eq!(follow_delta(left, vis), vec2(40.0, 0.0));
        // Größer als der Bereich: obere Kante sichtbar.
        let tall = Rect::from_min_size(pos2(10.0, 100.0), vec2(100.0, 400.0));
        assert_eq!(follow_delta(tall, vis), vec2(0.0, -100.0));
    }

    #[test]
    fn frame_stays_on_page() {
        let ps = panel().size();
        let mut f = frame();
        f.min = Point::new(-30.0, 790.0);
        f.clamp(PAGE, ps);
        assert_eq!(f.min, Point::new(0.0, 750.0));
        // Zu groß für die Seite: Höhe so, dass die Breite passt.
        f.h = 1000.0;
        f.clamp(PAGE, ps);
        assert_eq!(f.width(ps), 600.0);
        // Am Seitenende bleibt der Zeilenvorschub auf der Seite.
        let mut f = frame();
        f.min.y = 780.0;
        f.next_line(PAGE, ps);
        assert_eq!(f.min.y, 750.0);
    }
}
