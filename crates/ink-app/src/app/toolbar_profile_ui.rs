//! Werkzeugleisten-Profile: Wechsel bei Drehung und Einstellungen
//! (Logik in [`crate::toolbar_profiles`]).

use super::SchreibApp;
use crate::toolbar_profiles::{Orientation, ToolbarItem};

impl SchreibApp {
    /// Einmal je Frame vor der Werkzeugleiste: Ausrichtung aus der
    /// Fenstergröße. Hat sie sich gedreht, gilt das Profil der neuen
    /// Ausrichtung; sonst landet eine geänderte Wahl „schwebend“ (Häkchen
    /// in den Einstellungen) im gerade geltenden Profil.
    pub(crate) fn follow_orientation(&mut self, ctx: &egui::Context) {
        let r = ctx.content_rect();
        let Some(o) = Orientation::of(r.width(), r.height()) else {
            return;
        };
        let turned = self.orientation != Some(o);
        self.orientation = Some(o);
        let profile = self.settings.toolbar_profiles.active_mut(o);
        if profile.floating == self.settings.floating_toolbar {
            return;
        }
        if turned {
            self.settings.floating_toolbar = profile.floating;
        } else {
            profile.floating = self.settings.floating_toolbar;
        }
        self.settings_changed();
    }

    /// Ob die Werkzeugleiste dieses Element im geltenden Profil zeigt.
    pub(crate) fn toolbar_shows(&self, item: ToolbarItem) -> bool {
        self.settings
            .toolbar_profiles
            .active(self.orientation.unwrap_or(Orientation::Landscape))
            .shows(item)
    }
}

/// Einstellungen → Oberfläche: automatischer Wechsel und je Ausrichtung
/// „schwebend“ und die sichtbaren Elemente.
pub(super) fn profiles_ui(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let before = app.settings.toolbar_profiles.clone();
    let now = app.orientation.unwrap_or(Orientation::Landscape);
    ui.checkbox(
        &mut app.settings.toolbar_profiles.auto_rotate,
        format!(
            "Werkzeugleiste beim Drehen des Geräts wechseln (Hoch-/Querformat, jetzt: {})",
            now.label()
        ),
    );
    if app.settings.toolbar_profiles.auto_rotate {
        egui::CollapsingHeader::new("Werkzeugleisten-Profile")
            .id_salt("leisten-profile")
            .show(ui, |ui| {
                egui::Grid::new("leisten-profile-grid")
                    .num_columns(3)
                    .spacing([16.0, 4.0])
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label("");
                        for o in [Orientation::Landscape, Orientation::Portrait] {
                            ui.strong(o.label());
                        }
                        ui.end_row();
                        ui.label("Schwebend");
                        for o in [Orientation::Landscape, Orientation::Portrait] {
                            let p = app.settings.toolbar_profiles.get_mut(o);
                            ui.checkbox(&mut p.floating, "");
                        }
                        ui.end_row();
                        for item in ToolbarItem::all() {
                            ui.label(item.label());
                            for o in [Orientation::Landscape, Orientation::Portrait] {
                                let p = app.settings.toolbar_profiles.get_mut(o);
                                let mut shown = p.shows(item);
                                if ui.checkbox(&mut shown, "").changed() {
                                    p.set_shown(item, shown);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
    }
    if app.settings.toolbar_profiles != before {
        // Neues geltendes Profil sofort anwenden (auch „schwebend“).
        app.settings.floating_toolbar = app.settings.toolbar_profiles.active(now).floating;
        app.settings_changed();
    }
}
