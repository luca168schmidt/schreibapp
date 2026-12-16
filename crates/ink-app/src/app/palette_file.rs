//! Einstellungen → Farbpalette: Favoritenfarben als GIMP-Palette (`.gpl`)
//! exportieren und importieren (Format in [`crate::gpl`]).

use super::SchreibApp;

/// Zeile mit Export/Import im Einstellungsdialog.
pub(super) fn palette_row(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(format!("{} Favoritenfarben", app.settings.favorites.len()));
        if ui
            .button("Exportieren …")
            .on_hover_text("Favoritenfarben als GIMP-Palette (.gpl) speichern")
            .clicked()
        {
            export_palette(app);
        }
        if ui
            .button("Importieren …")
            .on_hover_text(
                "Farben aus einer GIMP-Palette (.gpl) zu den Favoriten hinzufügen \
                 (vorhandene bleiben, doppelte werden übersprungen)",
            )
            .clicked()
        {
            import_palette(app);
        }
    });
}

fn export_palette(app: &mut SchreibApp) {
    let Some(path) = app
        .file_dialog()
        .add_filter("GIMP-Palette", &["gpl"])
        .set_file_name("schreibapp-farben.gpl")
        .save_file()
    else {
        return;
    };
    app.remember_dir(&path);
    let text = crate::gpl::write("Schreibapp", &app.settings.favorites);
    match std::fs::write(&path, text) {
        Ok(()) => app.set_status("Farbpalette exportiert", false),
        Err(e) => app.set_status(format!("Export fehlgeschlagen: {e}"), true),
    }
}

fn import_palette(app: &mut SchreibApp) {
    let Some(path) = app
        .file_dialog()
        .add_filter("GIMP-Palette", &["gpl"])
        .pick_file()
    else {
        return;
    };
    app.remember_dir(&path);
    let result = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .and_then(|t| crate::gpl::parse(&t).map_err(|e| e.to_string()));
    match result {
        Ok(pal) => {
            let added = crate::gpl::merge_into(&mut app.settings.favorites, &pal);
            app.settings_changed();
            let msg = match added {
                0 => "Alle Farben der Palette sind schon Favoriten".to_owned(),
                1 => "1 Farbe importiert".to_owned(),
                n => format!("{n} Farben importiert"),
            };
            app.set_status(msg, false);
        }
        Err(e) => app.set_status(format!("Import fehlgeschlagen: {e}"), true),
    }
}
