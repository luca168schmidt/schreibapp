//! Dialog „Einstellungen“: Erscheinungsbild, Stift-Optionen, Tastenkürzel.

use super::SchreibApp;
use crate::settings::{Appearance, PreviewMode};
use crate::shortcuts::{self, Action, Binding};

/// Zustand des geöffneten Dialogs.
#[derive(Debug, Default)]
pub(crate) struct SettingsDialog {
    /// Aktion, für die gerade eine Taste erwartet wird.
    pub(crate) capturing: Option<Action>,
    /// Hinweis nach dem Belegen (z. B. „… bei X entfernt“).
    note: Option<String>,
}

impl SchreibApp {
    pub(crate) fn open_settings(&mut self) {
        self.settings_dialog = Some(SettingsDialog::default());
    }

    pub(crate) fn settings_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.settings_dialog.take() else {
            return;
        };
        if let Some(action) = dlg.capturing {
            capture_key(self, ctx, &mut dlg, action);
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("einstellungen")).show(ctx, |ui| {
            ui.set_width(580.0);
            ui.heading("Einstellungen");
            ui.add_space(8.0);
            let max_h = ui.ctx().content_rect().height() * 0.72;
            egui::ScrollArea::vertical()
                .max_height(max_h)
                .show(ui, |ui| {
                    ui.label(egui::RichText::new("Erscheinungsbild").strong());
                    ui.horizontal(|ui| {
                        for a in Appearance::ALL {
                            if ui
                                .selectable_label(self.settings.appearance == a, a.label())
                                .clicked()
                                && self.settings.appearance != a
                            {
                                self.settings.appearance = a;
                                crate::theme::set_appearance(ui.ctx(), a);
                                self.settings_changed();
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Akzentfarbe").strong());
                    ui.horizontal_wrapped(|ui| {
                        let cur = self.settings.accent;
                        for (name, c) in crate::theme::ACCENTS {
                            let rgba = ink_core::Rgba::rgb(c.r(), c.g(), c.b());
                            if crate::theme::color_dot(ui, c, cur == rgba, 34.0)
                                .on_hover_text(name)
                                .clicked()
                            {
                                self.settings.accent = rgba;
                                crate::theme::apply(ui.ctx(), &self.settings);
                                self.settings_changed();
                            }
                        }
                        let mut c = egui::Color32::from_rgb(cur.r, cur.g, cur.b);
                        if egui::color_picker::color_edit_button_srgba(
                            ui,
                            &mut c,
                            egui::color_picker::Alpha::Opaque,
                        )
                        .on_hover_text("Eigene Akzentfarbe")
                        .changed()
                        {
                            self.settings.accent = ink_core::Rgba::rgb(c.r(), c.g(), c.b());
                            crate::theme::apply(ui.ctx(), &self.settings);
                            self.settings_changed();
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Oberfläche").strong());
                    if ui
                        .checkbox(
                            &mut self.settings.floating_toolbar,
                            "Werkzeugleiste schwebend (abgerundet, mit Schatten)",
                        )
                        .changed()
                    {
                        self.settings_changed();
                    }
                    super::toolbar_profile_ui::profiles_ui(self, ui);
                    if ui
                        .checkbox(
                            &mut self.settings.animations,
                            "Animationen (kurze Übergänge bei Menüs, Tabs und Werkzeugen)",
                        )
                        .changed()
                    {
                        crate::theme::apply(ui.ctx(), &self.settings);
                        self.settings_changed();
                    }
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("Speichern").strong());
                    let root = self
                        .library_root()
                        .map_or_else(|| "–".to_owned(), |r| r.display().to_string());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Standardordner für neue Notizen: {root}"));
                        if ui.link("ändern …").clicked()
                            && let Some(dir) = self.file_dialog().pick_folder()
                        {
                            self.settings.library_dir = Some(dir.clone());
                            self.settings.library_folder = None;
                            self.remember_dir(&dir);
                            self.library.refresh();
                            self.settings_changed();
                        }
                    });
                    ui.weak(
                        "Geöffnete Notizen und PDFs werden immer dort gespeichert, wo sie herkommen.",
                    );
                    if ui
                        .checkbox(
                            &mut self.settings.keep_pdf_original,
                            "Vor dem ersten Speichern in eine fremde PDF das Original aufheben",
                        )
                        .on_hover_text(format!(
                            "Im Ordner der PDF gibt es nur die eine Datei. Das Original liegt in {}",
                            self.library_root().map_or_else(
                                || "–".to_owned(),
                                |r| crate::library::originals_dir(&r).display().to_string()
                            )
                        ))
                        .changed()
                    {
                        self.settings_changed();
                    }
                    if ui
                        .checkbox(
                            &mut self.settings.export_shrink_images,
                            "Bilder beim PDF-Export verkleinern (~150 dpi, Fotos als JPEG) – \
                             nur für den Export, die Notiz selbst behält die Originalbilder",
                        )
                        .changed()
                    {
                        self.settings_changed();
                    }
                    if cfg!(windows) {
                        file_association_ui(self, ui);
                    }
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("Stift").strong());
                    pen_options(self, ui);
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("Farbpalette").strong());
                    super::palette_file::palette_row(self, ui);
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("Finger").strong());
                    if ui
                        .checkbox(
                            &mut self.settings.touch_tap_gestures,
                            "Mit zwei Fingern tippen = Rückgängig, mit drei Fingern = Wiederholen",
                        )
                        .changed()
                    {
                        self.settings_changed();
                    }
                    ui.weak(
                        "Ein Finger scrollt (mit Schwung), zwei Finger zoomen. Geschrieben \
                         wird nur mit dem Stift.",
                    );
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("Langdruck-Menü").strong());
                    touch_menu_options(self, ui);
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new("PDF").strong());
                    if ui
                        .checkbox(&mut self.settings.pdf_gestures, super::pdf_gesture::TOGGLE_LABEL)
                        .changed()
                    {
                        self.settings_changed();
                    }
                    ui.weak(super::pdf_gesture::TOGGLE_HELP);
                    ui.add_space(10.0);

                    if cfg!(windows) {
                        ui.label(egui::RichText::new("Bildschirmausschnitt").strong());
                        if ui
                            .checkbox(
                                &mut self.settings.snip_from_clipboard,
                                "Bildschirmausschnitt aus der Zwischenablage automatisch einfügen",
                            )
                            .changed()
                        {
                            self.settings_changed();
                        }
                        ui.weak(
                            "Mit Win+Umschalt+S (oder dem oberen Stiftknopf) einen Ausschnitt \
                             machen und zur Schreibapp zurückkehren: Er landet in der Mitte \
                             der sichtbaren Seite.",
                        );
                        ui.add_space(10.0);
                    }

                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Tastenkürzel").strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add_enabled(
                                    !self.settings.shortcuts.is_empty(),
                                    egui::Button::new("Alle zurücksetzen"),
                                )
                                .clicked()
                            {
                                self.settings.shortcuts.clear();
                                dlg.capturing = None;
                                dlg.note = None;
                                self.settings_changed();
                            }
                        });
                    });
                    ui.label(
                        egui::RichText::new(
                            "Auf ein Kürzel tippen und die neue Tastenkombination drücken. \
                     Kopieren, Ausschneiden, Einfügen und Entf bleiben fest.",
                        )
                        .small()
                        .weak(),
                    );
                    shortcut_grid(self, ui, &mut dlg);
                });
            if let Some(n) = &dlg.note {
                ui.label(egui::RichText::new(n).color(crate::theme::accent()));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Exportieren …")
                    .on_hover_text("Einstellungen als Datei sichern (ohne Ordner und offene Tabs)")
                    .clicked()
                {
                    export_settings(self);
                }
                if ui
                    .button("Importieren …")
                    .on_hover_text("Einstellungen aus einer Datei übernehmen")
                    .clicked()
                {
                    import_settings(self, ui.ctx());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Fertig").clicked() {
                        close = true;
                    }
                });
            });
        });
        // Esc schließt den Dialog nur, wenn keine Taste erwartet wird.
        if modal.should_close() && dlg.capturing.is_none() {
            close = true;
        }
        if !close {
            self.settings_dialog = Some(dlg);
        }
    }
}

fn export_settings(app: &mut SchreibApp) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Schreibapp-Einstellungen", &["json"])
        .set_file_name("schreibapp-einstellungen.json")
        .save_file()
    else {
        return;
    };
    let result = serde_json::to_vec_pretty(&app.settings.portable())
        .map_err(|e| e.to_string())
        .and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| e.to_string()));
    match result {
        Ok(()) => app.set_status("Einstellungen exportiert", false),
        Err(e) => app.set_status(format!("Export fehlgeschlagen: {e}"), true),
    }
}

fn import_settings(app: &mut SchreibApp, ctx: &egui::Context) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("Schreibapp-Einstellungen", &["json"])
        .pick_file()
    else {
        return;
    };
    let result = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|b| app.settings.import_json(&b).map_err(|e| e.to_string()));
    match result {
        Ok(()) => {
            crate::theme::apply(ctx, &app.settings);
            app.settings_changed();
            app.set_status("Einstellungen importiert", false);
        }
        Err(e) => app.set_status(format!("Import fehlgeschlagen: {e}"), true),
    }
}

/// Welche Aktionen das Langdruck-Menü zeigt und welche in der Symbolzeile stehen.
fn touch_menu_options(app: &mut SchreibApp, ui: &mut egui::Ui) {
    use crate::touch_actions::{MAX_QUICK, MenuContext, MenuItem};
    ui.weak(format!(
        "Langer Fingerdruck öffnet das Menü. Bis zu {MAX_QUICK} Aktionen je Menü stehen als \
         Symbole oben, der Rest darunter bzw. unter „Mehr“."
    ));
    let mut changed = false;
    for (ctx, title) in [
        (MenuContext::Selection, "Auf Auswahl/Objekt"),
        (MenuContext::Empty, "Auf leerer Fläche"),
        (MenuContext::Page, "Seite"),
    ] {
        egui::CollapsingHeader::new(title)
            .id_salt(("langdruck", title))
            .show(ui, |ui| {
                egui::Grid::new(("langdruck-grid", title))
                    .num_columns(3)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        ui.weak("Aktion");
                        ui.weak("Anzeigen");
                        ui.weak("Symbolzeile");
                        ui.end_row();
                        for item in MenuItem::ALL.into_iter().filter(|i| i.context() == ctx) {
                            ui.label(item.label());
                            let mut shown = !app.settings.touch_menu_hidden.contains(&item);
                            if ui.checkbox(&mut shown, "").changed() {
                                app.settings.touch_menu_hidden.retain(|i| *i != item);
                                if !shown {
                                    app.settings.touch_menu_hidden.push(item);
                                }
                                changed = true;
                            }
                            let mut quick = app.settings.touch_menu_quick.contains(&item);
                            let full = MenuItem::ALL
                                .into_iter()
                                .filter(|i| {
                                    i.context() == ctx && app.settings.touch_menu_quick.contains(i)
                                })
                                .count()
                                >= MAX_QUICK;
                            if ui
                                .add_enabled(
                                    shown && (quick || !full),
                                    egui::Checkbox::new(&mut quick, ""),
                                )
                                .on_disabled_hover_text(format!(
                                    "Höchstens {MAX_QUICK} Symbole je Menü"
                                ))
                                .changed()
                            {
                                app.settings.touch_menu_quick.retain(|i| *i != item);
                                if quick {
                                    app.settings.touch_menu_quick.push(item);
                                }
                                changed = true;
                            }
                            ui.end_row();
                        }
                    });
            });
    }
    if ui.button("Langdruck-Menü zurücksetzen").clicked() {
        app.settings.touch_menu_quick = crate::touch_actions::default_quick();
        app.settings.touch_menu_hidden.clear();
        changed = true;
    }
    if changed {
        app.settings_changed();
    }
}

fn pen_options(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let before = (
        app.settings.preview,
        app.settings.predict_ms,
        app.settings.show_diagnostics,
        app.settings.buttons,
    );
    ui.horizontal(|ui| {
        ui.label("Radierer-Vorschau");
        egui::ComboBox::from_id_salt("vorschau-art")
            .selected_text(app.settings.preview.label())
            .show_ui(ui, |ui| {
                for m in PreviewMode::ALL {
                    ui.selectable_value(&mut app.settings.preview, m, m.label());
                }
            });
        if app.settings.preview == PreviewMode::Prognose {
            ui.label("Vorlauf");
            ui.add(
                egui::DragValue::new(&mut app.settings.predict_ms)
                    .range(0.0..=60.0)
                    .speed(0.5)
                    .suffix(" ms"),
            );
        }
    });
    super::buttons_ui::button_grid(app, ui);
    let mut changed = false;
    changed |= ui
        .checkbox(
            &mut app.settings.menu_outside_draws,
            "Neben einem offenen Menü gleich schreiben (sonst schließt der Stift nur das Menü)",
        )
        .changed();
    changed |= ui
        .checkbox(
            &mut app.settings.pen_hover_preview,
            "Stift-Vorschau beim Schweben (Punkt in Strichbreite und Farbe)",
        )
        .changed();
    changed |= ui
        .checkbox(
            &mut app.settings.perf_overlay,
            "Leistungsanzeige (FPS, Frame-Zeit, Latenz, Speicher)",
        )
        .changed();
    changed |= ui
        .checkbox(
            &mut app.settings.show_diagnostics,
            "Stift-Diagnose anzeigen",
        )
        .changed();
    if changed {
        app.settings_changed();
    }
    if before
        != (
            app.settings.preview,
            app.settings.predict_ms,
            app.settings.show_diagnostics,
            app.settings.buttons,
        )
    {
        app.settings_changed();
    }
}

fn shortcut_grid(app: &mut SchreibApp, ui: &mut egui::Ui, dlg: &mut SettingsDialog) {
    egui::Grid::new("kuerzel")
        .num_columns(3)
        .spacing([12.0, 6.0])
        .striped(true)
        .show(ui, |ui| {
            for action in Action::ALL {
                ui.label(action.label());
                let current = shortcuts::binding(&app.settings.shortcuts, action);
                let capturing = dlg.capturing == Some(action);
                let text = if capturing {
                    "Taste drücken … (Esc)".to_owned()
                } else {
                    current.map_or_else(|| "—".to_owned(), Binding::label)
                };
                let btn = egui::Button::new(text)
                    .min_size(egui::vec2(190.0, 0.0))
                    .selected(capturing);
                if ui.add(btn).clicked() {
                    dlg.capturing = if capturing { None } else { Some(action) };
                    dlg.note = None;
                }
                ui.horizontal(|ui| {
                    let is_default = current == action.default_binding();
                    if ui
                        .add_enabled(!is_default, egui::Button::new("Standard").small())
                        .clicked()
                    {
                        let moved = shortcuts::assign(
                            &mut app.settings.shortcuts,
                            action,
                            action.default_binding(),
                        );
                        dlg.note = moved.map(|m| moved_note(m, action));
                        dlg.capturing = None;
                        app.settings_changed();
                    }
                    if ui
                        .add_enabled(current.is_some(), egui::Button::new("Entfernen").small())
                        .clicked()
                    {
                        shortcuts::assign(&mut app.settings.shortcuts, action, None);
                        dlg.capturing = None;
                        dlg.note = None;
                        app.settings_changed();
                    }
                });
                ui.end_row();
            }
        });
}

fn moved_note(from: Action, to: Action) -> String {
    format!(
        "Das Kürzel war bei „{}“ belegt und gilt jetzt für „{}“.",
        from.label(),
        to.label()
    )
}

/// Wartet auf eine Tastenkombination und belegt sie.
fn capture_key(
    app: &mut SchreibApp,
    ctx: &egui::Context,
    dlg: &mut SettingsDialog,
    action: Action,
) {
    let pressed = ctx.input_mut(|i| {
        let mut hit = None;
        i.events.retain(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if hit.is_none() => {
                hit = Some((*key, *modifiers));
                false
            }
            egui::Event::Key { .. } | egui::Event::Text(_) => false,
            _ => true,
        });
        hit
    });
    let Some((key, mods)) = pressed else { return };
    dlg.capturing = None;
    if key == egui::Key::Escape {
        return;
    }
    if !shortcuts::assignable(key) {
        dlg.note = Some("Diese Taste kann nicht belegt werden.".to_owned());
        return;
    }
    let b = Binding::new(mods, key);
    let moved = shortcuts::assign(&mut app.settings.shortcuts, action, Some(b));
    dlg.note = moved.map(|m| moved_note(m, action));
    app.settings_changed();
}

/// Windows: Schreibapp im Explorer anbieten (Doppelklick, „Öffnen mit“).
fn file_association_ui(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut on = app.settings.file_association;
    if ui
        .checkbox(
            &mut on,
            "Im Explorer anbieten: .snote-Notizen per Doppelklick, PDFs unter „Öffnen mit“",
        )
        .changed()
    {
        let result = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| {
                if on {
                    crate::assoc::register(&exe)
                } else {
                    crate::assoc::unregister(&exe)
                }
            });
        match result {
            Ok(()) => {
                app.settings.file_association = on;
                app.settings_changed();
                app.set_status(
                    if on {
                        "Im Explorer eingetragen"
                    } else {
                        "Aus dem Explorer entfernt"
                    },
                    false,
                );
            }
            Err(e) => app.set_status(format!("Dateizuordnung: {e}"), true),
        }
    }
    if app.settings.file_association {
        ui.horizontal_wrapped(|ui| {
            ui.weak("Als Standard für alle PDFs festlegen geht nur in den Windows-Einstellungen:");
            if ui.link("Standard-Apps öffnen …").clicked() {
                crate::assoc::open_default_apps_settings();
            }
        });
    }
}
