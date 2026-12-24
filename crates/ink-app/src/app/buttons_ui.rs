//! Einstellungen → Stift: Belegung von Seitentaste und Maustasten
//! (Logik in [`crate::buttons`]).

use super::SchreibApp;
use crate::buttons::{BindingKind, Button, ButtonBinding};
use crate::shortcuts::Action;
use ink_core::Rgba;

/// Tabelle „Taste → Belegung“. Änderungen landen direkt in den Einstellungen;
/// gespeichert wird vom Aufrufer (Vergleich vorher/nachher).
pub(super) fn button_grid(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let fallback = app
        .settings
        .favorites
        .first()
        .copied()
        .unwrap_or(Rgba::BLACK);
    egui::Grid::new("tasten-belegung")
        .num_columns(3)
        .spacing([12.0, 6.0])
        .show(ui, |ui| {
            for button in Button::ALL {
                let mut binding = app.settings.buttons.get(button);
                let label = ui.label(button.label());
                if button == Button::Barrel {
                    label.on_hover_text(
                        "Seitentaste gedrückt halten und schreiben: gilt nur für diesen Strich, \
                         danach wieder das gewählte Werkzeug. Eine Aktion läuft beim Aufsetzen.",
                    );
                } else {
                    label.on_hover_text("Drücken über der Schreibfläche");
                }
                let mut kind = binding.kind();
                egui::ComboBox::from_id_salt(("taste-art", button.label()))
                    .selected_text(kind.label())
                    .show_ui(ui, |ui| {
                        for k in BindingKind::ALL {
                            ui.selectable_value(&mut kind, k, k.label());
                        }
                    });
                binding = binding.with_kind(kind, fallback);
                ui.horizontal_wrapped(|ui| match &mut binding {
                    ButtonBinding::Color(c) => {
                        // Viele Favoriten brechen um, statt aus dem Fenster zu laufen.
                        ui.set_max_width(240.0);
                        for &fav in &app.settings.favorites {
                            if crate::toolbar::swatch(ui, fav, rgb_eq(fav, *c), 18.0).clicked() {
                                *c = fav;
                            }
                        }
                        crate::color_ui::color_button(ui, c, "Eigene Farbe");
                    }
                    ButtonBinding::Action(a) => {
                        egui::ComboBox::from_id_salt(("taste-aktion", button.label()))
                            .selected_text(a.label())
                            .show_ui(ui, |ui| {
                                for x in Action::ALL {
                                    ui.selectable_value(a, x, x.label());
                                }
                            });
                    }
                    _ => {}
                });
                *app.settings.buttons.get_mut(button) = binding;
                ui.end_row();
            }
        });
}

fn rgb_eq(a: Rgba, b: Rgba) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}
