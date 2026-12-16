//! Bildschirmausschnitt: App kurz ausblenden, Monitor fotografieren, Bereich
//! aufziehen und als Bild einfügen. Außerdem: ein mit Win+Umschalt+S (oder dem
//! oberen Stiftknopf) kopierter Ausschnitt wird beim Zurückkehren in die App
//! automatisch eingefügt.

use super::SchreibApp;
use egui::{Color32, Pos2, Rect, Vec2};
use std::time::{Duration, Instant};

/// So lange ist die App minimiert, bevor fotografiert wird (Minimier-Animation).
const HIDE_DELAY: Duration = Duration::from_millis(250);
/// Kleinster sinnvoller Ausschnitt in Bildschirm-Pixeln (kleiner = Tippen, kein Ziehen).
const MIN_SNIP_PX: u32 = 4;
/// Abdunkelung außerhalb der Auswahl.
const DIM: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 110);
/// Eigenes Kopieren so kurz vor dem Fokusverlust zählt nicht als fremder Ausschnitt.
const OWN_COPY_WINDOW: Duration = Duration::from_secs(2);

/// Fensterzustand vor dem Ausschnitt, wird danach wiederhergestellt.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WindowRestore {
    maximized: bool,
    fullscreen: bool,
    outer: Option<Rect>,
    inner: Option<Rect>,
}

/// Laufender Bildschirmausschnitt.
pub(crate) enum Snip {
    /// Fenster ist minimiert; nach [`HIDE_DELAY`] wird fotografiert.
    Hiding {
        since: Instant,
        restore: WindowRestore,
    },
    /// Vollbild mit eingefrorenem Bildschirmfoto; der Nutzer zieht ein Rechteck auf.
    Selecting {
        texture: egui::TextureHandle,
        shot: ink_input::system::Screenshot,
        restore: WindowRestore,
        /// Start- und aktueller Punkt des Rechtecks (Bildschirm-Punkte).
        drag: Option<(Pos2, Pos2)>,
    },
}

/// Beobachtet Fokus und Zwischenablage für das automatische Einfügen.
#[derive(Debug, Default)]
pub(crate) struct ClipWatch {
    /// Fokus im letzten Frame (`None` = noch kein Frame).
    focused: Option<bool>,
    /// Die App hatte schon einmal den Fokus.
    seen_focus: bool,
    /// Zählerstand der Zwischenablage beim Fokusverlust.
    seq_at_blur: Option<u32>,
    /// Eigener Ausschnitt-Modus lief, während der Fokus weg war.
    own_snip: bool,
    /// Die App hat selbst kurz vor dem Fokusverlust kopiert.
    own_copy_at_blur: bool,
    /// Letztes eigenes Kopieren in die System-Zwischenablage.
    pub(crate) last_own_copy: Option<Instant>,
    /// Bereits verarbeiteter Zählerstand (nicht doppelt einfügen).
    handled: Option<u32>,
}

/// Eingaben der Entscheidung „Zwischenablage automatisch einfügen?“.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AutoPaste {
    pub(crate) enabled: bool,
    pub(crate) first_focus: bool,
    pub(crate) own_snip: bool,
    pub(crate) own_copy: bool,
    pub(crate) seq_at_blur: Option<u32>,
    pub(crate) seq_now: Option<u32>,
    pub(crate) handled: Option<u32>,
}

impl AutoPaste {
    /// Nur wenn sich die Zwischenablage seit dem Fokusverlust geändert hat,
    /// nicht beim ersten Fokus, nicht doppelt und nicht nach eigenem Kopieren
    /// oder eigenem Ausschnitt-Modus.
    pub(crate) fn decide(self) -> bool {
        let changed = matches!((self.seq_at_blur, self.seq_now), (Some(a), Some(n)) if a != n);
        self.enabled
            && !self.first_focus
            && !self.own_snip
            && !self.own_copy
            && changed
            && self.handled != self.seq_now
    }
}

/// Auswahl (zwei Ecken in Bildschirm-Punkten) → Pixelrechteck `[x, y, w, h]` im
/// Bildschirmfoto. `screen` ist die Fläche, auf der das Foto gezeigt wird.
/// Ecken werden sortiert und auf das Bild geklemmt; zu kleine Auswahl → `None`.
pub(crate) fn selection_px(a: Pos2, b: Pos2, screen: Rect, img: [u32; 2]) -> Option<[u32; 4]> {
    if screen.width() <= 0.0 || screen.height() <= 0.0 || img[0] == 0 || img[1] == 0 {
        return None;
    }
    let scale = Vec2::new(
        img[0] as f32 / screen.width(),
        img[1] as f32 / screen.height(),
    );
    let to_px = |v: f32, origin: f32, s: f32, max: u32| -> u32 {
        // Gerundet und auf das Bild geklemmt (die Grenze `max` ist erlaubt).
        let px = ((v - origin) * s).round().max(0.0);
        if px >= max as f32 { max } else { px as u32 }
    };
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    let left = to_px(x0, screen.min.x, scale.x, img[0]);
    let right = to_px(x1, screen.min.x, scale.x, img[0]);
    let top = to_px(y0, screen.min.y, scale.y, img[1]);
    let bottom = to_px(y1, screen.min.y, scale.y, img[1]);
    let (w, h) = (right - left, bottom - top);
    (w >= MIN_SNIP_PX && h >= MIN_SNIP_PX).then_some([left, top, w, h])
}

/// Schneidet `[x, y, w, h]` aus einem RGBA-Bild. `None`, wenn das Rechteck nicht
/// ins Bild passt.
pub(crate) fn crop_rgba(rgba: &[u8], size: [u32; 2], r: [u32; 4]) -> Option<Vec<u8>> {
    let [x, y, w, h] = r.map(|v| v as usize);
    let [iw, ih] = size.map(|v| v as usize);
    if x + w > iw || y + h > ih || rgba.len() < iw * ih * 4 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in y..y + h {
        let start = (row * iw + x) * 4;
        out.extend_from_slice(rgba.get(start..start + w * 4)?);
    }
    Some(out)
}

impl SchreibApp {
    /// Startet den Bildschirmausschnitt (Knopf, Tastenkürzel, Kontextmenü).
    pub(crate) fn start_screen_snip(&mut self, ctx: &egui::Context) {
        if self.snip.is_some() {
            return;
        }
        if self.tab.is_placeholder() || self.show_library {
            self.set_status(
                "Für einen Bildschirmausschnitt zuerst eine Notiz öffnen",
                true,
            );
            return;
        }
        if !cfg!(windows) {
            self.set_status("Bildschirmausschnitte gibt es nur unter Windows", true);
            return;
        }
        if self.window_id.is_none() {
            self.set_status("Bildschirmausschnitt: Fenster nicht gefunden", true);
            return;
        }
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        let restore = ctx.input(|i| {
            let v = i.viewport();
            WindowRestore {
                maximized: v.maximized.unwrap_or(false),
                fullscreen: v.fullscreen.unwrap_or(false),
                outer: v.outer_rect,
                inner: v.inner_rect,
            }
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        self.snip = Some(Snip::Hiding {
            since: Instant::now(),
            restore,
        });
        ctx.request_repaint_after(HIDE_DELAY);
    }

    /// Ein Frame im Ausschnitt-Modus (ersetzt die normale Oberfläche).
    pub(crate) fn snip_frame(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Der Stift bedient hier die Oberfläche wie eine Maus und schreibt nicht.
        if let Some(pen) = &self.pen {
            pen.set_capture_rect(None);
            pen.drain().for_each(drop);
        }
        self.eraser_hover = None;
        match self.snip.take() {
            None => {}
            Some(Snip::Hiding { since, restore }) => {
                let waited = since.elapsed();
                if waited < HIDE_DELAY {
                    self.snip = Some(Snip::Hiding { since, restore });
                    ctx.request_repaint_after(HIDE_DELAY - waited);
                    return;
                }
                let shot = self
                    .window_id
                    .ok_or_else(|| "Fenster nicht gefunden".to_owned())
                    .and_then(ink_input::system::capture_window_monitor);
                match shot {
                    Ok(shot) => {
                        let [w, h] = shot.size.map(|v| v as usize);
                        let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &shot.rgba);
                        let texture = ctx.load_texture(
                            "bildschirmausschnitt",
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        self.snip = Some(Snip::Selecting {
                            texture,
                            shot,
                            restore,
                            drag: None,
                        });
                        ctx.request_repaint();
                    }
                    Err(e) => {
                        restore_window(ctx, restore);
                        self.set_status(format!("Bildschirmfoto fehlgeschlagen: {e}"), true);
                    }
                }
            }
            Some(Snip::Selecting {
                texture,
                shot,
                restore,
                mut drag,
            }) => {
                let outcome = selecting_ui(ui, ctx, &texture, &mut drag);
                match outcome {
                    SelectOutcome::Continue => {
                        self.snip = Some(Snip::Selecting {
                            texture,
                            shot,
                            restore,
                            drag,
                        });
                    }
                    SelectOutcome::Cancel => {
                        restore_window(ctx, restore);
                        self.set_status("Bildschirmausschnitt abgebrochen", false);
                    }
                    SelectOutcome::Done(a, b, screen) => {
                        restore_window(ctx, restore);
                        self.insert_snip(&shot, a, b, screen);
                    }
                }
            }
        }
    }

    fn insert_snip(
        &mut self,
        shot: &ink_input::system::Screenshot,
        a: Pos2,
        b: Pos2,
        screen: Rect,
    ) {
        let Some(r) = selection_px(a, b, screen, shot.size) else {
            self.set_status("Bildschirmausschnitt zu klein", true);
            return;
        };
        let Some(rgba) = crop_rgba(&shot.rgba, shot.size, r) else {
            self.set_status("Bildschirmausschnitt außerhalb des Bildes", true);
            return;
        };
        // Bildschirm-Pixel → Punkte: so groß wie auf dem Bildschirm.
        let pt_per_px = super::insert::PT_PER_PX * screen.width() / shot.size[0].max(1) as f32;
        match crate::images::prepare_rgba(r[2], r[3], rgba) {
            Ok(p) => {
                if self.insert_prepared("Bildschirmausschnitt.png", p, None, pt_per_px) {
                    self.set_status(snip_status(self), false);
                }
            }
            Err(e) => self.set_status(
                format!("Ausschnitt konnte nicht eingefügt werden: {e}"),
                true,
            ),
        }
    }

    /// Fokuswechsel beobachten: kommt die App zurück und liegt ein neues Bild in
    /// der Zwischenablage (Win+Umschalt+S), wird es eingefügt.
    pub(crate) fn watch_clipboard(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        let w = &mut self.clip_watch;
        if self.snip.is_some() {
            w.own_snip = true;
        }
        let Some(was) = w.focused.replace(focused) else {
            w.seen_focus = focused;
            return;
        };
        if was && !focused {
            w.seq_at_blur = ink_input::system::clipboard_sequence();
            w.own_snip = self.snip.is_some();
            w.own_copy_at_blur = w
                .last_own_copy
                .is_some_and(|t| t.elapsed() < OWN_COPY_WINDOW);
            return;
        }
        if was || !focused {
            return;
        }
        let first_focus = !w.seen_focus;
        w.seen_focus = true;
        let seq_now = ink_input::system::clipboard_sequence();
        let decision = AutoPaste {
            enabled: self.settings.snip_from_clipboard,
            first_focus,
            own_snip: w.own_snip,
            own_copy: w.own_copy_at_blur,
            seq_at_blur: w.seq_at_blur,
            seq_now,
            handled: w.handled,
        }
        .decide();
        w.own_snip = false;
        w.own_copy_at_blur = false;
        if !decision {
            return;
        }
        w.handled = seq_now;
        if self.tab.is_placeholder() || self.show_library {
            return;
        }
        let Some((width, height, rgba)) = read_clipboard_image() else {
            return;
        };
        let pt_per_px = super::insert::PT_PER_PX / ctx.pixels_per_point().max(0.1);
        match crate::images::prepare_rgba(width, height, rgba) {
            Ok(p) => {
                if self.insert_prepared("Bildschirmausschnitt.png", p, None, pt_per_px) {
                    self.set_status(snip_status(self), false);
                }
            }
            Err(e) => self.set_status(
                format!("Ausschnitt konnte nicht eingefügt werden: {e}"),
                true,
            ),
        }
    }
}

/// „Bildschirmausschnitt eingefügt – Strg+Z macht es rückgängig“ (mit dem
/// tatsächlich belegten Kürzel).
fn snip_status(app: &SchreibApp) -> String {
    match crate::shortcuts::binding(&app.settings.shortcuts, crate::shortcuts::Action::Undo) {
        Some(b) => format!(
            "Bildschirmausschnitt eingefügt – {} macht es rückgängig",
            b.label()
        ),
        None => "Bildschirmausschnitt eingefügt".to_owned(),
    }
}

/// Bild aus der System-Zwischenablage (Breite, Höhe, RGBA); `None`, wenn keins da ist.
fn read_clipboard_image() -> Option<(u32, u32, Vec<u8>)> {
    let mut cb = arboard::Clipboard::new()
        .map_err(|e| tracing::warn!("Zwischenablage nicht verfügbar: {e}"))
        .ok()?;
    let img = cb.get_image().ok()?;
    let w = u32::try_from(img.width).ok()?;
    let h = u32::try_from(img.height).ok()?;
    Some((w, h, img.bytes.into_owned()))
}

/// Fenster in den Zustand vor dem Ausschnitt zurückversetzen.
fn restore_window(ctx: &egui::Context, r: WindowRestore) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    if !r.fullscreen {
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        if r.maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        } else {
            if let Some(o) = r.outer {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(o.min));
            }
            if let Some(i) = r.inner {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(i.size()));
            }
        }
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    ctx.request_repaint();
}

enum SelectOutcome {
    Continue,
    Cancel,
    /// Beide Ecken und die Fläche, auf der das Foto gezeigt wurde.
    Done(Pos2, Pos2, Rect),
}

/// Vollbild mit Foto, Abdunkelung und Auswahlrechteck.
fn selecting_ui(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    texture: &egui::TextureHandle,
    drag: &mut Option<(Pos2, Pos2)>,
) -> SelectOutcome {
    let mut outcome = SelectOutcome::Continue;
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        return SelectOutcome::Cancel;
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::BLACK))
        .show(ui, |ui| {
            let screen = ui.max_rect();
            let resp = ui.allocate_rect(screen, egui::Sense::click_and_drag());
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            let painter = ui.painter_at(screen);
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            painter.image(texture.id(), screen, uv, Color32::WHITE);

            if resp.secondary_clicked() {
                outcome = SelectOutcome::Cancel;
                return;
            }
            if resp.drag_started() {
                let start = ctx
                    .input(|i| i.pointer.press_origin())
                    .or(resp.interact_pointer_pos());
                if let Some(s) = start {
                    *drag = Some((s, s));
                }
            }
            if let (Some((_, cur)), Some(p)) = (drag.as_mut(), resp.interact_pointer_pos()) {
                *cur = p;
            }
            let sel = drag.map(|(a, b)| Rect::from_two_pos(a, b).intersect(screen));
            // Abdunkeln: alles außer der Auswahl.
            match sel {
                Some(s) if s.is_positive() => {
                    for r in [
                        Rect::from_min_max(screen.min, Pos2::new(screen.max.x, s.min.y)),
                        Rect::from_min_max(Pos2::new(screen.min.x, s.max.y), screen.max),
                        Rect::from_min_max(
                            Pos2::new(screen.min.x, s.min.y),
                            Pos2::new(s.min.x, s.max.y),
                        ),
                        Rect::from_min_max(
                            Pos2::new(s.max.x, s.min.y),
                            Pos2::new(screen.max.x, s.max.y),
                        ),
                    ] {
                        painter.rect_filled(r, 0.0, DIM);
                    }
                    painter.rect_stroke(
                        s,
                        0.0,
                        egui::Stroke::new(2.0, crate::theme::accent()),
                        egui::StrokeKind::Outside,
                    );
                }
                _ => {
                    painter.rect_filled(screen, 0.0, DIM);
                }
            }
            if resp.drag_stopped()
                && let Some((a, b)) = drag.take()
            {
                outcome = SelectOutcome::Done(a, b, screen);
            }

            // Hinweis und Abbrechen-Knopf oben in der Mitte.
            egui::Area::new(egui::Id::unique("ausschnitt_hinweis"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 16.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Bereich aufziehen – Esc oder Rechtsklick bricht ab");
                            if ui.button("Abbrechen").clicked() {
                                outcome = SelectOutcome::Cancel;
                            }
                        });
                    });
                });
        });
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> AutoPaste {
        AutoPaste {
            enabled: true,
            first_focus: false,
            own_snip: false,
            own_copy: false,
            seq_at_blur: Some(10),
            seq_now: Some(11),
            handled: None,
        }
    }

    #[test]
    fn auto_paste_only_when_clipboard_changed() {
        assert!(base().decide());
        assert!(
            !AutoPaste {
                seq_now: Some(10),
                ..base()
            }
            .decide()
        );
        // Ohne Zählerstand (andere Plattform) nie.
        assert!(
            !AutoPaste {
                seq_now: None,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                seq_at_blur: None,
                ..base()
            }
            .decide()
        );
    }

    #[test]
    fn auto_paste_respects_setting_first_focus_own_mode_and_duplicates() {
        assert!(
            !AutoPaste {
                enabled: false,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                first_focus: true,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                own_snip: true,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                own_copy: true,
                ..base()
            }
            .decide()
        );
        assert!(
            !AutoPaste {
                handled: Some(11),
                ..base()
            }
            .decide()
        );
        // Ein älterer, schon eingefügter Stand hindert einen neuen nicht.
        assert!(
            AutoPaste {
                handled: Some(9),
                ..base()
            }
            .decide()
        );
    }

    #[test]
    fn selection_is_normalized_and_scaled_to_pixels() {
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 500.0));
        // 150 % Skalierung: 1500 × 750 Pixel.
        let img = [1500, 750];
        // Von rechts unten nach links oben gezogen.
        let r = selection_px(
            Pos2::new(300.0, 200.0),
            Pos2::new(100.0, 100.0),
            screen,
            img,
        );
        assert_eq!(r, Some([150, 150, 300, 150]));
        // 100 %: Punkte = Pixel.
        let r = selection_px(
            Pos2::new(10.0, 20.0),
            Pos2::new(30.0, 60.0),
            screen,
            [1000, 500],
        );
        assert_eq!(r, Some([10, 20, 20, 40]));
    }

    #[test]
    fn selection_is_clamped_to_the_screen() {
        let screen = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 100.0));
        let r = selection_px(
            Pos2::new(-50.0, -20.0),
            Pos2::new(500.0, 40.0),
            screen,
            [400, 200],
        );
        assert_eq!(r, Some([0, 0, 400, 80]));
        // Fläche mit Versatz (z. B. noch nicht ganz im Vollbild).
        let shifted = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(200.0, 100.0));
        let r = selection_px(
            Pos2::new(10.0, 10.0),
            Pos2::new(20.0, 20.0),
            shifted,
            [200, 100],
        );
        assert_eq!(r, Some([0, 0, 10, 10]));
        // Ganz außerhalb oder nur ein Tipp: nichts.
        assert_eq!(
            selection_px(
                Pos2::new(300.0, 300.0),
                Pos2::new(400.0, 400.0),
                screen,
                [400, 200]
            ),
            None
        );
        assert_eq!(
            selection_px(
                Pos2::new(50.0, 50.0),
                Pos2::new(51.0, 51.0),
                screen,
                [200, 100]
            ),
            None
        );
        assert_eq!(
            selection_px(Pos2::ZERO, Pos2::new(50.0, 50.0), Rect::NOTHING, [200, 100]),
            None
        );
    }

    #[test]
    fn crop_copies_the_right_rows() {
        // 3 × 2 Bild, Pixel = (Index, 0, 0, 255).
        let rgba: Vec<u8> = (0u8..6).flat_map(|i| [i, 0, 0, 255]).collect();
        let out = crop_rgba(&rgba, [3, 2], [1, 0, 2, 2]);
        assert_eq!(
            out.map(|v| v.chunks(4).map(|p| p[0]).collect::<Vec<_>>()),
            Some(vec![1, 2, 4, 5])
        );
        assert_eq!(crop_rgba(&rgba, [3, 2], [2, 0, 2, 1]), None);
        assert_eq!(crop_rgba(&rgba[..8], [3, 2], [0, 0, 1, 1]), None);
    }
}
