//! Menüs und Popover: einheitlicher Innenabstand und nie höher als das Fenster.
//!
//! Passt der Inhalt nicht unter den Knopf, lässt er sich scrollen (Rad, Finger
//! oder Stift). So bleibt jeder Eintrag erreichbar, und das Menü verdeckt den
//! Knopf nicht, mit dem es geöffnet wurde.

use egui::containers::menu::{self, MenuButton, MenuConfig, SubMenuButton};
use egui::{Popup, PopupCloseBehavior, Rect, Ui, vec2};

/// Abstand zwischen Text und Rand eines Menüeintrags.
const ENTRY_PADDING: f32 = 10.0;
/// Abstand zwischen Menü und Fensterrand.
const EDGE_GAP: f32 = 8.0;
/// Platz für den Scrollbalken, wenn der Inhalt nicht passt.
const SCROLL_BAR_SPACE: f32 = 8.0;
/// So hoch bleibt der sichtbare Teil auch in sehr kleinen Fenstern.
const MIN_HEIGHT: f32 = 120.0;

/// Stil der Einträge: wie in egui ohne Fläche, aber mit Abstand zum Rand. Ohne
/// ihn klebt der Text gewählter Einträge an der runden Kante.
fn style(style: &mut egui::Style) {
    menu::menu_style(style);
    style.spacing.button_padding = vec2(ENTRY_PADDING, 0.0);
}

/// Größte Höhe des Inhalts: der größere Platz unter oder über dem Knopf, ohne
/// Knopf (Untermenü, Kontextmenü) das ganze Fenster. `frame` ist der Platz, den
/// Rahmen und Lücke zum Knopf brauchen.
fn max_height(screen: Rect, anchor: Option<Rect>, frame: f32) -> f32 {
    let space = anchor.map_or(screen.height() - EDGE_GAP, |a| {
        (screen.bottom() - a.bottom()).max(a.top() - screen.top())
    });
    (space - frame - EDGE_GAP).max(MIN_HEIGHT)
}

/// Senkrecht scrollender Inhalt, höchstens `height` hoch.
///
/// Dialoge und Menüs merken sich ihre letzte Größe; ein Scrollbereich darin nähme
/// nur diese ein. Er öffnete zu klein und wuchs erst beim nächsten Neuzeichnen
/// (Maus bewegen) auf seine richtige Höhe.
pub(crate) fn scroll_up_to(height: f32) -> egui::ScrollArea {
    egui::ScrollArea::vertical()
        .max_height(height)
        .min_scrolled_height(height)
}

/// Inhalt eines Menüs; scrollt, wenn er nicht ins Fenster passt.
fn fit<R>(ui: &mut Ui, anchor: Option<Rect>, content: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::menu(ui.style()).total_margin().sum().y + ui.spacing().menu_spacing;
    let height = max_height(ui.ctx().content_rect(), anchor, frame);
    // Der dünne Balken ist immer zu sehen, solange es weitergeht, und liegt
    // neben dem Inhalt statt darauf.
    let scroll = &mut ui.spacing_mut().scroll;
    scroll.dormant_handle_opacity = 0.5;
    scroll.floating_allocated_width = SCROLL_BAR_SPACE;
    let mut area = scroll_up_to(height).scroll_source(egui::scroll_area::ScrollSource::ALL);
    if ui.is_sizing_pass() {
        // Frisch geöffnet: oben anfangen.
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, content).inner
}

/// Popover unter einem Knopf; bleibt offen, bis daneben getippt wird.
pub(crate) fn popover<R>(
    button: &egui::Response,
    min_width: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    Popup::menu(button)
        .style(style)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            fit(ui, Some(button.rect), |ui| {
                ui.set_min_width(min_width);
                content(ui)
            })
        })
}

/// Menü unter einem Knopf; schließt nach der Wahl.
pub(crate) fn menu(button: &egui::Response, content: impl FnOnce(&mut Ui)) {
    Popup::menu(button)
        .style(style)
        .show(|ui| fit(ui, Some(button.rect), content));
}

/// Menüknopf; innerhalb eines Menüs öffnet er ein Untermenü.
pub(crate) fn menu_button<'a, R>(
    ui: &mut Ui,
    label: impl egui::IntoAtoms<'a>,
    content: impl FnOnce(&mut Ui) -> R,
) -> egui::Response {
    if menu::is_in_menu(ui) {
        SubMenuButton::new(label)
            .ui(ui, |ui| fit(ui, None, content))
            .0
    } else {
        let anchor = Rect::from_min_size(ui.cursor().min, ui.spacing().interact_size);
        MenuButton::new(label)
            .config(MenuConfig::new().style(style))
            .ui(ui, |ui| fit(ui, Some(anchor), content))
            .0
    }
}

/// Erklärender Text in einem Menü.
///
/// Menüs dehnen ihren Inhalt auf die volle Breite. Umbrochener Text stünde darin
/// im Blocksatz mit großen Lücken zwischen den Wörtern.
pub(crate) fn note(ui: &mut Ui, text: impl Into<egui::RichText>) {
    ui.vertical(|ui| ui.label(text.into().weak()));
}

/// Kontextmenü (Rechtsklick, langes Drücken mit Finger oder Stift).
pub(crate) fn context_menu(resp: &egui::Response, content: impl FnOnce(&mut Ui)) {
    crate::press::opens_menu(resp);
    Popup::context_menu(resp)
        .style(style)
        .show(|ui| fit(ui, None, content));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, pos2};

    const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, pos2(1440.0, 900.0));

    fn button_at(y: f32) -> Option<Rect> {
        Some(Rect::from_min_size(pos2(1300.0, y), vec2(40.0, 40.0)))
    }

    #[test]
    fn a_menu_ends_above_the_window_edge() {
        // Knopf oben: Platz darunter zählt.
        assert_eq!(max_height(SCREEN, button_at(50.0), 30.0), 810.0 - 38.0);
        // Knopf unten: das Menü klappt nach oben.
        assert_eq!(max_height(SCREEN, button_at(800.0), 30.0), 800.0 - 38.0);
        // Untermenü und Kontextmenü dürfen verschoben werden.
        assert_eq!(max_height(SCREEN, None, 30.0), 854.0);
        let tiny = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0));
        assert_eq!(max_height(tiny, None, 30.0), MIN_HEIGHT);
    }

    /// Ein Dialog hat sofort seine endgültige Höhe.
    #[test]
    fn a_scrolling_dialog_opens_at_its_final_height() {
        let ctx = egui::Context::default();
        let mut heights = Vec::new();
        let mut title = Rect::NOTHING;
        let mut content = Rect::NOTHING;
        for _ in 0..8 {
            let input = egui::RawInput {
                screen_rect: Some(SCREEN),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let shown = egui::Modal::new(egui::Id::unique("probe")).show(ui.ctx(), |ui| {
                    title = ui.heading("Titel").rect;
                    content = scroll_up_to(600.0)
                        .show(ui, |ui| {
                            for i in 0..60 {
                                ui.label(format!("Zeile {i}"));
                            }
                        })
                        .inner_rect;
                });
                heights.push(shown.response.rect.height());
            });
            out.textures_delta.clear();
        }
        // Bild 1 misst nur und ist unsichtbar.
        assert!(heights[1] > 600.0, "{heights:?}");
        assert_eq!(heights[1], heights[7], "{heights:?}");
        assert!(
            content.top() >= title.bottom(),
            "Inhalt liegt auf dem Titel"
        );
    }

    /// Ein Menü mit 60 Einträgen bleibt im Fenster und beginnt unter dem Knopf.
    #[test]
    fn a_long_menu_stays_inside_the_window_and_below_its_button() {
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            screen_rect: Some(SCREEN),
            ..Default::default()
        };
        let mut shown = Rect::NOTHING;
        let mut button = Rect::NOTHING;
        for frame in 0..4 {
            let mut out = ctx.run_ui(input(), |ui| {
                let resp = ui.button("Menü");
                button = resp.rect;
                if frame == 0 {
                    Popup::open_id(ui.ctx(), Popup::default_response_id(&resp));
                }
                if let Some(r) = popover(&resp, 260.0, |ui| {
                    for i in 0..60 {
                        let _ = ui.button(format!("Eintrag {i}"));
                    }
                }) {
                    shown = r.response.rect;
                }
            });
            out.textures_delta.clear();
        }
        assert!(shown.top() >= button.bottom(), "{shown} verdeckt {button}");
        assert!(SCREEN.contains_rect(shown), "{shown} ragt aus dem Fenster");
        assert!(shown.height() > 600.0, "{shown} nutzt den Platz nicht");
    }
}
