//! Hauptfenster der Schreibapp (Meilenstein 1: eine Schreibfläche, Stift, Speichern/Laden).

use crate::canvas::{self, Camera, PageSlot};
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use ink_core::document::Item;
use ink_core::id::PageId;
use ink_core::tessellate::{self, Mesh, TessOptions};
use ink_core::{Document, Rgba, Stroke, StrokePoint, StrokeStyle};
use ink_input::{PenInput, PenPhase, PenSample};
use ink_render::{CanvasFrame, CanvasRenderer, PageDraw, PageView};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Mindestabstand zweier Strichpunkte in Bildschirm-Punkten.
const MIN_POINT_DISTANCE_SCREEN: f32 = 0.35;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputSource {
    /// Windows Pointer API (Druck, Neigung, Radierer).
    NativePen,
    /// Maus/Touchpad bzw. Stift über egui (ohne Neigung).
    Pointer,
}

struct ActiveStroke {
    page: usize,
    stroke: Stroke,
    source: InputSource,
    pointer_id: u32,
    start_ms: u32,
    started: Instant,
}

struct PageMesh {
    revision: u64,
    mesh: Arc<Mesh>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PendingAction {
    New,
    Open,
    Close,
}

#[derive(Default)]
struct DebugInfo {
    show: bool,
    last_sample: Option<PenSample>,
    sample_times: VecDeque<Instant>,
    last_frame: Option<Instant>,
    frame_ms: f32,
}

impl DebugInfo {
    fn record(&mut self, s: PenSample) {
        let now = Instant::now();
        self.last_sample = Some(s);
        self.sample_times.push_back(now);
        while self.sample_times.front().is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1)) {
            self.sample_times.pop_front();
        }
    }
}

pub struct SchreibApp {
    doc: Document,
    path: Option<PathBuf>,
    dirty: bool,
    camera: Camera,
    needs_fit: bool,
    style: StrokeStyle,
    pen: Option<PenInput>,
    pen_backend: String,
    active: Option<ActiveStroke>,
    meshes: HashMap<PageId, PageMesh>,
    next_revision: u64,
    renderer_ok: bool,
    touch_active: bool,
    pending: Option<PendingAction>,
    allow_close: bool,
    status: Option<(String, bool, Instant)>,
    window_title: String,
    debug: DebugInfo,
}

impl SchreibApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open_path: Option<PathBuf>) -> Self {
        let renderer_ok = match cc.wgpu_render_state.as_ref() {
            Some(rs) => {
                CanvasRenderer::register(rs);
                tracing::info!(adapter = ?rs.adapter.get_info().name, format = ?rs.target_format, "wgpu bereit");
                true
            }
            None => {
                tracing::error!("Kein wgpu-Renderer verfügbar – Striche können nicht gezeichnet werden");
                false
            }
        };

        let ctx = cc.egui_ctx.clone();
        let (pen, pen_backend) = match PenInput::attach(cc, Box::new(move || ctx.request_repaint())) {
            Ok(p) => (Some(p), "Windows Pointer API".to_owned()),
            Err(e) => {
                tracing::info!("Natives Stift-Backend nicht aktiv: {e}");
                (None, format!("egui-Zeiger ({e})"))
            }
        };

        let mut app = Self {
            doc: Document::default(),
            path: None,
            dirty: false,
            camera: Camera::default(),
            needs_fit: true,
            style: StrokeStyle::default(),
            pen,
            pen_backend,
            active: None,
            meshes: HashMap::new(),
            next_revision: 1,
            renderer_ok,
            touch_active: false,
            pending: None,
            allow_close: false,
            status: None,
            window_title: String::new(),
            debug: DebugInfo { show: true, ..Default::default() },
        };
        if let Some(path) = open_path {
            app.load(&path);
        }
        app
    }

    // ---------------------------------------------------------------- Dateien

    fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        let msg = msg.into();
        if error {
            tracing::error!("{msg}");
        } else {
            tracing::info!("{msg}");
        }
        self.status = Some((msg, error, Instant::now()));
    }

    fn reset_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.doc = doc;
        self.path = path;
        self.dirty = false;
        self.active = None;
        self.meshes.clear();
        self.needs_fit = true;
    }

    fn load(&mut self, path: &Path) {
        match ink_format::load(path) {
            Ok(doc) => {
                let name = path.display().to_string();
                self.reset_document(doc, Some(path.to_path_buf()));
                self.set_status(format!("Geöffnet: {name}"), false);
            }
            Err(e) => self.set_status(format!("Öffnen fehlgeschlagen: {e}"), true),
        }
    }

    fn open_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
            .pick_file();
        if let Some(path) = picked {
            self.load(&path);
        }
    }

    /// Speichert; fragt nach einem Pfad, wenn noch keiner bekannt ist oder `ask` gesetzt ist.
    /// Gibt `true` zurück, wenn gespeichert wurde.
    fn save(&mut self, ask: bool) -> bool {
        let path = match (&self.path, ask) {
            (Some(p), false) => p.clone(),
            _ => {
                let file_name = format!("{}.{}", self.doc.title, ink_format::EXTENSION);
                let Some(mut p) = rfd::FileDialog::new()
                    .add_filter("Schreibapp-Notiz", &[ink_format::EXTENSION])
                    .set_file_name(file_name)
                    .save_file()
                else {
                    return false;
                };
                if p.extension().is_none() {
                    p.set_extension(ink_format::EXTENSION);
                }
                p
            }
        };
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            self.doc.title = stem.to_owned();
        }
        match ink_format::save(&self.doc, &path) {
            Ok(()) => {
                self.set_status(format!("Gespeichert: {}", path.display()), false);
                self.path = Some(path);
                self.dirty = false;
                true
            }
            Err(e) => {
                self.set_status(format!("Speichern fehlgeschlagen: {e}"), true);
                false
            }
        }
    }

    fn request(&mut self, ctx: &egui::Context, action: PendingAction) {
        if self.dirty {
            self.pending = Some(action);
        } else {
            self.perform(ctx, action);
        }
    }

    fn perform(&mut self, ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.reset_document(Document::default(), None),
            PendingAction::Open => self.open_dialog(),
            PendingAction::Close => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    // ---------------------------------------------------------------- Striche

    fn page_mesh(&mut self, index: usize) -> Option<(u64, Arc<Mesh>)> {
        let page = self.doc.pages.get(index)?;
        let entry = self.meshes.entry(page.id).or_insert_with(|| {
            let mut mesh = Mesh::default();
            for item in page.visible_items() {
                let Item::Stroke(s) = item;
                tessellate::tessellate_stroke(&mut mesh, s, TessOptions::default());
            }
            let revision = self.next_revision;
            self.next_revision += 1;
            PageMesh { revision, mesh: Arc::new(mesh) }
        });
        Some((entry.revision, Arc::clone(&entry.mesh)))
    }

    fn begin_stroke(&mut self, page: usize, source: InputSource, pointer_id: u32, start_ms: u32, p: StrokePoint) {
        let mut stroke = Stroke::new(self.style.clone());
        stroke.push(p, 0.0);
        self.active = Some(ActiveStroke { page, stroke, source, pointer_id, start_ms, started: Instant::now() });
    }

    fn extend_stroke(&mut self, p: StrokePoint) {
        let min = MIN_POINT_DISTANCE_SCREEN / self.camera.zoom.max(f32::EPSILON);
        if let Some(a) = &mut self.active {
            a.stroke.push(p, min);
        }
    }

    fn commit_stroke(&mut self) {
        let Some(active) = self.active.take() else { return };
        if active.stroke.points.is_empty() {
            return;
        }
        let Some(page) = self.doc.pages.get_mut(active.page) else { return };
        // Mesh inkrementell erweitern statt die ganze Seite neu zu tessellieren.
        if let Some(entry) = self.meshes.get_mut(&page.id) {
            tessellate::tessellate_stroke(Arc::make_mut(&mut entry.mesh), &active.stroke, TessOptions::default());
            entry.revision = self.next_revision;
            self.next_revision += 1;
        }
        page.active_layer_mut().items.push(Item::Stroke(active.stroke));
        self.dirty = true;
    }

    // ---------------------------------------------------------------- Eingabe

    fn handle_native_pen(&mut self, ctx: &egui::Context, canvas_rect: Rect, slots: &[PageSlot]) {
        let Some(pen) = &self.pen else { return };
        let ppp = ctx.pixels_per_point();
        pen.set_capture_rect(Some([
            canvas_rect.min.x * ppp,
            canvas_rect.min.y * ppp,
            canvas_rect.max.x * ppp,
            canvas_rect.max.y * ppp,
        ]));
        let samples: Vec<PenSample> = pen.drain().collect();
        for s in samples {
            self.debug.record(s);
            let screen = Pos2::new(s.pos_px[0] / ppp, s.pos_px[1] / ppp);
            match s.phase {
                PenPhase::Down => {
                    self.commit_stroke();
                    // Radieren folgt in Meilenstein 3; die Rückseite zeichnet nicht.
                    if s.eraser {
                        continue;
                    }
                    if let Some((page, pt)) = self.camera.hit_page(canvas_rect, slots, screen) {
                        let p = to_stroke_point(pt, &s, 0);
                        self.begin_stroke(page, InputSource::NativePen, s.pointer_id, s.time_ms, p);
                    }
                }
                PenPhase::Move | PenPhase::Up | PenPhase::Cancel => {
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::NativePen || a.pointer_id != s.pointer_id {
                        continue;
                    }
                    if s.phase == PenPhase::Move
                        && let Some(slot) = slots.get(a.page)
                    {
                        let pt = self.camera.page_point(canvas_rect, slot, screen);
                        let p = to_stroke_point(pt, &s, s.time_ms.wrapping_sub(a.start_ms));
                        self.extend_stroke(p);
                    }
                    if s.phase != PenPhase::Move {
                        self.commit_stroke();
                    }
                }
                PenPhase::Hover | PenPhase::Leave => {}
            }
        }
    }

    /// Maus, Touchpad und (auf anderen Systemen) Stift über egui.
    fn handle_pointer(&mut self, ctx: &egui::Context, canvas_rect: Rect, slots: &[PageSlot], response: &egui::Response) {
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Touch { phase, .. } => match phase {
                    egui::TouchPhase::Start | egui::TouchPhase::Move => self.touch_active = true,
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => self.touch_active = false,
                },
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } => {
                    if pressed {
                        if self.touch_active || self.active.is_some() || !canvas_rect.contains(pos) {
                            continue;
                        }
                        if let Some((page, pt)) = self.camera.hit_page(canvas_rect, slots, pos) {
                            self.begin_stroke(page, InputSource::Pointer, 0, 0, StrokePoint::new(pt.x, pt.y, 1.0));
                        }
                    } else if self.active.as_ref().is_some_and(|a| a.source == InputSource::Pointer) {
                        self.commit_stroke();
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::Pointer {
                        continue;
                    }
                    if let Some(slot) = slots.get(a.page) {
                        let pt = self.camera.page_point(canvas_rect, slot, pos);
                        let mut p = StrokePoint::new(pt.x, pt.y, 1.0);
                        p.t_ms = u32::try_from(a.started.elapsed().as_millis()).unwrap_or(u32::MAX);
                        self.extend_stroke(p);
                    }
                }
                egui::Event::PointerGone
                    if self.active.as_ref().is_some_and(|a| a.source == InputSource::Pointer) =>
                {
                    self.commit_stroke();
                }
                _ => {}
            }
        }

        // Finger: verschieben statt schreiben.
        if self.touch_active && response.dragged() {
            self.camera.offset += response.drag_delta();
        }
    }

    fn handle_navigation(&mut self, ctx: &egui::Context, canvas_rect: Rect, response: &egui::Response) {
        if !response.contains_pointer() && !self.touch_active {
            return;
        }
        let (zoom, scroll, hover, multi) = ctx.input(|i| (i.zoom_delta(), i.smooth_scroll_delta(), i.pointer.hover_pos(), i.multi_touch()));
        if (zoom - 1.0).abs() > f32::EPSILON {
            let anchor = multi.map(|m| m.center_pos).or(hover).unwrap_or(canvas_rect.center());
            self.camera.zoom_around(canvas_rect, anchor, zoom);
        }
        if let Some(m) = multi {
            self.camera.offset += m.translation_delta;
        }
        self.camera.offset += scroll;
    }

    // ---------------------------------------------------------------- Darstellung

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Neu").on_hover_text("Strg+N").clicked() {
                self.request(&ctx, PendingAction::New);
            }
            if ui.button("Öffnen …").on_hover_text("Strg+O").clicked() {
                self.request(&ctx, PendingAction::Open);
            }
            if ui.button("Speichern").on_hover_text("Strg+S").clicked() {
                self.save(false);
            }
            if ui.button("Speichern unter …").on_hover_text("Strg+Umschalt+S").clicked() {
                self.save(true);
            }
            ui.separator();

            let mut c = Color32::from_rgba_unmultiplied(
                self.style.color.r,
                self.style.color.g,
                self.style.color.b,
                self.style.color.a,
            );
            if ui.color_edit_button_srgba(&mut c).changed() {
                let [r, g, b, a] = c.to_srgba_unmultiplied();
                self.style.color = Rgba::with_alpha(r, g, b, a);
            }
            ui.label("Breite");
            ui.add(egui::Slider::new(&mut self.style.width, 0.3..=12.0).suffix(" pt").max_decimals(1));
            ui.label("Druck");
            ui.add(egui::Slider::new(&mut self.style.pressure_sensitivity, 0.0..=1.0).max_decimals(2));
            ui.separator();

            if ui.button("−").on_hover_text("Verkleinern").clicked() {
                self.camera.zoom = (self.camera.zoom / 1.25).max(canvas::MIN_ZOOM);
            }
            ui.label(format!("{:.0} %", self.camera.zoom * 100.0));
            if ui.button("+").on_hover_text("Vergrößern").clicked() {
                self.camera.zoom = (self.camera.zoom * 1.25).min(canvas::MAX_ZOOM);
            }
            if ui.button("Seitenbreite").on_hover_text("Strg+0").clicked() {
                self.needs_fit = true;
            }
            ui.separator();
            ui.toggle_value(&mut self.debug.show, "Stift-Diagnose");
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some((msg, err, at)) = &self.status
                && at.elapsed() < Duration::from_secs(8)
            {
                let color = if *err { ui.visuals().error_fg_color } else { ui.visuals().text_color() };
                ui.colored_label(color, msg);
                ui.separator();
            }
            let strokes: usize = self.doc.pages.iter().map(ink_core::Page::item_count).sum();
            ui.label(format!("{} Seite(n), {strokes} Striche", self.doc.pages.len()));
            if !self.debug.show {
                return;
            }
            ui.separator();
            ui.label(format!("Eingabe: {}", self.pen_backend));
            ui.separator();
            match &self.debug.last_sample {
                Some(s) => {
                    ui.label(format!(
                        "{:?} · Druck {:.3}{} · Neigung {:+}°/{:+}° · {}{}· {} Hz",
                        s.phase,
                        s.pressure,
                        if s.has_pressure { "" } else { " (geschätzt)" },
                        s.tilt_x,
                        s.tilt_y,
                        if s.eraser { "RADIERER " } else { "" },
                        if s.barrel { "Seitentaste " } else { "" },
                        self.debug.sample_times.len(),
                    ));
                }
                None => {
                    ui.label("noch keine Stiftdaten");
                }
            }
            ui.separator();
            let pts = self.active.as_ref().map_or(0, |a| a.stroke.points.len());
            ui.label(format!("Punkte aktiv: {pts} · Frame {:.1} ms", self.debug.frame_ms));
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let canvas_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(canvas_rect, Sense::click_and_drag());
        let slots = canvas::layout_pages(&self.doc);
        let doc_size = canvas::document_size(&slots);

        if self.needs_fit && canvas_rect.width() > 0.0 {
            self.camera.fit_width(canvas_rect, doc_size);
            self.needs_fit = false;
        }

        self.handle_native_pen(&ctx, canvas_rect, &slots);
        self.handle_pointer(&ctx, canvas_rect, &slots, &response);
        self.handle_navigation(&ctx, canvas_rect, &response);
        self.camera.clamp(canvas_rect, doc_size);

        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, 0.0, Color32::from_gray(if ui.visuals().dark_mode { 40 } else { 200 }));

        let mut pages = Vec::new();
        for slot in &slots {
            let screen = Rect::from_min_max(
                self.camera.doc_to_screen(canvas_rect, slot.rect.min),
                self.camera.doc_to_screen(canvas_rect, slot.rect.max),
            );
            if !screen.intersects(canvas_rect) {
                continue;
            }
            let Some(page) = self.doc.pages.get(slot.index) else { continue };
            let paper = page.background.paper_color();
            let key = page.id.0.as_u128();
            painter.rect_filled(screen.translate(Vec2::new(2.0, 3.0)), 2.0, Color32::from_black_alpha(60));
            painter.rect_filled(screen, 0.0, Color32::from_rgb(paper.r, paper.g, paper.b));
            if let Some((revision, mesh)) = self.page_mesh(slot.index) {
                pages.push(PageDraw {
                    key,
                    revision,
                    mesh,
                    view: PageView { origin: self.camera.page_origin_in_canvas(slot), zoom: self.camera.zoom },
                });
            }
        }

        let wet = self.active.as_ref().and_then(|a| {
            let slot = slots.get(a.page)?;
            let mut mesh = Mesh::default();
            tessellate::tessellate_stroke(&mut mesh, &a.stroke, TessOptions::default());
            Some((
                Arc::new(mesh),
                PageView { origin: self.camera.page_origin_in_canvas(slot), zoom: self.camera.zoom },
            ))
        });

        if self.renderer_ok {
            let frame = CanvasFrame { canvas_size: [canvas_rect.width(), canvas_rect.height()], pages, wet };
            painter.add(frame.into_paint_callback(canvas_rect));
        } else {
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                "GPU-Renderer nicht verfügbar",
                egui::FontId::proportional(18.0),
                ui.visuals().error_fg_color,
            );
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let cmd = |k| KeyboardShortcut::new(Modifiers::COMMAND, k);
        let save_as = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::S);
        if ctx.input_mut(|i| i.consume_shortcut(&save_as)) {
            self.save(true);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::S))) {
            self.save(false);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::O))) {
            self.request(ctx, PendingAction::Open);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::N))) {
            self.request(ctx, PendingAction::New);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Num0))) {
            self.needs_fit = true;
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending else { return };
        let title = self.doc.title.clone();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("schreibapp-unsaved")).show(ctx, |ui| {
            ui.heading("Ungespeicherte Änderungen");
            ui.label(format!("Änderungen an „{title}“ speichern?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Speichern").clicked() {
                    choice = Some(0);
                }
                if ui.button("Nicht speichern").clicked() {
                    choice = Some(1);
                }
                if ui.button("Abbrechen").clicked() {
                    choice = Some(2);
                }
            });
        });
        match choice {
            Some(0) => {
                self.pending = None;
                if self.save(false) {
                    self.perform(ctx, action);
                }
            }
            Some(1) => {
                self.pending = None;
                self.dirty = false;
                self.perform(ctx, action);
            }
            Some(_) => self.pending = None,
            None => {}
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = format!("{}{} – Schreibapp", if self.dirty { "• " } else { "" }, self.doc.title);
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }
}

fn to_stroke_point(pt: ink_core::Point, s: &PenSample, t_ms: u32) -> StrokePoint {
    StrokePoint { x: pt.x, y: pt.y, pressure: s.pressure, tilt_x: s.tilt_x, tilt_y: s.tilt_y, t_ms }
}

impl eframe::App for SchreibApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        if let Some(prev) = self.debug.last_frame.replace(now) {
            self.debug.frame_ms = now.duration_since(prev).as_secs_f32() * 1000.0;
        }

        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(PendingAction::Close);
        }

        self.shortcuts(&ctx);

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(2.0);
            self.toolbar(ui);
            ui.add_space(2.0);
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.canvas(ui));

        self.unsaved_dialog(&ctx);
        self.update_title(&ctx);

        // Status-Meldung nach Ablauf ausblenden.
        if self.status.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}
