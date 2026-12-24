//! Farbwähler: Feld für Sättigung und Helligkeit, Leiste für den Farbton,
//! Zahlen für Rot, Grün und Blau.
//!
//! Ersetzt den Wähler von egui. Der zeigt einen „U8“-Schalter und englische
//! Hinweise und meldet bei halb deckenden Farben (Textmarker) in jedem Bild eine
//! Änderung, auch wenn niemand etwas berührt.

use egui::ecolor::HsvaGamma;
use egui::{Color32, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use ink_core::Rgba;

/// Stützstellen der Verläufe (dazwischen glättet die Grafikkarte).
const STEPS: usize = 36;
/// Kantenlänge des Farbfelds und Breite der Leiste.
const SIDE: f32 = 220.0;
const HUE_H: f32 = 26.0;

fn color32(c: Rgba) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

fn rgba(c: Color32) -> Rgba {
    Rgba::rgb(c.r(), c.g(), c.b())
}

/// Farbton, Sättigung und Helligkeit zu `color`. `last` bleibt gültig, solange es
/// dieselbe Farbe ergibt: Grau und Schwarz haben sonst keinen Farbton, und der
/// Griff spränge beim Ziehen in die Ecke.
fn hsv_of(color: Color32, last: Option<HsvaGamma>) -> HsvaGamma {
    last.filter(|h| Color32::from(*h) == color)
        .unwrap_or_else(|| color.into())
}

/// Weiß oder Schwarz, je nachdem, was auf `c` besser zu sehen ist.
fn contrast(c: Color32) -> Color32 {
    let light = 0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b());
    if light > 140.0 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Verlauf als kleine Textur mit runden Ecken zeichnen.
fn gradient(ui: &Ui, id: egui::Id, rect: Rect, size: [usize; 2], pixels: Vec<Color32>) {
    let image = egui::ColorImage::new(size, pixels);
    let texture =
        ui.ctx()
            .load_texture_cached("farbverlauf", id, image, egui::TextureOptions::LINEAR);
    // Um einen halben Bildpunkt nach innen, damit der Rand die Randfarbe hat.
    let inset = vec2(0.5 / size[0] as f32, 0.5 / size[1] as f32);
    let uv = Rect::from_min_max(inset.to_pos2(), pos2(1.0 - inset.x, 1.0 - inset.y));
    ui.painter().add(
        egui::epaint::RectShape::filled(rect, f32::from(crate::theme::RADIUS_S), Color32::WHITE)
            .with_texture(texture.id(), uv),
    );
}

/// Anteil 0 bis 1 von `v` zwischen `lo` und `hi`.
fn part(v: f32, lo: f32, hi: f32) -> f32 {
    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Feld für Sättigung (nach rechts) und Helligkeit (nach oben).
fn field(ui: &mut Ui, hsv: &mut HsvaGamma) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SIDE), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos() {
        hsv.s = part(p.x, rect.left(), rect.right());
        hsv.v = 1.0 - part(p.y, rect.top(), rect.bottom());
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let step = |i: usize| i as f32 / STEPS as f32;
    let pixels = (0..=STEPS)
        .flat_map(|y| (0..=STEPS).map(move |x| (x, y)))
        .map(|(x, y)| {
            HsvaGamma {
                s: step(x),
                v: 1.0 - step(y),
                a: 1.0,
                ..*hsv
            }
            .into()
        })
        .collect();
    gradient(ui, resp.id, rect, [STEPS + 1, STEPS + 1], pixels);
    let picked = Color32::from(*hsv);
    // Der Griff bleibt ganz im Feld, auch bei reinem Weiß oder Schwarz.
    let inner = rect.shrink(10.0);
    let at = pos2(
        egui::lerp(rect.x_range(), hsv.s),
        egui::lerp(rect.bottom()..=rect.top(), hsv.v),
    );
    ui.painter().circle(
        inner.clamp(at),
        9.0,
        picked,
        Stroke::new(2.0, contrast(picked)),
    );
}

/// Leiste für den Farbton.
fn hue_bar(ui: &mut Ui, hsv: &mut HsvaGamma) {
    let (rect, resp) = ui.allocate_exact_size(vec2(SIDE, HUE_H), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos() {
        hsv.h = part(p.x, rect.left(), rect.right());
    }
    if !ui.is_rect_visible(rect) {
        return;
    }
    let pure = |h: f32| {
        Color32::from(HsvaGamma {
            h,
            s: 1.0,
            v: 1.0,
            a: 1.0,
        })
    };
    let pixels = (0..=STEPS).map(|x| pure(x as f32 / STEPS as f32)).collect();
    gradient(ui, resp.id, rect, [STEPS + 1, 1], pixels);
    let r = HUE_H * 0.5 - 3.0;
    let x = egui::lerp(rect.x_range(), hsv.h).clamp(rect.left() + r + 3.0, rect.right() - r - 3.0);
    let fill = pure(hsv.h);
    ui.painter().add(Shape::circle_filled(
        pos2(x, rect.center().y),
        r + 2.0,
        contrast(fill),
    ));
    ui.painter()
        .circle_filled(pos2(x, rect.center().y), r, fill);
}

/// Farbwähler; `true`, wenn sich die Farbe geändert hat. Die Deckkraft bleibt,
/// wie sie ist.
pub(crate) fn color_picker(ui: &mut Ui, color: &mut Rgba) -> bool {
    let id = ui.make_persistent_id("farbwaehler");
    let before = color32(*color);
    let start = hsv_of(before, ui.data(|d| d.get_temp(id)));
    let mut hsv = start;
    ui.vertical(|ui| {
        field(ui, &mut hsv);
        hue_bar(ui, &mut hsv);
    });
    // Nur eine Bewegung im Feld zählt; Umrechnen allein ändert die Farbe nicht.
    let mut picked = if hsv == start { before } else { hsv.into() };
    ui.horizontal(|ui| {
        let [mut r, mut g, mut b, _] = picked.to_array();
        let mut typed = false;
        for (label, value) in [("R ", &mut r), ("G ", &mut g), ("B ", &mut b)] {
            typed |= ui
                .add(egui::DragValue::new(value).speed(0.5).prefix(label))
                .on_hover_text("Ziehen oder antippen und Zahl eingeben (0 bis 255)")
                .changed();
        }
        if typed {
            picked = Color32::from_rgb(r, g, b);
            hsv = hsv_of(picked, Some(hsv));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, hsv));
    let changed = picked != before;
    if changed {
        *color = Rgba {
            a: color.a,
            ..rgba(picked)
        };
    }
    changed
}

/// Farbfeld, das den Farbwähler öffnet; `true`, wenn sich die Farbe geändert hat.
pub(crate) fn color_button(ui: &mut Ui, color: &mut Rgba, tip: &str) -> bool {
    let resp = crate::toolbar::swatch(ui, *color, false, 26.0).on_hover_text(tip);
    crate::menu_ui::popover(&resp, SIDE, |ui| color_picker(ui, color))
        .is_some_and(|shown| shown.inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(ctx: &egui::Context, events: Vec<egui::Event>, color: &mut Rgba) -> bool {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            events,
            ..Default::default()
        };
        let mut changed = false;
        let mut out = ctx.run_ui(input, |ui| changed = color_picker(ui, color));
        out.textures_delta.clear();
        changed
    }

    /// Öffnen allein ändert nichts, auch nicht bei halb deckendem Textmarker.
    #[test]
    fn showing_the_picker_never_changes_the_color() {
        let ctx = egui::Context::default();
        for start in [
            Rgba::with_alpha(255, 235, 59, 110),
            Rgba::rgb(27, 42, 73),
            Rgba::rgb(0, 0, 0),
            Rgba::rgb(128, 128, 128),
        ] {
            let mut c = start;
            for _ in 0..3 {
                assert!(!show(&ctx, Vec::new(), &mut c));
            }
            assert_eq!(c, start);
        }
    }

    #[test]
    fn a_click_picks_a_color_and_keeps_the_opacity() {
        let ctx = egui::Context::default();
        let mut c = Rgba::with_alpha(255, 0, 0, 110);
        show(&ctx, Vec::new(), &mut c);
        // Unten links im Feld: Schwarz.
        let pos = pos2(SIDE * 0.5, SIDE);
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        show(&ctx, vec![egui::Event::PointerMoved(pos)], &mut c);
        assert!(show(&ctx, vec![press(true)], &mut c));
        show(&ctx, vec![press(false)], &mut c);
        assert!(c.r < 20 && c.g < 20 && c.b < 20, "{c:?}");
        assert_eq!(c.a, 110);
    }

    #[test]
    fn grey_keeps_the_last_hue() {
        let blue = HsvaGamma {
            h: 0.6,
            s: 0.0,
            v: 0.5,
            a: 1.0,
        };
        let grey = Color32::from(blue);
        assert_eq!(hsv_of(grey, Some(blue)).h, 0.6);
        // Eine andere Farbe von außen setzt neu an.
        let red = hsv_of(Color32::RED, Some(blue));
        assert_eq!(Color32::from(red), Color32::RED);
    }
}
