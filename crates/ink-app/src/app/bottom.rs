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

#[cfg(test)]
mod tests {
    use super::*;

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
