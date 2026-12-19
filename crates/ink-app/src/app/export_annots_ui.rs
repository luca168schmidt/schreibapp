//! Export-Dialog: Anmerkungen einbrennen (Standard) oder als bearbeitbare
//! PDF-Anmerkungen schreiben.

use super::SchreibApp;

/// Häkchen im Export-Menü (gespeichert in den Einstellungen).
pub(crate) fn mode_checkbox(app: &mut SchreibApp, ui: &mut egui::Ui) {
    if ui
        .checkbox(
            &mut app.settings.export_editable_annots,
            "Anmerkungen bearbeitbar exportieren",
        )
        .on_hover_text(
            "Handschrift, Markierungen und Textfelder als echte PDF-Anmerkungen \
             (in anderen PDF-Programmen verschieb- und löschbar). Aus: eingebrannt wie bisher.",
        )
        .changed()
    {
        app.settings_changed();
    }
}

/// Übernimmt die Wahl in die PDF-Export-Einstellungen.
pub(crate) fn apply(app: &SchreibApp, kind: &mut ink_pdf::ExportKind) {
    if let ink_pdf::ExportKind::Pdf(o) = kind {
        o.editable_annots = app.settings.export_editable_annots;
    }
}
