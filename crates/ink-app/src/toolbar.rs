//! Werkzeugleisten und Statusleiste.

use crate::app::{PendingAction, SchreibApp};
use crate::canvas;
use crate::settings::{Preset, PreviewMode};
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{Color32, PopupCloseBehavior, Sense, Vec2};
use ink_core::eraser::EraserMode;
use ink_core::{PenKind, Rgba};
use std::time::Duration;

pub(crate) fn to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn from_color32(c: Color32) -> Rgba {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    Rgba::with_alpha(r, g, b, a)
}

/// Kleines Farbfeld; gibt die Antwort zurück (für Klick/Rechtsklick).
pub(crate) fn swatch(ui: &mut egui::Ui, c: Rgba, selected: bool, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, Color32::WHITE);
    painter.rect_filled(rect, 4.0, to_color32(c));
    let stroke = if selected {
        egui::Stroke::new(2.0, ui.visuals().selection.stroke.color)
    } else {
        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Outside);
    resp
}

pub fn file_row(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    ui.horizontal_wrapped(|ui| {
        if ui.button("Neu").on_hover_text("Strg+N").clicked() {
            app.request(&ctx, PendingAction::New);
        }
        if ui.button("Öffnen …").on_hover_text("Strg+O").clicked() {
            app.request(&ctx, PendingAction::Open);
        }
        if ui.button("Speichern").on_hover_text("Strg+S").clicked() {
            app.save(false);
        }
        if ui
            .button("Speichern unter …")
            .on_hover_text("Strg+Umschalt+S")
            .clicked()
        {
            app.save(true);
        }
        ui.separator();
        if ui
            .add_enabled(app.tab.history.can_undo(), egui::Button::new("Rückgängig"))
            .on_hover_text("Strg+Z")
            .clicked()
        {
            app.undo();
        }
        if ui
            .add_enabled(app.tab.history.can_redo(), egui::Button::new("Wiederholen"))
            .on_hover_text("Strg+Y / Strg+Umschalt+Z")
            .clicked()
        {
            app.redo();
        }
        ui.separator();
        if ui.button("−").on_hover_text("Verkleinern").clicked() {
            app.tab.camera.zoom = (app.tab.camera.zoom / 1.25).max(canvas::MIN_ZOOM);
        }
        ui.label(format!("{:.0} %", app.tab.camera.zoom * 100.0));
        if ui.button("+").on_hover_text("Vergrößern").clicked() {
            app.tab.camera.zoom = (app.tab.camera.zoom * 1.25).min(canvas::MAX_ZOOM);
        }
        if ui.button("Seitenbreite").on_hover_text("Strg+0").clicked() {
            app.tab.needs_fit = true;
        }
        ui.separator();
        if ui
            .toggle_value(&mut app.settings.show_sidebar, "Seiten")
            .on_hover_text("Seitenleiste ein-/ausblenden")
            .changed()
        {
            app.settings_changed();
        }
        crate::pages_ui::page_menu(app, ui);
        ui.separator();
        pdf_controls(app, ui);
        ui.separator();
        if ui
            .toggle_value(&mut app.settings.show_diagnostics, "Stift-Diagnose")
            .changed()
        {
            app.settings_changed();
        }
    });
}

/// PDF importieren, exportieren, durchsuchen.
fn pdf_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let why = app.pdf.unavailable.clone();
    let ok = app.pdf.available();
    let hover = |r: egui::Response, text: &str| match &why {
        Some(w) => r.on_disabled_hover_text(w.as_str()),
        None => r.on_hover_text(text),
    };
    if hover(
        ui.add_enabled(ok, egui::Button::new("PDF importieren …")),
        "PDF öffnen: in ein leeres Dokument oder nach der aktuellen Seite einfügen",
    )
    .clicked()
    {
        app.import_pdf_dialog();
    }
    let cur = app.tab.current_page;
    let sel = app.selected_indices();
    ui.add_enabled_ui(ok, |ui| {
        MenuButton::new("Exportieren …")
            .config(MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClick))
            .ui(ui, |ui| {
                if ui.button("Als PDF (alle Seiten)").clicked() {
                    app.export_dialog(ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions::default()));
                }
                let (label, pages) = if sel.len() > 1 {
                    (
                        format!("Als PDF ({} ausgewählte Seiten)", sel.len()),
                        sel.clone(),
                    )
                } else {
                    (format!("Als PDF (nur Seite {})", cur + 1), vec![cur])
                };
                if ui.button(label).clicked() {
                    app.export_dialog(ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions {
                        pages: Some(pages),
                    }));
                }
                ui.separator();
                for (label, dpi) in [
                    ("Seite als PNG (150 dpi)", 150.0),
                    ("Seite als PNG (300 dpi)", 300.0),
                ] {
                    if ui.button(label).clicked() {
                        app.export_dialog(ink_pdf::ExportKind::Png { page: cur, dpi });
                    }
                }
            });
    });
    if ok && !app.tab.doc.used_assets().is_empty() {
        let resp = ui.add(
            egui::TextEdit::singleline(&mut app.search_input)
                .hint_text("Im PDF suchen")
                .desired_width(130.0),
        );
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter || ui.button("Suchen").clicked() {
            let q = app.search_input.clone();
            if let Err(e) = app.pdf.search(&app.tab.doc, &q) {
                app.set_status(e, true);
            }
        }
        let n = app.pdf.hits.len();
        if app.pdf.searching {
            ui.spinner();
        } else if n > 0 {
            if ui
                .small_button("<")
                .on_hover_text("Vorheriger Treffer")
                .clicked()
            {
                let i = (app.pdf.hit_cursor + n - 1) % n;
                app.show_hit(i);
            }
            ui.label(format!("{}/{n}", app.pdf.hit_cursor + 1));
            if ui
                .small_button(">")
                .on_hover_text("Nächster Treffer")
                .clicked()
            {
                let i = (app.pdf.hit_cursor + 1) % n;
                app.show_hit(i);
            }
        }
    }
}

pub fn pen_row(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        for pen in PenKind::ALL {
            let selected = !app.settings.eraser_active && app.settings.active_pen == pen;
            if ui.selectable_label(selected, pen.label()).clicked() {
                app.settings.active_pen = pen;
                app.settings.eraser_active = false;
                app.settings_changed();
            }
        }
        if ui
            .selectable_label(app.settings.eraser_active, "Radierer")
            .on_hover_text(
                "Die Radierer-Rückseite des Stifts radiert immer, mit dem hier gewählten Modus.",
            )
            .clicked()
        {
            app.settings.eraser_active = true;
            app.settings_changed();
        }
        ui.separator();

        if app.settings.eraser_active {
            eraser_controls(app, ui);
        } else {
            pen_controls(app, ui);
        }
        ui.separator();
        scribble_controls(app, ui);
    });
}

fn eraser_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut changed = false;
    for mode in [EraserMode::Partial, EraserMode::WholeStroke] {
        changed |= ui
            .selectable_value(&mut app.settings.eraser_mode, mode, mode.label())
            .changed();
    }
    ui.label("Größe");
    changed |= ui
        .add(
            egui::Slider::new(&mut app.settings.eraser_size, 2.0..=60.0)
                .suffix(" pt")
                .max_decimals(0),
        )
        .changed();
    if changed {
        app.settings_changed();
    }
}

fn scribble_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut changed = ui
        .checkbox(&mut app.settings.scribble_enabled, "Durchstreichen löscht")
        .on_hover_text(
            "Schnelles Hin-und-her-Kritzeln über Geschriebenem löscht die überdeckten Striche.",
        )
        .changed();
    if app.settings.scribble_enabled {
        let mut pct = app.settings.scribble_sensitivity * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .suffix(" %")
                    .max_decimals(0),
            )
            .on_hover_text("Empfindlichkeit: höher = weniger Hin-und-her nötig")
            .changed()
        {
            app.settings.scribble_sensitivity = pct / 100.0;
            changed = true;
        }
    }
    if changed {
        app.settings_changed();
    }
}

fn pen_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    {
        let current = app.settings.active_style().color;
        swatch(ui, current, false, 20.0);
        color_menu(app, ui);

        // Favoriten: Klick wählt, Rechtsklick entfernt.
        let favorites = app.settings.favorites.clone();
        for (i, fav) in favorites.iter().enumerate() {
            let same = fav.r == current.r && fav.g == current.g && fav.b == current.b;
            let resp =
                swatch(ui, *fav, same, 16.0).on_hover_text(format!("{fav} – Rechtsklick entfernt"));
            if resp.clicked() {
                set_color(app, *fav);
            }
            if resp.secondary_clicked() {
                app.settings.favorites.remove(i);
                app.settings_changed();
            }
        }
        ui.separator();

        let mut changed = false;
        {
            let style = app.settings.active_style_mut();
            ui.label("Breite");
            let max = if style.pen == PenKind::Highlighter {
                40.0
            } else {
                15.0
            };
            changed |= ui
                .add(
                    egui::Slider::new(&mut style.width, 0.3..=max)
                        .suffix(" pt")
                        .max_decimals(1),
                )
                .changed();
            ui.label("Druck");
            changed |= ui
                .add(egui::Slider::new(&mut style.pressure_sensitivity, 0.0..=1.0).max_decimals(2))
                .on_hover_text("0 = gleichmäßige Breite, 1 = Breite folgt vollständig dem Druck")
                .changed();
        }
        ui.label("Glättung");
        let mut pct = app.settings.smoothing * 100.0;
        if ui
            .add(
                egui::Slider::new(&mut pct, 0.0..=100.0)
                    .suffix(" %")
                    .max_decimals(0),
            )
            .changed()
        {
            app.settings.smoothing = pct / 100.0;
            changed = true;
        }
        if changed {
            app.settings_changed();
        }
        ui.separator();
        presets_menu(app, ui);
    }
}

fn set_color(app: &mut SchreibApp, c: Rgba) {
    let style = app.settings.active_style_mut();
    // Der Textmarker behält seine Transparenz, wenn eine deckende Favoritenfarbe gewählt wird.
    let a = if style.pen == PenKind::Highlighter && c.a == 255 {
        style.color.a
    } else {
        c.a
    };
    style.color = Rgba::with_alpha(c.r, c.g, c.b, a);
    app.settings_changed();
}

fn color_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new("Farbe …").config(config).ui(ui, |ui| {
        ui.set_min_width(220.0);
        let mut c = to_color32(app.settings.active_style().color);
        if egui::color_picker::color_picker_color32(
            ui,
            &mut c,
            egui::color_picker::Alpha::OnlyBlend,
        ) {
            set_color(app, from_color32(c));
        }
        ui.horizontal(|ui| {
            ui.label("Hex");
            let current = app.settings.active_style().color.to_string();
            let resp = ui.add(
                egui::TextEdit::singleline(&mut app.hex_input)
                    .hint_text(current)
                    .desired_width(90.0),
            );
            let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (submit || ui.button("Übernehmen").clicked()) && !app.hex_input.trim().is_empty() {
                match app.hex_input.parse::<Rgba>() {
                    Ok(c) => {
                        set_color(app, c);
                        app.hex_input.clear();
                    }
                    Err(e) => app.set_status(e.to_string(), true),
                }
            }
        });
        if ui.button("★ Zu Favoriten hinzufügen").clicked() {
            let c = app.settings.active_style().color;
            if app.settings.add_favorite(c) {
                app.settings_changed();
            }
        }
    });
}

fn presets_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let config = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new("Presets …").config(config).ui(ui, |ui| {
        ui.set_min_width(240.0);
        if app.settings.presets.is_empty() {
            ui.weak("Noch keine Presets gespeichert.");
        }
        let mut apply = None;
        let mut remove = None;
        for (i, p) in app.settings.presets.iter().enumerate() {
            ui.horizontal(|ui| {
                swatch(ui, p.style.color, false, 14.0);
                let label = format!(
                    "{} · {} · {:.1} pt",
                    p.name,
                    p.style.pen.label(),
                    p.style.width
                );
                if ui.button(label).clicked() {
                    apply = Some(i);
                }
                if ui
                    .small_button("×")
                    .on_hover_text("Preset löschen")
                    .clicked()
                {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = apply
            && let Some(p) = app.settings.presets.get(i).cloned()
        {
            app.settings.apply_preset(&p);
            app.settings_changed();
            ui.close();
        }
        if let Some(i) = remove {
            app.settings.presets.remove(i);
            app.settings_changed();
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut app.preset_name)
                    .hint_text("Name")
                    .desired_width(120.0),
            );
            if ui.button("Aktuellen Stift speichern").clicked() {
                let name = if app.preset_name.trim().is_empty() {
                    format!("Preset {}", app.settings.presets.len() + 1)
                } else {
                    app.preset_name.trim().to_owned()
                };
                app.settings.presets.push(Preset {
                    name,
                    style: app.settings.active_style(),
                });
                app.preset_name.clear();
                app.settings_changed();
            }
        });
    });
}

pub fn status_bar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        if let Some((msg, err, at)) = &app.status
            && at.elapsed() < Duration::from_secs(8)
        {
            let color = if *err {
                ui.visuals().error_fg_color
            } else {
                ui.visuals().text_color()
            };
            ui.colored_label(color, msg);
            ui.separator();
        }
        let strokes: usize = app.tab.doc.pages.iter().map(ink_core::Page::item_count).sum();
        ui.label(format!(
            "{} Seite(n), {strokes} Striche",
            app.tab.doc.pages.len()
        ));
        if !app.settings.show_diagnostics {
            return;
        }
        ui.separator();
        ui.label(format!("Eingabe: {}", app.pen_backend));
        ui.separator();
        match &app.debug.last_sample {
            Some(s) => {
                ui.label(format!(
                    "{:?} · Druck {:.3}{} · Neigung {:+}°/{:+}° · {}{}· {} Hz",
                    s.phase,
                    s.pressure,
                    if s.has_pressure { "" } else { " (geschätzt)" },
                    s.tilt_x,
                    s.tilt_y,
                    if s.eraser { "RADIERER " } else { "" },
                    if s.barrel { "Seitentaste " } else { "" },
                    app.debug.sample_times.len(),
                ));
            }
            None => {
                ui.label("noch keine Stiftdaten");
            }
        }
        ui.separator();
        ui.label(format!(
            "Punkte aktiv: {} · Frame {:.1} ms",
            app.active_points(),
            app.debug.frame_ms
        ));
        ui.separator();
        let (sync_ms, chunks) = app.debug.last_sync.map_or((0.0, 0), |(st, d)| {
            (d.as_secs_f32() * 1000.0, st.rebuilt_chunks)
        });
        ui.label(format!(
            "Radieren {:.2} ms (max {:.2}) · Netz {sync_ms:.2} ms, {chunks} Block/Blöcke · Vorschau: {}",
            app.debug.erase_last.as_secs_f32() * 1000.0,
            app.debug.erase_max.as_secs_f32() * 1000.0,
            if app.debug.native_cursor { "Systemzeiger" } else { "Overlay" },
        ));
        ui.separator();
        let before = (app.settings.preview, app.settings.predict_ms);
        egui::ComboBox::from_id_salt("vorschau-art")
            .selected_text(app.settings.preview.label())
            .show_ui(ui, |ui| {
                for m in PreviewMode::ALL {
                    ui.selectable_value(&mut app.settings.preview, m, m.label());
                }
            });
        if app.settings.preview == PreviewMode::Prognose {
            ui.add(
                egui::DragValue::new(&mut app.settings.predict_ms)
                    .range(0.0..=60.0)
                    .speed(0.5)
                    .suffix(" ms"),
            )
            .on_hover_text("Vorlaufzeit der Vorhersage");
        }
        if before != (app.settings.preview, app.settings.predict_ms) {
            app.settings_changed();
        }
    });
}

/// Tab-Leiste: Bibliothek, offene Notizen (umsortierbar per Ziehen, schließbar), „+“.
pub fn tab_bar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut activate = None;
    let mut close = None;
    let mut new_note = false;
    let mut library = false;
    let mut rects = Vec::with_capacity(app.tab_count());
    let pointer = ui.ctx().pointer_interact_pos();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .selectable_label(app.show_library, "Bibliothek")
            .on_hover_text("Alle Notizen und Ordner")
            .clicked()
        {
            library = true;
        }
        ui.separator();
        egui::ScrollArea::horizontal()
            .auto_shrink([true, true])
            .max_width(ui.available_width() - 40.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..app.tab_count() {
                        let Some((title, dirty, active)) = app.tab_info(i) else {
                            continue;
                        };
                        let label = format!("{}{title}", if dirty { "• " } else { "" });
                        let frame = egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .corner_radius(4.0)
                            .fill(if active {
                                ui.visuals().selection.bg_fill.gamma_multiply(0.5)
                            } else {
                                ui.visuals().faint_bg_color
                            });
                        let inner = frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let r = ui.add(
                                    egui::Label::new(egui::RichText::new(label).strong())
                                        .truncate()
                                        .selectable(false)
                                        .sense(Sense::click_and_drag()),
                                );
                                let x = ui
                                    .add(egui::Button::new("×").frame(false).small())
                                    .on_hover_text("Schließen (Strg+W)");
                                (r, x)
                            })
                            .inner
                        });
                        let (label_resp, close_resp) = inner.inner;
                        let rect = inner.response.rect;
                        rects.push((i, rect));
                        if close_resp.clicked() || label_resp.middle_clicked() {
                            close = Some(i);
                        } else if label_resp.clicked() {
                            activate = Some(i);
                        }
                        if label_resp.drag_started() {
                            app.tab_drag = Some(i);
                            activate = Some(i);
                        }
                    }
                });
            });
        if ui
            .button("+")
            .on_hover_text("Neue Notiz (Strg+N)")
            .clicked()
        {
            new_note = true;
        }
    });

    // Umsortieren: gezogenen Tab an die Stelle des Tabs unter dem Zeiger setzen.
    if let Some(from) = app.tab_drag {
        if ui.input(|i| i.pointer.any_down()) {
            if let Some(p) = pointer
                && let Some(&(to, _)) = rects.iter().find(|(_, r)| r.x_range().contains(p.x))
                && to != from
            {
                app.move_tab(from, to);
                app.tab_drag = Some(to);
            }
        } else {
            app.tab_drag = None;
        }
    }

    if library {
        app.open_library();
    }
    if let Some(i) = activate {
        app.activate(i);
    }
    if let Some(i) = close {
        app.close_tab(i);
    }
    if new_note {
        let ctx = ui.ctx().clone();
        app.request(&ctx, PendingAction::New);
    }
}
