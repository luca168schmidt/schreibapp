//! Leisten am unteren Rand der Seite (Zoom-Box, Messen, Wiedergabe,
//! Abdeckstift) und die Meldung: Sie stapeln sich, statt sich zu verdecken.

/// Abstand zwischen zwei gestapelten Leisten.
const GAP: f32 = 8.0;

/// Belegte Höhe am unteren Fensterrand, je Bild neu aufgebaut.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct BottomStack {
    used: f32,
}

impl BottomStack {
    /// Verschiebung der nächsten Leiste vom unteren Rand (negativ = nach oben);
    /// `alone` ist ihr Abstand, solange dort nichts anderes steht.
    pub(crate) fn offset(self, alone: f32) -> egui::Vec2 {
        let up = if self.used > 0.0 {
            (self.used + GAP).max(alone)
        } else {
            alone
        };
        egui::vec2(0.0, -up)
    }

    /// Platz bis zur Oberkante `top` belegen.
    pub(crate) fn add(&mut self, ctx: &egui::Context, top: f32) {
        self.used = self.used.max(ctx.content_rect().bottom() - top);
    }

    pub(crate) fn clear(&mut self) {
        self.used = 0.0;
    }
}

/// Seitliche Verschiebung der Meldung `toast`, damit ein offenes Menü sie (und
/// ihren Knopf „Zurückholen“) nicht verdeckt. Ist daneben kein Platz, liegt sie
/// über dem Menü.
pub(crate) fn beside_menu(ctx: &egui::Context, toast: egui::LayerId) -> f32 {
    if !egui::Popup::is_any_open(ctx) {
        return 0.0;
    }
    let screen = ctx.content_rect();
    let covered = ctx.memory(|m| {
        let own = m.area_rect(toast.id)?;
        let menu = m
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| l.order == toast.order && l.id != toast.id)
            .filter_map(|l| m.area_rect(l.id))
            .find(|r| r.y_range().intersects(own.y_range()))?;
        Some((own.width(), menu.x_range()))
    });
    let Some((width, menu)) = covered else {
        return 0.0;
    };
    shift_beside(screen.x_range(), width, menu).unwrap_or_else(|| {
        ctx.move_to_top(toast);
        0.0
    })
}

/// Kürzester Weg aus der Mitte von `screen` neben `menu`; `None` ohne Platz.
fn shift_beside(screen: egui::Rangef, width: f32, menu: egui::Rangef) -> Option<f32> {
    let center = screen.center();
    let half = width * 0.5 + GAP;
    let left = (menu.min - half).min(center);
    let right = (menu.max + half).max(center);
    [left, right]
        .into_iter()
        .filter(|c| c - half >= screen.min && c + half <= screen.max)
        .map(|c| c - center)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_moves_beside_an_open_menu() {
        let screen = egui::Rangef::new(0.0, 1200.0);
        let menu = |a, b| shift_beside(screen, 200.0, egui::Rangef::new(a, b));
        // Das Menü liegt weit genug weg: Die Meldung bleibt in der Mitte.
        assert_eq!(menu(900.0, 1100.0), Some(0.0));
        assert_eq!(menu(10.0, 300.0), Some(0.0));
        // Sonst rückt sie auf die nähere Seite.
        assert_eq!(menu(680.0, 960.0), Some(-28.0));
        assert_eq!(menu(400.0, 520.0), Some(28.0));
        // Kein Platz daneben.
        assert_eq!(menu(100.0, 1100.0), None);
    }

    #[test]
    fn bars_stack_upwards() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let mut stack = BottomStack::default();
            // Unterkante der Seite = Fensterrand: nichts belegt.
            stack.add(ui.ctx(), 700.0);
            assert_eq!(stack.offset(24.0).y, -24.0);
            stack.add(ui.ctx(), 630.0);
            assert_eq!(stack.offset(24.0).y, -78.0);
            // Niedrigere Leiste daneben ändert nichts.
            stack.add(ui.ctx(), 660.0);
            assert_eq!(stack.offset(18.0).y, -78.0);
            stack.clear();
            assert_eq!(stack.offset(18.0).y, -18.0);
        });
        out.textures_delta.clear();
    }
}
