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
                ui.horizontal(|ui| match &mut binding {
                    ButtonBinding::Color(c) => {
                        crate::color_ui::color_button(ui, c, "Eigene Farbe");
                        // Reihen zu neun, damit viele Favoriten im Fenster bleiben.
                        ui.vertical(|ui| {
                            ui.spacing_mut().interact_size.y = 20.0;
                            for row in app.settings.favorites.chunks(9) {
                                ui.horizontal(|ui| {
                                    for &fav in row {
                                        let same = rgb_eq(fav, *c);
                                        if crate::toolbar::swatch(ui, fav, same, 18.0).clicked() {
                                            *c = fav;
                                        }
                                    }
                                });
                            }
                        });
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
