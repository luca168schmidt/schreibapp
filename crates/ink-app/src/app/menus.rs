//! Offene Menüs (Popovers der Werkzeugleiste, Farbwähler, Fingermenü) und
//! der Stift: Aufsetzen außerhalb schließt sie.
//!
//! Der Stift kommt nativ über WM_POINTER und wird im Capture-Rechteck der
//! Schreibfläche verbraucht – egui sieht davon nichts. Damit Menüs über der
//! Fläche trotzdem mit dem Stift bedienbar bleiben, werden ihre Flächen aus
//! dem Capture ausgespart; ein Aufsetzen daneben schließt alle Menüs und
//! beginnt je nach Einstellung gleich den Strich.

use egui::{Order, Rect};

/// Was ein Stift-Aufsetzen auf der Fläche bewirkt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PenDownOutside {
    /// Kein Menü offen: normal schreiben.
    Normal,
    /// Menüs schließen und den Strich sofort beginnen.
    CloseAndDraw,
    /// Menüs nur schließen, der Strich wird verworfen.
    CloseOnly,
}

/// Reine Entscheidung (testbar): `menu_open` – irgendein Menü offen,
/// `draw` – Einstellung „Strich außerhalb gleich zeichnen“.
pub(super) fn pen_down_outside(menu_open: bool, draw: bool) -> PenDownOutside {
    match (menu_open, draw) {
        (false, _) => PenDownOutside::Normal,
        (true, true) => PenDownOutside::CloseAndDraw,
        (true, false) => PenDownOutside::CloseOnly,
    }
}

/// Aussparungen im Capture-Rechteck (Client-Pixel) aus den Flächen der
/// sichtbaren schwebenden Ebenen, die die Schreibfläche schneiden.
pub(super) fn capture_holes(
    layers: impl IntoIterator<Item = (Order, Rect)>,
    canvas: Rect,
    ppp: f32,
) -> Vec<[f32; 4]> {
    layers
        .into_iter()
        .filter(|(order, r)| *order != Order::Background && r.intersects(canvas))
        .map(|(_, r)| {
            // Etwas Rand: ein Tipp knapp neben den Menürand gehört noch zum Menü.
            let r = r.expand(2.0);
            [r.min.x * ppp, r.min.y * ppp, r.max.x * ppp, r.max.y * ppp]
        })
        .collect()
}

/// Flächen aller sichtbaren Ebenen außer dem Hintergrund (Popups, Menüs).
pub(super) fn floating_layers(ctx: &egui::Context) -> Vec<(Order, Rect)> {
    ctx.memory(|m| {
        m.areas()
            .visible_layer_ids()
            .into_iter()
            .filter_map(|l| m.area_rect(l.id).map(|r| (l.order, r)))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn pen_down_outside_menu_closes_and_draws_by_setting() {
        assert_eq!(pen_down_outside(false, true), PenDownOutside::Normal);
        assert_eq!(pen_down_outside(false, false), PenDownOutside::Normal);
        assert_eq!(pen_down_outside(true, true), PenDownOutside::CloseAndDraw);
        assert_eq!(pen_down_outside(true, false), PenDownOutside::CloseOnly);
    }

    #[test]
    fn open_menus_over_canvas_are_left_out_of_capture() {
        let canvas = Rect::from_min_size(pos2(0.0, 50.0), vec2(800.0, 600.0));
        let popup = Rect::from_min_size(pos2(100.0, 40.0), vec2(200.0, 300.0));
        let off = Rect::from_min_size(pos2(900.0, 0.0), vec2(50.0, 50.0));
        let holes = capture_holes(
            [
                (Order::Foreground, popup),
                (Order::Background, canvas),
                (Order::Foreground, off),
            ],
            canvas,
            2.0,
        );
        assert_eq!(holes, vec![[196.0, 76.0, 604.0, 684.0]]);
    }
}
