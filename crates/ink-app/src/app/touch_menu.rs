//! Kontextmenü bei langem Fingerdruck und der wachsende Ring beim Halten.
//!
//! Auf einer Auswahl (oder einem einzelnen Strich/Objekt, das dabei
//! ausgewählt wird): Kopieren, Ausschneiden, Duplizieren, Löschen, Farbe,
//! Strichstärke, Vordergrund/Hintergrund, Als Sticker speichern. Auf leerer
//! Fläche: Einfügen, Bild, Textfeld an der Druckstelle, Bildschirmausschnitt.

use super::SchreibApp;
use super::touch::{TouchTarget, touch_hits_selection};
use crate::canvas::PageSlot;
use crate::settings::Tool;
use crate::theme::{self, Icon};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};
use ink_core::Rgba;

/// Einblenden des Menüs (s).
const MENU_FADE_SECS: f64 = 0.2;
/// Breite des Menüs.
const MENU_W: f32 = 248.0;
/// Höhe einer Menüzeile (gut mit dem Finger zu treffen).
const ROW_H: f32 = 44.0;
/// Abstand des Menüs zur Druckstelle (nicht unter dem Finger).
const MENU_GAP: f32 = 28.0;
/// Haltering: Radius am Anfang und am Ende.
const RING_R0: f32 = 14.0;
const RING_R1: f32 = 30.0;

/// Was das Menü anbietet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum MenuKind {
    /// Auswahl (auch ein gerade per Druck ausgewähltes Element).
    Selection,
    /// Leere Fläche; `at`: Druckstelle auf dem Bildschirm.
    Empty { at: Pos2 },
}

/// Offenes Fingermenü.
#[derive(Debug, Clone, Copy)]
pub(super) struct TouchMenu {
    pub(super) kind: MenuKind,
    /// Druckstelle (Bildschirm).
    at: Pos2,
    /// Öffnungszeit (egui-Zeit) für das Einblenden.
    opened: f64,
    /// Fläche im letzten Frame (Klicks daneben schließen).
    rect: Option<Rect>,
}

/// Welches Menü ein langer Druck öffnet (reine Entscheidung, testbar).
/// `on_selection`: Druck auf der bestehenden Auswahl; `on_item`: ein Element
/// liegt unter dem Finger; `on_page`: überhaupt auf einer Seite.
pub(super) fn menu_for_press(
    on_selection: bool,
    on_item: bool,
    on_page: bool,
    at: Pos2,
) -> Option<MenuKind> {
    if on_selection || on_item {
        Some(MenuKind::Selection)
    } else if on_page {
        Some(MenuKind::Empty { at })
    } else {
        None
    }
}

/// Einblend-Fortschritt 0…1 (mit Ausklingen); ohne Animationen sofort 1.
pub(super) fn fade_in(opened: f64, now: f64, animations: bool) -> f32 {
    if !animations {
        return 1.0;
    }
    let t = ((now - opened) / MENU_FADE_SECS).clamp(0.0, 1.0) as f32;
    1.0 - (1.0 - t).powi(3)
}

/// Eine Menüzeile: Symbol (optional) und Text, volle Breite, ≥ 40 px hoch.
fn menu_row(ui: &mut egui::Ui, icon: Option<Icon>, label: &str, enabled: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let p = theme::pal(ui);
    let painter = ui.painter();
    if enabled && (resp.hovered() || resp.is_pointer_button_down_on()) {
        painter.rect_filled(rect, theme::RADIUS_M, p.hover_tint);
    }
    let color = if enabled { p.ink } else { p.disabled };
    if let Some(icon) = icon {
        let r =
            Rect::from_center_size(pos2(rect.left() + 22.0, rect.center().y), Vec2::splat(22.0));
        theme::paint(painter, r, icon, color);
    }
    painter.text(
        pos2(rect.left() + 46.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(15.0),
        color,
    );
    enabled && resp.clicked()
}

impl SchreibApp {
    /// Langer Druck bei `pos`: passendes Menü öffnen.
    pub(super) fn open_touch_menu(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        pos: Pos2,
    ) {
        let on_selection = matches!(self.touch.target, TouchTarget::Selection { .. })
            || (self.has_selection()
                && touch_hits_selection(self.selection_screen_rect(canvas_rect, slots), pos));
        let on_item = !on_selection && self.select_item_at(canvas_rect, slots, pos);
        let on_page = self.tab.camera.hit_page(canvas_rect, slots, pos).is_some();
        if !on_selection && !on_item && self.has_selection() {
            // Druck auf leere Fläche hebt eine bestehende Auswahl auf.
            self.lasso_up();
            self.tab.selection = None;
        }
        let Some(kind) = menu_for_press(on_selection, on_item, on_page, pos) else {
            return;
        };
        self.touch.menu = Some(TouchMenu {
            kind,
            at: pos,
            opened: ctx.input(|i| i.time),
            rect: None,
        });
        ctx.request_repaint();
    }

    pub(super) fn close_touch_menu(&mut self) {
        self.touch.menu = None;
    }

    /// Ring an der Druckstelle, solange ein Finger auf langes Drücken wartet.
    pub(super) fn touch_hold_overlay(&self, ctx: &egui::Context, painter: &egui::Painter) {
        let now = ctx.input(|i| i.time);
        let Some((at, progress)) = self.touch.gestures.hold_progress(now) else {
            return;
        };
        let accent = theme::accent();
        if !self.settings.animations {
            painter.circle_stroke(
                at,
                RING_R1 * 0.8,
                Stroke::new(3.0, accent.gamma_multiply(0.7)),
            );
            return;
        }
        let r = RING_R0 + (RING_R1 - RING_R0) * progress;
        painter.circle_filled(at, r, accent.gamma_multiply(0.10 * progress));
        painter.circle_stroke(at, r, Stroke::new(2.0, accent.gamma_multiply(0.25)));
        // Bogen wächst im Uhrzeigersinn von oben bis zum vollen Kreis.
        let n = 48;
        let end = progress * std::f32::consts::TAU;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + end * i as f32 / n as f32;
                at + vec2(a.cos(), a.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(pts, Stroke::new(3.0, accent)));
    }

    /// Das Menü selbst (nach der Fläche gezeichnet, im Vordergrund).
    pub(super) fn touch_menu_ui(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        let Some(menu) = self.touch.menu else {
            return;
        };
        // Schließen: Esc, Klick/Tipp daneben, Stift schreibt los.
        let press = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.press_origin())
                .flatten()
        });
        let outside = press.is_some_and(|p| menu.rect.is_none_or(|r| !r.contains(p)));
        if outside
            || self.active.is_some()
            || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            || (menu.kind == MenuKind::Selection && !self.has_selection())
        {
            self.close_touch_menu();
            return;
        }
        let now = ctx.input(|i| i.time);
        let fade = fade_in(menu.opened, now, self.settings.animations);
        if fade < 1.0 {
            ctx.request_repaint();
        }
        // Neben dem Finger, zur Mitte der Fläche hin.
        let right = menu.at.x < canvas_rect.center().x;
        let (pivot, pos) = if right {
            (Align2::LEFT_TOP, menu.at + vec2(MENU_GAP, -MENU_GAP))
        } else {
            (Align2::RIGHT_TOP, menu.at + vec2(-MENU_GAP, -MENU_GAP))
        };
        let pos = pos + vec2(0.0, 10.0 * (1.0 - fade));
        let pal = theme::palette(ctx);
        let mut chosen: Option<MenuAction> = None;
        let area = egui::Area::new(egui::Id::unique("finger_kontextmenue"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain_to(canvas_rect)
            .show(ctx, |ui| {
                ui.set_opacity(fade);
                theme::float_frame(pal)
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(MENU_W);
                        ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                        chosen = match menu.kind {
                            MenuKind::Selection => self.selection_menu(ui),
                            MenuKind::Empty { at } => self.empty_menu(ui, at),
                        };
                    });
            });
        if let Some(m) = &mut self.touch.menu {
            m.rect = Some(area.response.rect);
        }
        if let Some(action) = chosen {
            self.close_touch_menu();
            self.run_menu_action(ctx, canvas_rect, action);
        }
    }

    fn selection_menu(&self, ui: &mut egui::Ui) -> Option<MenuAction> {
        let mut out = None;
        let rows = [
            (Some(Icon::Copy), "Kopieren", MenuAction::Copy),
            (Some(Icon::Cut), "Ausschneiden", MenuAction::Cut),
            (Some(Icon::Duplicate), "Duplizieren", MenuAction::Duplicate),
            (Some(Icon::Trash), "Löschen", MenuAction::Delete),
        ];
        for (icon, label, action) in rows {
            if menu_row(ui, icon, label, true) {
                out = Some(action);
            }
        }
        separator(ui);
        // Farbe: Favoriten als große Punkte.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            for c in self.settings.favorites.iter().take(12) {
                let col = Color32::from_rgb(c.r, c.g, c.b);
                if theme::color_dot(ui, col, false, 40.0)
                    .on_hover_text("Farbe ändern")
                    .clicked()
                {
                    out = Some(MenuAction::Color(*c));
                }
            }
        });
        // Strichstärke.
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 4.0) * 0.5;
            ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
            if ui
                .add_sized([w, ROW_H], egui::Button::new("Strich dünner"))
                .clicked()
            {
                out = Some(MenuAction::Width(1.0 / 1.4));
            }
            if ui
                .add_sized([w, ROW_H], egui::Button::new("Strich dicker"))
                .clicked()
            {
                out = Some(MenuAction::Width(1.4));
            }
        });
        separator(ui);
        if menu_row(ui, None, "In den Vordergrund", true) {
            out = Some(MenuAction::Front);
        }
        if menu_row(ui, None, "In den Hintergrund", true) {
            out = Some(MenuAction::Back);
        }
        if menu_row(ui, Some(Icon::StickerAdd), "Als Sticker speichern", true) {
            out = Some(MenuAction::Sticker);
        }
        out
    }

    fn empty_menu(&self, ui: &mut egui::Ui, at: Pos2) -> Option<MenuAction> {
        let mut out = None;
        if menu_row(ui, Some(Icon::Paste), "Einfügen", self.clipboard_len() > 0) {
            out = Some(MenuAction::Paste);
        }
        if menu_row(ui, Some(Icon::Plus), "Bild einfügen …", true) {
            out = Some(MenuAction::Image);
        }
        if menu_row(ui, Some(Icon::Text), "Textfeld hier einfügen", true) {
            out = Some(MenuAction::Text(at));
        }
        if menu_row(ui, Some(Icon::Crop), "Bildschirmausschnitt einfügen", true) {
            out = Some(MenuAction::Snip);
        }
        out
    }

    fn run_menu_action(&mut self, ctx: &egui::Context, canvas_rect: Rect, action: MenuAction) {
        match action {
            MenuAction::Copy => self.copy_selection(ctx),
            MenuAction::Cut => self.cut_selection(ctx),
            MenuAction::Duplicate => self.duplicate_selection(),
            MenuAction::Delete => self.delete_selection(),
            MenuAction::Color(c) => {
                self.recolor_selection(c);
            }
            MenuAction::Width(f) => self.scale_selection_width(f),
            MenuAction::Front => self.reorder_selection(true),
            MenuAction::Back => self.reorder_selection(false),
            MenuAction::Sticker => self.save_selection_as_sticker(),
            MenuAction::Paste => self.paste_clipboard(),
            MenuAction::Image => self.insert_image_dialog(),
            MenuAction::Text(at) => {
                self.set_tool(Tool::Text);
                let slots = crate::canvas::layout_pages(&self.tab.doc);
                self.text_down(canvas_rect, &slots, at);
            }
            MenuAction::Snip => self.start_screen_snip(ctx),
        }
    }
}

/// Gewählter Menüpunkt.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MenuAction {
    Copy,
    Cut,
    Duplicate,
    Delete,
    Color(Rgba),
    Width(f32),
    Front,
    Back,
    Sticker,
    Paste,
    Image,
    Text(Pos2),
    Snip,
}

fn separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().line_segment(
        [
            pos2(rect.left() + 8.0, rect.center().y),
            pos2(rect.right() - 8.0, rect.center().y),
        ],
        Stroke::new(1.0, theme::pal(ui).line),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_press_menu_depends_on_what_is_under_the_finger() {
        let at = pos2(10.0, 20.0);
        assert_eq!(
            menu_for_press(true, false, true, at),
            Some(MenuKind::Selection)
        );
        // Einzelner Strich ohne Auswahl: wird ausgewählt, gleiches Menü.
        assert_eq!(
            menu_for_press(false, true, true, at),
            Some(MenuKind::Selection)
        );
        assert_eq!(
            menu_for_press(false, false, true, at),
            Some(MenuKind::Empty { at })
        );
        assert_eq!(menu_for_press(false, false, false, at), None);
    }

    #[test]
    fn menu_fades_in_and_respects_animation_setting() {
        assert_eq!(fade_in(1.0, 1.0, true), 0.0);
        let mid = fade_in(1.0, 1.1, true);
        assert!(mid > 0.5 && mid < 1.0);
        assert_eq!(fade_in(1.0, 1.0 + MENU_FADE_SECS, true), 1.0);
        assert_eq!(fade_in(1.0, 1.0, false), 1.0);
    }
}
