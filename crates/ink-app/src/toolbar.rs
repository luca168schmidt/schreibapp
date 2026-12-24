//! Werkzeugleisten und Statusleiste.

use crate::app::take_back::TakeBack;
use crate::app::{PendingAction, SchreibApp};
use crate::canvas::ZoomTo;
use crate::settings::{Preset, Tool};
use crate::theme::{ICON_BUTTON, Icon, color_dot, divider, icon_button, icon_button_sized};
use crate::toolbar_fold::{Fold, Folded};
use egui::{Color32, Sense, Vec2};
use ink_core::eraser::{EraserFilter, EraserMode};
use ink_core::{PenKind, Rgba};
use std::time::Duration;

pub(crate) fn to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// Kleines Farbfeld; gibt die Antwort zurück (für Klick/Rechtsklick).
pub(crate) fn swatch(ui: &mut egui::Ui, c: Rgba, selected: bool, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let painter = ui.painter();
    let r = f32::from(crate::theme::RADIUS_S).min(size * 0.3);
    painter.rect_filled(rect, r, Color32::WHITE);
    painter.rect_filled(rect, r, to_color32(c));
    let stroke = if selected {
        egui::Stroke::new(2.0, ui.visuals().selection.stroke.color)
    } else {
        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    painter.rect_stroke(rect, r, stroke, egui::StrokeKind::Outside);
    resp
}

fn pen_icon(pen: PenKind, tip: Color32) -> Icon {
    match pen {
        PenKind::Fountain => Icon::Fountain(tip),
        PenKind::Ballpoint => Icon::Ballpoint(tip),
        PenKind::Pencil => Icon::Pencil(tip),
        PenKind::Highlighter => Icon::Highlighter(tip),
    }
}

/// Wählt dieser Druck das Werkzeug? Langes Drücken öffnet gleich seine
/// Einstellungen, statt dass man es wählen und noch einmal antippen muss.
#[derive(Clone, Copy, PartialEq)]
enum Pressed {
    No,
    Tap,
    Hold,
}

fn pressed(resp: &egui::Response, selected: bool) -> Pressed {
    if crate::press::held(resp) {
        Pressed::Hold
    } else if resp.clicked() && !selected {
        Pressed::Tap
    } else {
        Pressed::No
    }
}

/// Nach der Wahl eines Werkzeugs: offene Menüs schließen, bei langem Drücken das
/// eigene öffnen.
fn after_choice(resp: &egui::Response, how: Pressed) {
    egui::Popup::close_all(&resp.ctx);
    if how == Pressed::Hold {
        egui::Popup::open_id(&resp.ctx, egui::Popup::default_response_id(resp));
    }
}

/// Popover unter einem Knopf der Leiste.
fn popover(resp: &egui::Response, content: impl FnOnce(&mut egui::Ui)) {
    crate::menu_ui::popover(resp, 260.0, content);
}

/// Eine schlanke Werkzeugleiste: links Ansicht/Rückgängig, Mitte Werkzeuge und
/// Farben, rechts Seite, Suche und Menü. Einstellungen liegen in Popovers.
///
/// Reicht die Breite nicht, klappen seltene Teile ein (siehe `toolbar_fold`).
pub fn toolbar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let search_below = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        use crate::toolbar_profiles::ToolbarItem;
        let fold_id = egui::Id::unique("werkzeugleiste-eingeklappt");
        let (folded, hidden): (Folded, usize) = ui.data(|d| d.get_temp(fold_id)).unwrap_or_default();
        let (start, free) = (ui.cursor().min.x, ui.available_width());
        if app.toolbar_shows(ToolbarItem::Sidebar)
            && icon_button(ui, Icon::Sidebar, app.settings.show_sidebar)
                .on_hover_text("Seitenleiste ein-/ausblenden")
                .clicked()
        {
            app.settings.show_sidebar = !app.settings.show_sidebar;
            app.settings_changed();
        }
        if app.toolbar_shows(ToolbarItem::UndoRedo) {
            let undo = ui
                .add_enabled_ui(app.tab.history.can_undo(), |ui| {
                    icon_button(ui, Icon::Undo, false)
                })
                .inner
                .on_hover_text(with_key(app, "Rückgängig", crate::shortcuts::Action::Undo));
            if undo.clicked() || crate::press::repeats(&undo) {
                app.undo();
            }
            let redo = ui
                .add_enabled_ui(app.tab.history.can_redo(), |ui| {
                    icon_button(ui, Icon::Redo, false)
                })
                .inner
                .on_hover_text(with_key(app, "Wiederholen", crate::shortcuts::Action::Redo));
            if redo.clicked() || crate::press::repeats(&redo) {
                app.redo();
            }
        }
        divider(ui);

        // Werkzeuge: erneutes Tippen auf das aktive Werkzeug öffnet seine Einstellungen.
        for pen in PenKind::ALL {
            if !app.toolbar_shows(ToolbarItem::Pen(pen)) {
                continue;
            }
            if folded.has(Fold::Pens) && app.settings.active_pen != pen {
                continue;
            }
            let selected = app.settings.tool == Tool::Pen && app.settings.active_pen == pen;
            let style = app
                .settings
                .pens
                .iter()
                .find(|s| s.pen == pen)
                .cloned()
                .unwrap_or_else(|| ink_core::StrokeStyle::default_for(pen));
            let mut tip = to_color32(style.color);
            if pen == PenKind::Highlighter {
                tip = tip.to_opaque();
            }
            let resp = icon_button(ui, pen_icon(pen, tip), selected).on_hover_text(format!(
                "{}{}",
                pen.label(),
                if selected {
                    " – nochmal tippen für Einstellungen"
                } else {
                    " – lange drücken für Einstellungen"
                }
            ));
            let how = pressed(&resp, selected);
            if how != Pressed::No {
                app.settings.active_pen = pen;
                app.set_tool(Tool::Pen);
                app.settings_changed();
                after_choice(&resp, how);
            } else if selected {
                popover(&resp, |ui| pen_settings(app, ui));
            }
        }
        let erasing = app.settings.tool == Tool::Eraser;
        let resp = icon_button(ui, Icon::Eraser, erasing).on_hover_text(
            "Radierer – die Rückseite des Stifts radiert immer mit dem hier gewählten Modus",
        );
        let how = pressed(&resp, erasing);
        if how != Pressed::No {
            app.set_tool(Tool::Eraser);
            after_choice(&resp, how);
        } else if erasing {
            popover(&resp, |ui| {
                ui.strong("Radierer");
                eraser_controls(app, ui);
                ui.separator();
                scribble_controls(app, ui);
            });
        }
        if (app.toolbar_shows(ToolbarItem::Text) && !folded.has(Fold::Text))
            || app.settings.tool == Tool::Text
        {
            text_button(app, ui);
        }
        let lasso = app.settings.tool == Tool::Lasso;
        let resp = icon_button(ui, Icon::Lasso, lasso).on_hover_text(
            "Lasso – einkreisen, dann verschieben, skalieren, drehen, umfärben, kopieren",
        );
        let how = pressed(&resp, lasso);
        if how != Pressed::No {
            app.set_tool(Tool::Lasso);
            after_choice(&resp, how);
        } else if lasso {
            popover(&resp, |ui| lasso_controls(app, ui));
        }
        let ruler_on = app.ruler_visible();
        if (app.toolbar_shows(ToolbarItem::Ruler) && !folded.has(Fold::Ruler)) || ruler_on {
        let resp = icon_button(ui, Icon::Ruler, ruler_on).on_hover_text(
            "Lineal, Geodreieck, Winkelmesser, Zirkel – in der Mitte ziehen zum Verschieben, \
             Knopf zum Drehen; an der Kante zeichnen ergibt gerade Linien",
        );
        let how = pressed(&resp, ruler_on);
        if how != Pressed::No {
            if !ruler_on {
                app.toggle_ruler();
            }
            after_choice(&resp, how);
        } else if ruler_on {
            popover(&resp, |ui| app.aid_menu(ui));
        }
        }
        if (app.toolbar_shows(ToolbarItem::Laser) && !folded.has(Fold::Laser))
            || app.settings.tool == Tool::Laser
        {
            laser_button(app, ui);
        }
        pdf_text_button(app, ui);
        if app.toolbar_shows(ToolbarItem::Sticker) && !folded.has(Fold::Sticker) {
            let shelf = icon_button(ui, Icon::Sticker, false).on_hover_text("Sticker einfügen");
            if shelf.clicked() {
                app.ensure_stickers();
            }
            popover(&shelf, |ui| sticker_shelf(app, ui));
        }
        if app.toolbar_shows(ToolbarItem::Snip)
            && !folded.has(Fold::Snip)
            && icon_button(ui, Icon::Snip, false)
            .on_hover_text(with_key(
                app,
                "Bildschirmausschnitt mit dem Snipping Tool – das Bild wird beim Zurückkehren eingefügt",
                crate::shortcuts::Action::ScreenSnip,
            ))
            .clicked()
        {
            app.open_snipping_tool();
        }
        divider(ui);

        // Eine Auswahl per Seitentaste ist mit jedem Werkzeug bedienbar.
        let selecting = app.settings.tool == Tool::Lasso || app.has_selection();
        let colors = selecting
            || !matches!(
                app.settings.tool,
                Tool::Eraser | Tool::Laser | Tool::PdfText | Tool::Cover
            );
        if colors && folded.has(Fold::Colors) {
            color_menu(app, ui);
        } else if colors {
            color_row(app, ui, hidden);
        }
        if selecting && folded.has(Fold::Selection) {
            selection_menu(app, ui);
        } else if selecting {
            selection_actions(app, ui);
        }
        let left = ui.cursor().min.x - start;

        let has_pdf = app.pdf.available() && !app.tab.doc.used_assets().is_empty();
        let searching = has_pdf && app.search_open;
        let right = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let more = icon_button(ui, Icon::More, false).on_hover_text("Mehr");
            popover(&more, |ui| more_menu(app, ui, folded));
            if app.focus_mode
                && icon_button(ui, Icon::Focus, true)
                    .on_hover_text("Fokusmodus beenden (Esc)")
                    .clicked()
            {
                app.focus_mode = false;
            }
            if app.toolbar_shows(ToolbarItem::Present)
                && !folded.has(Fold::Present)
                && icon_button(ui, Icon::Present, false)
                .on_hover_text(format!(
                    "{} – Vollbild, Laserpointer, Esc beendet",
                    with_key(app, "Präsentieren", crate::shortcuts::Action::Present)
                ))
                .clicked()
            {
                let ctx = ui.ctx().clone();
                app.toggle_presentation(&ctx);
            }
            if has_pdf {
                let search =
                    icon_button(ui, Icon::Search, app.search_open).on_hover_text("Im PDF suchen");
                if search.clicked() {
                    app.toggle_search();
                }
            }
            crate::pages_ui::page_menu(app, ui);
            if app.timer.is_some() {
                ui.add_space(6.0);
                app.timer_widget(ui);
                ui.add_space(6.0);
            }
            if app.toolbar_shows(ToolbarItem::Zoom) && !folded.has(Fold::Zoom) {
                zoom_button(app, ui);
            }
            if searching && !folded.has(Fold::Search) {
                search_controls(app, ui);
            }
            ui.min_rect().width()
        });

        // Für das nächste Bild: Wie breit wäre die Leiste ganz ausgeklappt?
        let mut widths = FoldWidths::measure(app, ui, selecting, searching);
        // Zuerst die Farbpunkte, die nicht mehr hineinpassen, dann ganze Teile.
        let dots = if colors { color_count(app) } else { 0 };
        let dot = DOT + GAP;
        let missing = if folded.has(Fold::Colors) { dots } else { hidden.min(dots) };
        let full =
            left + right.inner + folded.saved(|f| widths.saving(app, f)) + missing as f32 * dot;
        let next_hidden = crate::toolbar_fold::hidden_dots(full, free, dots, dot, hidden);
        // Alle übrigen Punkte und das Plus gegen einen einzigen Punkt.
        widths.colors = (dots - next_hidden) as f32 * dot;
        let saving = |f| widths.saving(app, f);
        let full = full - next_hidden as f32 * dot;
        let next = (
            crate::toolbar_fold::plan(full, free, folded, saving),
            next_hidden,
        );
        if next != (folded, hidden) {
            ui.data_mut(|d| d.insert_temp(fold_id, next));
            // Dieses Bild noch einmal aufbauen, damit nichts übereinander aufblitzt.
            ui.ctx().request_discard("Werkzeugleiste klappt um");
            ui.ctx().request_repaint();
        }
        searching && folded.has(Fold::Search)
    });
    if app.own_colors.settle(&mut app.settings) {
        app.settings_changed();
    }
    if search_below.inner {
        let row = Vec2::new(ui.available_width(), crate::theme::CONTROL_H);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row, layout, |ui| search_controls(app, ui));
    }
}

/// Rot für alles, was löscht.
pub(crate) const REMOVE: Color32 = Color32::from_rgb(0xC6, 0x28, 0x28);

/// Abstand der Knöpfe in der Leiste.
const GAP: f32 = 2.0;
/// Größe eines Farbpunkts samt Rand.
const DOT: f32 = 28.0;

/// Anzahl der Farbpunkte: Favoriten und die aktuelle Farbe, falls sie fehlt.
fn color_count(app: &SchreibApp) -> usize {
    let (_, in_favorites) = current_color(app);
    app.settings.favorites.len() + usize::from(!in_favorites)
}

/// Wie viel Breite das Einklappen je Teil spart, soweit sie vom Inhalt abhängt.
struct FoldWidths {
    search: f32,
    selection: f32,
    zoom: f32,
    colors: f32,
}

impl FoldWidths {
    fn measure(app: &mut SchreibApp, ui: &mut egui::Ui, selecting: bool, searching: bool) -> Self {
        let mut w = Self {
            search: 0.0,
            selection: 0.0,
            zoom: width_of(ui, "zoom", |ui| zoom_button(app, ui)) + GAP,
            colors: 0.0,
        };
        if searching {
            w.search = width_of(ui, "suche", |ui| {
                search_field(app, ui);
            }) + GAP;
        }
        if selecting {
            let menu = width_of(ui, "auswahl-menü", |ui| selection_menu(app, ui));
            // Ohne Auswahl fällt auch der Abstand davor weg.
            let gap = if menu > 0.0 { 0.0 } else { GAP };
            w.selection = width_of(ui, "auswahl", |ui| selection_actions(app, ui)) + gap - menu;
        }
        w
    }

    /// Einsparung von `f`; 0, wenn der Teil ausgeblendet oder gerade in
    /// Gebrauch ist und deshalb stehen bleibt.
    fn saving(&self, app: &SchreibApp, f: Fold) -> f32 {
        use crate::toolbar_profiles::ToolbarItem as Item;
        let tool = app.settings.tool;
        let button = |item: Item, in_use: bool| {
            if app.toolbar_shows(item) && !in_use {
                ICON_BUTTON + GAP
            } else {
                0.0
            }
        };
        match f {
            Fold::Search => self.search,
            Fold::Selection => self.selection,
            Fold::Present => button(Item::Present, false),
            Fold::Snip => button(Item::Snip, false),
            Fold::Zoom if app.toolbar_shows(Item::Zoom) => self.zoom,
            Fold::Zoom => 0.0,
            Fold::Sticker => button(Item::Sticker, false),
            Fold::Colors => self.colors,
            Fold::Laser => button(Item::Laser, tool == Tool::Laser),
            Fold::Ruler => button(Item::Ruler, app.ruler_visible()),
            Fold::Text => button(Item::Text, tool == Tool::Text),
            Fold::Pens => PenKind::ALL
                .iter()
                .map(|&p| button(Item::Pen(p), app.settings.active_pen == p))
                .sum(),
        }
    }
}

/// Zoomanzeige; Antippen passt die Seite auf die Breite ein, langes Drücken zeigt
/// alle Stufen.
fn zoom_button(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let zoom = ui
        .add(egui::Button::new(format!("{:.0} %", app.tab.camera.zoom * 100.0)).frame(false))
        .on_hover_text(with_key(
            app,
            "Auf Seitenbreite einpassen",
            crate::shortcuts::Action::FitWidth,
        ));
    if zoom.clicked() {
        app.tab.zoom_to = Some(ZoomTo::Width);
    }
    crate::menu_ui::context_menu(&zoom, |ui| {
        for (label, to) in [
            ("Seitenbreite", ZoomTo::Width),
            ("Ganze Seite", ZoomTo::Page),
            ("50 %", ZoomTo::Factor(0.5)),
            ("100 %", ZoomTo::Factor(1.0)),
            ("150 %", ZoomTo::Factor(1.5)),
            ("200 %", ZoomTo::Factor(2.0)),
        ] {
            if ui.button(label).clicked() {
                app.tab.zoom_to = Some(to);
                ui.close();
            }
        }
    });
}

/// Eingeklappte Knöpfe der Leiste, oben im „⋯“-Menü.
fn folded_entries(app: &mut SchreibApp, ui: &mut egui::Ui, folded: Folded, close: &mut bool) {
    use crate::shortcuts::Action;
    use crate::toolbar_profiles::ToolbarItem as Item;
    let shows = |app: &SchreibApp, f: Fold, item: Item| folded.has(f) && app.toolbar_shows(item);
    let mut any = false;
    for pen in PenKind::ALL {
        if shows(app, Fold::Pens, Item::Pen(pen)) && app.settings.active_pen != pen {
            any = true;
            if ui.button(pen.label()).clicked() {
                app.settings.active_pen = pen;
                app.set_tool(Tool::Pen);
                app.settings_changed();
                *close = true;
            }
        }
    }
    for (fold, item, tool) in [
        (Fold::Text, Item::Text, Tool::Text),
        (Fold::Laser, Item::Laser, Tool::Laser),
    ] {
        if shows(app, fold, item) && app.settings.tool != tool {
            any = true;
            if ui.button(item.label()).clicked() {
                app.set_tool(tool);
                *close = true;
            }
        }
    }
    if shows(app, Fold::Ruler, Item::Ruler) && !app.ruler_visible() {
        any = true;
        if ui.button(Item::Ruler.label()).clicked() {
            app.toggle_ruler();
            *close = true;
        }
    }
    if shows(app, Fold::Sticker, Item::Sticker) {
        any = true;
        crate::menu_ui::menu_button(ui, Item::Sticker.label(), |ui| {
            app.ensure_stickers();
            sticker_shelf(app, ui);
        });
    }
    if shows(app, Fold::Snip, Item::Snip) {
        any = true;
        let snip =
            egui::Button::new(Item::Snip.label()).shortcut_text(key_hint(app, Action::ScreenSnip));
        if ui.add(snip).clicked() {
            app.open_snipping_tool();
            *close = true;
        }
    }
    if shows(app, Fold::Zoom, Item::Zoom) {
        any = true;
        let zoom = format!(
            "{:.0} % – auf Breite einpassen",
            app.tab.camera.zoom * 100.0
        );
        let fit = egui::Button::new(zoom).shortcut_text(key_hint(app, Action::FitWidth));
        if ui.add(fit).clicked() {
            app.tab.zoom_to = Some(ZoomTo::Width);
            *close = true;
        }
    }
    if any {
        ui.separator();
    }
}

/// Text-Werkzeug; erneutes Tippen öffnet die Größe.
fn text_button(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let texting = app.settings.tool == Tool::Text;
    let resp = icon_button(ui, Icon::Text, texting)
        .on_hover_text("Text – auf die Seite tippen und schreiben; nochmal tippen für die Größe");
    let how = pressed(&resp, texting);
    if how != Pressed::No {
        app.set_tool(Tool::Text);
        after_choice(&resp, how);
    } else if texting {
        popover(&resp, |ui| {
            ui.strong("Text");
            let mut size = app.settings.text_size;
            if ui
                .add(
                    crate::theme::slider(&mut size, 8.0..=72.0)
                        .suffix(" pt")
                        .max_decimals(0)
                        .text("Größe"),
                )
                .changed()
            {
                app.set_text_size(size);
            }
        });
    }
}

/// Farbe des Stifts (beim Textwerkzeug: des Textes) und ob sie unter den
/// Favoriten ist.
fn current_color(app: &SchreibApp) -> (Rgba, bool) {
    let current = if app.settings.tool == Tool::Text {
        app.settings.text_color
    } else {
        app.settings.active_style().color
    };
    let known = app.settings.favorites.iter().any(|f| same_rgb(*f, current));
    (current, known)
}

/// Gleiche Farbe, unabhängig von der Deckkraft.
fn same_rgb(a: Rgba, b: Rgba) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

/// Eigene Farben: Was im „+“-Menü oder mit der Pipette gewählt wird, bleibt als
/// Farbpunkt in der Leiste, sobald das Menü zu ist.
#[derive(Default)]
pub(crate) struct OwnColors {
    /// Zuletzt gewählte Farbe, noch nicht unter den Favoriten.
    pub picked: Option<Rgba>,
    /// Ist das Menü in diesem Bild zu sehen?
    open: bool,
    /// Platz des „+“ beim Öffnen: Kommen Farbpunkte dazu, wandert der Knopf,
    /// das Menü soll aber unter dem Stift stehen bleiben.
    anchor: Option<egui::Rect>,
    /// Antippen entfernt Farben.
    editing: bool,
}

impl OwnColors {
    /// Einmal je Bild nach der Leiste: übernimmt die gewählte Farbe in die
    /// Favoriten, sobald das Menü geschlossen ist. Vorher nicht, sonst entstünde
    /// beim Ziehen im Farbfeld mit jedem Bild eine. `true` = Favorit dazugekommen.
    fn settle(&mut self, settings: &mut crate::settings::Settings) -> bool {
        if std::mem::take(&mut self.open) {
            return false;
        }
        self.editing = false;
        self.anchor = None;
        self.picked.take().is_some_and(|c| settings.add_favorite(c))
    }
}

/// Favoriten und „+“ für eigene Farben. `hidden` Punkte passen gerade nicht hinein.
fn color_row(app: &mut SchreibApp, ui: &mut egui::Ui, hidden: usize) {
    color_dots(app, ui, hidden);
    let tip = if hidden > 0 {
        "Alle Farben zeigen und eigene hinzufügen"
    } else {
        "Eigene Farbe hinzufügen"
    };
    // Feste Kennung: Sonst hängt sie an der Zahl der Farbpunkte davor, und das Menü
    // schließt sich, sobald eine neue Farbe einen Punkt dazubringt.
    let fixed = egui::UiBuilder::new().scope_id(egui::Id::unique("eigene-farbe"));
    let mut picker = ui
        .scope_builder(fixed, |ui| icon_button_sized(ui, Icon::Plus, false, DOT))
        .inner
        .on_hover_text(tip);
    let place = *app.own_colors.anchor.get_or_insert(picker.rect);
    picker.rect = place;
    picker.interact_rect = place;
    popover(&picker, |ui| color_picker(app, ui));
}

/// Farben bei wenig Platz: nur die aktuelle, Antippen zeigt alle.
fn color_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let (current, _) = current_color(app);
    let dot =
        color_dot(ui, to_color32(current).to_opaque(), true, DOT).on_hover_text("Farbe wählen");
    popover(&dot, |ui| color_picker(app, ui));
}

/// Favoriten als Farbpunkte, dahinter die aktuelle Farbe, falls sie fehlt. Sind
/// `hidden` Punkte zu viel, fehlen die letzten, aber nie die aktuelle Farbe.
fn color_dots(app: &mut SchreibApp, ui: &mut egui::Ui, hidden: usize) {
    let (current, in_favorites) = current_color(app);
    let favorites = app.settings.favorites.clone();
    let shown = favorites.len().saturating_sub(hidden);
    let at = favorites.iter().position(|f| same_rgb(*f, current));
    for (i, fav) in favorites.iter().enumerate() {
        let visible = match at {
            Some(at) if at >= shown => i + 1 < shown || i == at,
            _ => i < shown,
        };
        if !visible {
            continue;
        }
        let same = same_rgb(*fav, current);
        let resp =
            color_dot(ui, to_color32(*fav).to_opaque(), same, DOT).on_hover_text(color_tip(*fav));
        if resp.clicked() {
            set_color(app, *fav);
        }
        color_hold(app, &resp, *fav);
    }
    if !in_favorites {
        color_dot(ui, to_color32(current).to_opaque(), true, DOT);
    }
}

fn color_tip(c: Rgba) -> String {
    if crate::settings::is_standard_color(c) {
        format!("{c} – Standardfarbe")
    } else {
        format!("{c} – lange drücken löscht")
    }
}

/// Langes Drücken (oder Rechtsklick) löscht eine eigene Farbe. Standardfarben bleiben.
fn color_hold(app: &mut SchreibApp, resp: &egui::Response, c: Rgba) {
    if crate::settings::is_standard_color(c) {
        if crate::press::held_in(resp, Color32::TRANSPARENT) {
            app.set_status("Standardfarben lassen sich nicht löschen", false);
        }
    } else if crate::press::held_in(resp, REMOVE) {
        remove_color(app, c);
    }
}

fn remove_color(app: &mut SchreibApp, c: Rgba) {
    let Some(at) = app.settings.remove_favorite(c) else {
        return;
    };
    // Sonst käme sie beim Schließen des Menüs gleich wieder dazu.
    app.own_colors.picked.take_if(|p| same_rgb(*p, c));
    app.settings_changed();
    app.set_status_with("Farbe gelöscht", TakeBack::Color { at, color: c });
}

/// Einstellungen des aktiven Stifts.
fn pen_settings(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.strong(app.settings.active_pen.label());
    ui.add_space(4.0);
    let mut changed = false;
    egui::Grid::new("stift-einstellungen")
        .num_columns(2)
        .min_col_width(crate::pen_lines::LABEL_COL)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            let style = app.settings.active_style_mut();
            let max = if style.pen == PenKind::Highlighter {
                40.0
            } else {
                15.0
            };
            ui.label("Breite");
            changed |= ui
                .add(
                    crate::theme::slider(&mut style.width, 0.3..=max)
                        .suffix(" pt")
                        .max_decimals(1),
                )
                .changed();
            ui.end_row();
            ui.label("Druck");
            changed |= ui
                .add(
                    crate::theme::slider(&mut style.pressure_sensitivity, 0.0..=1.0)
                        .max_decimals(2),
                )
                .on_hover_text("0 = gleichmäßige Breite, 1 = Breite folgt vollständig dem Druck")
                .changed();
            ui.end_row();
            ui.label("Deckkraft");
            let style = app.settings.active_style_mut();
            let mut opacity = f32::from(style.color.a) / 255.0 * 100.0;
            if ui
                .add(
                    crate::theme::slider(&mut opacity, 10.0..=100.0)
                        .suffix(" %")
                        .max_decimals(0),
                )
                .changed()
            {
                style.color.a = (opacity / 100.0 * 255.0).round().clamp(26.0, 255.0) as u8;
                changed = true;
            }
            ui.end_row();
            let extra = app.settings.active_extra_mut();
            ui.label("Glättung");
            let mut pct = extra.smoothing * 100.0;
            if ui
                .add(
                    crate::theme::slider(&mut pct, 0.0..=100.0)
                        .suffix(" %")
                        .max_decimals(0),
                )
                .changed()
            {
                extra.smoothing = pct / 100.0;
                changed = true;
            }
            ui.end_row();
            ui.label("Spitze");
            ui.horizontal(|ui| {
                for tip in ink_core::tip::TipShape::ALL {
                    changed |= ui
                        .selectable_value(&mut extra.tip, tip, tip.label())
                        .changed();
                }
            });
            ui.end_row();
        });
    changed |= crate::pen_lines::line_settings(app, ui);
    crate::menu_ui::note(
        ui,
        "Gilt nur für diesen Stifttyp und bleibt nach einem Farbwechsel erhalten.",
    );
    if app.settings.active_pen == PenKind::Highlighter {
        changed |= ui
            .checkbox(&mut app.settings.highlighter_straight, "Automatisch gerade")
            .on_hover_text("Textmarker-Striche werden beim Absetzen zu einer geraden Linie")
            .changed();
    }
    if changed {
        app.settings_changed();
    }
    ui.separator();
    shape_controls(app, ui);
    scribble_controls(app, ui);
    ui.separator();
    presets_menu(app, ui);
}

/// „⋯“-Menü: Datei, Import/Export, Ansicht.
/// Aktuelles Tastenkürzel einer Aktion als Anzeigetext (leer, wenn keins).
fn key_hint(app: &SchreibApp, action: crate::shortcuts::Action) -> String {
    crate::shortcuts::binding(&app.settings.shortcuts, action)
        .map(crate::shortcuts::Binding::label)
        .unwrap_or_default()
}

/// Sticker-Ablage: Vorschauen antippen zum Einfügen.
fn sticker_shelf(app: &mut SchreibApp, ui: &mut egui::Ui) {
    const CELL: f32 = 76.0;
    ui.set_max_width(CELL * 4.0 + 30.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Sticker").strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let has = app.stickers.list.as_ref().is_some_and(|l| !l.is_empty());
            if has {
                let label = if app.stickers.editing {
                    "Fertig"
                } else {
                    "Bearbeiten"
                };
                if ui.small_button(label).clicked() {
                    app.stickers.editing = !app.stickers.editing;
                }
            }
        });
    });
    app.markup_pages_ui(ui);
    let count = app.stickers.list.as_ref().map_or(0, Vec::len);
    if count == 0 {
        crate::menu_ui::note(
            ui,
            "Noch keine Sticker. Mit dem Lasso etwas auswählen und \
             auf den Stern mit Plus tippen, um es hier abzulegen.",
        );
        return;
    }
    let mut insert = None;
    let mut delete = None;
    egui::ScrollArea::vertical()
        .max_height(CELL * 4.0 + 18.0)
        .min_scrolled_height((CELL + 6.0) * count.div_ceil(4).min(4) as f32)
        .show(ui, |ui| {
            let editing = app.stickers.editing;
            let pal = crate::theme::pal(ui);
            for row in 0..count.div_ceil(4) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for i in row * 4..(row * 4 + 4).min(count) {
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(CELL, CELL), egui::Sense::click());
                        let painter = ui.painter_at(rect);
                        painter.rect_filled(rect, 8.0, egui::Color32::WHITE);
                        painter.rect_stroke(
                            rect,
                            8.0,
                            egui::Stroke::new(
                                1.0,
                                if resp.hovered() {
                                    crate::theme::accent()
                                } else {
                                    pal.line
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        if let Some(s) = app.stickers.list.as_ref().and_then(|l| l.get(i)) {
                            crate::app::paint_sticker_preview(
                                &painter,
                                rect.shrink(8.0),
                                s,
                                &mut app.images,
                            );
                        }
                        if editing {
                            let c = rect.right_top() + egui::vec2(-12.0, 12.0);
                            painter.circle_filled(
                                c,
                                10.0,
                                egui::Color32::from_rgb(0xC6, 0x28, 0x28),
                            );
                            painter.text(
                                c,
                                egui::Align2::CENTER_CENTER,
                                "×",
                                egui::FontId::proportional(15.0),
                                egui::Color32::WHITE,
                            );
                        }
                        if crate::press::held_in(&resp, REMOVE) || (resp.clicked() && editing) {
                            delete = Some(i);
                        } else if resp.clicked() {
                            insert = Some(i);
                        }
                        resp.on_hover_text("Lange drücken löscht den Sticker");
                    }
                });
            }
        });
    if let Some(i) = delete {
        app.delete_sticker(i);
    }
    if let Some(i) = insert {
        app.insert_sticker_on_pages(i);
        ui.close();
    }
}

/// „Text (Kürzel)“ bzw. nur „Text“, wenn die Aktion kein Kürzel hat.
fn with_key(app: &SchreibApp, text: &str, action: crate::shortcuts::Action) -> String {
    let k = key_hint(app, action);
    if k.is_empty() {
        text.to_owned()
    } else {
        format!("{text} ({k})")
    }
}

fn laser_button(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let on = app.settings.tool == Tool::Laser;
    if icon_button(ui, Icon::Laser, on)
        .on_hover_text("Laserpointer – leuchtende Spur, die nach kurzer Zeit verschwindet")
        .clicked()
        && !on
    {
        app.set_tool(Tool::Laser);
        egui::Popup::close_all(ui.ctx());
    }
}

/// Werkzeug „PDF-Text“ (nur bei Dokumenten mit PDF-Seiten sichtbar).
fn pdf_text_button(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let on = app.settings.tool == Tool::PdfText;
    if !on
        && !app
            .tab
            .doc
            .pages
            .iter()
            .any(|p| p.background.pdf().is_some())
    {
        return;
    }
    let resp = icon_button(ui, Icon::PdfText, on).on_hover_text(
        "PDF-Text – Text auswählen, kopieren, markieren, unter- oder durchstreichen",
    );
    let how = pressed(&resp, on);
    if how != Pressed::No {
        app.set_tool(Tool::PdfText);
        after_choice(&resp, how);
    } else if on {
        popover(&resp, |ui| {
            if ui
                .checkbox(
                    &mut app.settings.pdf_gestures,
                    crate::app::PDF_GESTURE_LABEL,
                )
                .changed()
            {
                app.settings_changed();
            }
            crate::menu_ui::note(ui, crate::app::PDF_GESTURE_HELP);
        });
    }
}

/// Schmale Leiste im Präsentationsmodus: Laser, Stift, Radierer, Blättern, Beenden.
pub(crate) fn presentation_bar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        laser_button(app, ui);
        let pen = app.settings.active_pen;
        let pen_on = app.settings.tool == Tool::Pen;
        let tip = app
            .settings
            .pens
            .iter()
            .find(|s| s.pen == pen)
            .map_or(egui::Color32::BLACK, |s| to_color32(s.color).to_opaque());
        if icon_button(ui, pen_icon(pen, tip), pen_on)
            .on_hover_text("Stift")
            .clicked()
        {
            app.set_tool(Tool::Pen);
        }
        let er = app.settings.tool == Tool::Eraser;
        if icon_button(ui, Icon::Eraser, er)
            .on_hover_text("Radierer")
            .clicked()
        {
            app.set_tool(Tool::Eraser);
        }
        divider(ui);
        let n = app.tab.doc.pages.len();
        let cur = app.tab.current_page.min(n.saturating_sub(1));
        if icon_button(ui, Icon::ChevronLeft, false)
            .on_hover_text("Vorige Seite (←)")
            .clicked()
        {
            app.present_step(-1);
        }
        ui.label(format!("{} / {}", cur + 1, n.max(1)));
        if icon_button(ui, Icon::ChevronRight, false)
            .on_hover_text("Nächste Seite (→, Leertaste)")
            .clicked()
        {
            app.present_step(1);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Präsentation beenden (Esc)").clicked() {
                let ctx = ui.ctx().clone();
                app.toggle_presentation(&ctx);
            }
        });
    });
}

fn more_menu(app: &mut SchreibApp, ui: &mut egui::Ui, folded: Folded) {
    let ctx = ui.ctx().clone();
    let mut close = false;
    folded_entries(app, ui, folded, &mut close);
    if ui
        .add(
            egui::Button::new("Neue Notiz")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::New)),
        )
        .clicked()
    {
        app.request(&ctx, PendingAction::New);
        close = true;
    }
    if ui
        .add(
            egui::Button::new("Öffnen …")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::Open)),
        )
        .clicked()
    {
        app.request(&ctx, PendingAction::Open);
        close = true;
    }
    if ui
        .add(
            egui::Button::new("Jetzt speichern")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::Save)),
        )
        .clicked()
    {
        app.save(false);
        close = true;
    }
    if ui
        .add(
            egui::Button::new("Speichern unter …")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::SaveAs)),
        )
        .clicked()
    {
        app.save(true);
        close = true;
    }
    ui.separator();
    if ui
        .add(egui::Button::new("Bild einfügen …").shortcut_text("Strg+V"))
        .on_hover_text("Auch per Ziehen ins Fenster oder aus der Zwischenablage")
        .clicked()
    {
        close = true;
        app.insert_image_dialog();
    }
    if ui
        .button("Koordinaten, Funktion, Tabelle, Logik …")
        .clicked()
    {
        close = true;
        app.open_template_dialog();
    }
    if ui
        .button("Rechnen …")
        .on_hover_text("Ausdruck ausrechnen und als „Ausdruck = Ergebnis“ einfügen")
        .clicked()
    {
        close = true;
        app.open_calc_dialog();
    }
    if ui
        .button("Legende einfügen")
        .on_hover_text(
            "Textfeld mit Zeigerlinie – mit dem Finger lange drücken setzt sie an die Stelle",
        )
        .clicked()
    {
        close = true;
        app.insert_callout(None);
    }
    crate::app::stamps::insert_menu(app, ui, &mut close);
    if ui
        .button("Messen …")
        .on_hover_text("Länge, Fläche und Winkel messen, Maßstab der Seite kalibrieren")
        .clicked()
    {
        close = true;
        if !app.measure_active() {
            app.toggle_measure();
        }
    }
    let zoom_label = if app.zoom_box_active() {
        "Zoom-Box schließen"
    } else {
        "Zoom-Box"
    };
    if ui
        .button(zoom_label)
        .on_hover_text("Vergrößerte Schreibzone unten, die beim Schreiben weiterwandert")
        .clicked()
    {
        close = true;
        app.toggle_zoom_box();
    }
    if ui
        .add(
            egui::Button::new("Fokusmodus")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::Focus)),
        )
        .on_hover_text("Tabs und Seitenleiste ausblenden, nur Werkzeugleiste und Seite")
        .clicked()
    {
        close = true;
        app.focus_mode = true;
    }
    if ui
        .add(
            egui::Button::new("Präsentieren")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::Present)),
        )
        .clicked()
    {
        close = true;
        app.toggle_presentation(&ctx);
    }
    if app.timer_menu(ui) {
        close = true;
    }
    if app.learn_menu(ui) {
        close = true;
    }
    if app.float_menu(ui) {
        close = true;
    }
    pdf_menu(app, ui, &mut close);
    ui.separator();
    if ui
        .add(
            egui::Button::new("Befehl suchen …")
                .shortcut_text(key_hint(app, crate::shortcuts::Action::Palette)),
        )
        .clicked()
    {
        close = true;
        app.open_palette();
    }
    if ui.button("Einstellungen …").clicked() {
        close = true;
        app.open_settings();
    }
    if close {
        ui.close();
    }
}

/// PDF importieren und exportieren (im „⋯“-Menü).
fn pdf_menu(app: &mut SchreibApp, ui: &mut egui::Ui, close: &mut bool) {
    let why = app.pdf.unavailable.clone();
    let ok = app.pdf.available();
    let hover = |r: egui::Response, text: &str| match &why {
        Some(w) => r.on_disabled_hover_text(w.as_str()),
        None => r.on_hover_text(text),
    };
    if hover(
        ui.add_enabled(ok, egui::Button::new("PDF öffnen …")),
        "Die PDF an ihrem Ort bearbeiten; Speichern schreibt die Notizen in diese PDF",
    )
    .clicked()
    {
        app.open_pdf_dialog();
        *close = true;
    }
    if hover(
        ui.add_enabled(ok, egui::Button::new("PDF-Seiten einfügen …")),
        "Seiten einer PDF in dieses Dokument nach der aktuellen Seite einfügen",
    )
    .clicked()
    {
        app.import_pdf_dialog();
        *close = true;
    }
    let cur = app.tab.current_page;
    let sel = app.selected_indices();
    ui.add_enabled_ui(ok, |ui| {
        crate::menu_ui::menu_button(ui, "Exportieren", |ui| {
            if ui.button("Als PDF (alle Seiten)").clicked() {
                app.export_dialog(ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions::default()));
                *close = true;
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
                    shrink_images: app.settings.export_shrink_images,
                    ..ink_pdf::ExportOptions::default()
                }));
                *close = true;
            }
            ui.horizontal(|ui| {
                ui.label("Seiten");
                ui.add(
                    crate::theme::text_field(&mut app.export_range)
                        .hint_text("z. B. 1-3, 5")
                        .desired_width(90.0),
                );
                let n = app.tab.doc.pages.len();
                let parsed = parse_page_range(&app.export_range, n);
                let ok = parsed.as_ref().is_ok_and(|p| !p.is_empty());
                let resp = ui.add_enabled(ok, egui::Button::new("Als PDF"));
                let resp = match &parsed {
                    Err(e) if !app.export_range.trim().is_empty() => {
                        resp.on_disabled_hover_text(e.as_str())
                    }
                    _ => resp,
                };
                if resp.clicked()
                    && let Ok(pages) = parsed
                {
                    app.export_dialog(ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions {
                        pages: Some(pages),
                        shrink_images: app.settings.export_shrink_images,
                        ..ink_pdf::ExportOptions::default()
                    }));
                    *close = true;
                }
            });
            crate::app::export_annots_ui::mode_checkbox(app, ui);
            if ui
                .button("Drucken …")
                .on_hover_text("Öffnet die Notiz als PDF im Standard-PDF-Programm; dort drucken")
                .clicked()
            {
                app.print_via_pdf();
                *close = true;
            }
            ui.separator();
            for (label, dpi) in [
                ("Seite als PNG (150 dpi)", 150.0),
                ("Seite als PNG (300 dpi)", 300.0),
            ] {
                if ui.button(label).clicked() {
                    app.export_dialog(ink_pdf::ExportKind::Png { page: cur, dpi });
                    *close = true;
                }
            }
            if ui.button("Seite als JPG (150 dpi)").clicked() {
                app.export_dialog(ink_pdf::ExportKind::Jpg {
                    page: cur,
                    dpi: 150.0,
                    quality: 90,
                });
                *close = true;
            }
            if ui
                .button("Seite als SVG")
                .on_hover_text("Vektorgrafik (Striche, Formen, Text; Bilder und PDF eingebettet)")
                .clicked()
            {
                app.export_dialog(ink_pdf::ExportKind::Svg {
                    page: cur,
                    items: None,
                });
                *close = true;
            }
            if let Some(kind) = app.selection_svg_export()
                && ui.button("Auswahl als SVG").clicked()
            {
                app.export_dialog(kind);
                *close = true;
            }
        });
    });
}

/// Seitenbereich wie „1-3, 5, 8-“ (1-basiert) in Indizes (0-basiert, sortiert, eindeutig).
pub(crate) fn parse_page_range(text: &str, pages: usize) -> Result<Vec<usize>, String> {
    let mut out = std::collections::BTreeSet::new();
    for part in text.split([',', ';']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let num = |s: &str, default: usize| -> Result<usize, String> {
            let s = s.trim();
            if s.is_empty() {
                return Ok(default);
            }
            s.parse::<usize>()
                .map_err(|_| format!("„{s}“ ist keine Seitenzahl"))
        };
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => (num(a, 1)?, num(b, pages)?),
            None => {
                let v = num(part, 0)?;
                (v, v)
            }
        };
        if a == 0 || b == 0 || a > pages || b > pages {
            return Err(format!("Seiten gehen von 1 bis {pages}"));
        }
        let (a, b) = (a.min(b), a.max(b));
        out.extend((a - 1)..b);
    }
    Ok(out.into_iter().collect())
}

/// Suchfeld mit Trefferzahl (rechts in der Leiste, von rechts nach links aufgebaut).
fn search_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let resp = search_field(app, ui);
    // Beim Öffnen gleich tippen können.
    if app.search_focus && resp.has_focus() {
        app.search_focus = false;
    } else if app.search_focus {
        resp.request_focus();
    }
}

fn search_field(app: &mut SchreibApp, ui: &mut egui::Ui) -> egui::Response {
    let n = app.pdf.hits.len();
    if app.pdf.searching {
        ui.spinner();
    } else if n > 0 {
        if ui
            .small_button(">")
            .on_hover_text("Nächster Treffer")
            .clicked()
        {
            let i = (app.pdf.hit_cursor + 1) % n;
            app.show_hit(i);
        }
        ui.label(format!("{}/{n}", app.pdf.hit_cursor + 1));
        if ui
            .small_button("<")
            .on_hover_text("Vorheriger Treffer")
            .clicked()
        {
            let i = (app.pdf.hit_cursor + n - 1) % n;
            app.show_hit(i);
        }
    }
    let resp = ui.add(
        crate::theme::text_field(&mut app.search_input)
            .hint_text("Im PDF suchen")
            .desired_width(150.0),
    );
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        let q = app.search_input.clone();
        if let Err(e) = app.pdf.search(&app.tab.doc, &q) {
            app.set_status(e, true);
        }
    }
    resp
}

fn lasso_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    // Breit genug für alle Filter in einer Zeile.
    ui.set_min_width(330.0);
    ui.strong("Lasso");
    let mut changed = false;
    ui.horizontal(|ui| {
        let s = &mut app.settings;
        for (label, rect, space, tip) in [
            ("Freihand", false, false, "Elemente einkreisen"),
            ("Rechteck", true, false, "Rechteck aufziehen"),
            (
                "Platz einfügen",
                false,
                true,
                "Auf die Seite tippen und ziehen: alles darunter rückt nach unten oder oben",
            ),
        ] {
            let on = s.lasso_rect == rect && s.lasso_space == space;
            if ui.selectable_label(on, label).on_hover_text(tip).clicked() && !on {
                s.lasso_rect = rect;
                s.lasso_space = space;
                changed = true;
            }
        }
    });
    ui.label("Erfasst");
    ui.horizontal_wrapped(|ui| {
        for f in ink_core::selection::LassoFilter::ALL {
            changed |= ui
                .selectable_value(&mut app.settings.lasso_filter, f, f.label())
                .changed();
        }
    });
    if changed {
        app.settings_changed();
    }
}

fn eraser_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut changed = false;
    ui.horizontal(|ui| {
        for mode in [EraserMode::Partial, EraserMode::WholeStroke] {
            changed |= ui
                .selectable_value(&mut app.settings.eraser_mode, mode, mode.label())
                .changed();
        }
    });
    ui.label("Erfasst");
    ui.horizontal(|ui| {
        for f in EraserFilter::ALL {
            changed |= ui
                .selectable_value(&mut app.settings.eraser_filter, f, f.label())
                .changed();
        }
    });
    ui.label("Größe");
    changed |= ui
        .add(
            crate::theme::slider(&mut app.settings.eraser_size, 2.0..=60.0)
                .suffix(" pt")
                .max_decimals(0),
        )
        .changed();
    changed |= ui
        .checkbox(
            &mut app.settings.eraser_grows,
            "Wächst bei schnellem Reiben",
        )
        .on_hover_text(
            "Schnelles Hin und Her macht den Radierer größer, langsamer wieder klein. \
             Beim Absetzen gilt die eingestellte Größe.",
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
                crate::theme::slider(&mut pct, 0.0..=100.0)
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

/// Breite von `content`, ohne es zu zeigen oder bedienbar zu machen.
pub(crate) fn width_of(ui: &mut egui::Ui, salt: &str, content: impl FnOnce(&mut egui::Ui)) -> f32 {
    let mut probe = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("breite", salt))
            .invisible()
            .sizing_pass(),
    );
    content(&mut probe);
    probe.min_rect().width()
}

/// Auswahl-Aktionen bei wenig Platz: Löschen bleibt direkt erreichbar, der
/// Rest liegt in einem Menü.
fn selection_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    if app.selection_count() == 0 && app.clipboard_len() == 0 {
        // Nur der Hinweistext, der hier keinen Platz hat.
        return;
    }
    divider(ui);
    let more = ui
        .button("Auswahl")
        .on_hover_text("Kopieren, Ausschneiden, Duplizieren und mehr");
    popover(&more, |ui| {
        ui.horizontal_wrapped(|ui| selection_buttons(app, ui));
    });
    if app.selection_count() > 0
        && icon_button(ui, Icon::Trash, false)
            .on_hover_text("Löschen (Entf)")
            .clicked()
    {
        app.delete_selection();
    }
}

/// Aktionen für die Lasso-Auswahl (die Farbpunkte färben die Auswahl um).
/// Als Symbole, damit die Leiste auch auf schmalen Bildschirmen passt.
fn selection_actions(app: &mut SchreibApp, ui: &mut egui::Ui) {
    divider(ui);
    selection_buttons(app, ui);
}

fn selection_buttons(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if app.selection_count() == 0 {
        if app.clipboard_len() == 0 {
            ui.weak(if app.settings.lasso_space {
                "Tippen und ziehen"
            } else if app.settings.lasso_rect {
                "Zum Auswählen Rechteck aufziehen"
            } else {
                "Zum Auswählen einkreisen"
            });
        }
    } else {
        if icon_button(ui, Icon::Copy, false)
            .on_hover_text("Kopieren (Strg+C)")
            .clicked()
        {
            app.copy_selection(&ctx);
        }
        if icon_button(ui, Icon::Cut, false)
            .on_hover_text("Ausschneiden (Strg+X)")
            .clicked()
        {
            app.cut_selection(&ctx);
        }
        if icon_button(ui, Icon::Duplicate, false)
            .on_hover_text("Duplizieren (Strg+D)")
            .clicked()
        {
            app.duplicate_selection();
        }
        if icon_button(ui, Icon::StickerAdd, false)
            .on_hover_text("Als Sticker speichern – später über das Stern-Symbol einfügen")
            .clicked()
        {
            app.save_selection_as_sticker();
            // Das Menü „Auswahl“ bliebe sonst hinter der Vorschau offen.
            egui::Popup::close_all(&ctx);
        }
        if icon_button(ui, Icon::Tape, false)
            .on_hover_text("Mit Klebeband abdecken – Antippen deckt auf (zum Lernen)")
            .clicked()
        {
            app.tape_selection();
        }
        crate::pen_lines::tidy_button(app, ui);
        app.quick_diagram_ui(ui);
        if icon_button(ui, Icon::Trash, false)
            .on_hover_text("Löschen (Entf)")
            .clicked()
        {
            app.delete_selection();
        }
        if app.single_image().is_some() {
            let tip = if app.crop_mode {
                "Zuschneiden beenden"
            } else {
                "Zuschneiden: Ränder an den Anfassern verschieben"
            };
            if icon_button(ui, Icon::Crop, app.crop_mode)
                .on_hover_text(tip)
                .clicked()
            {
                app.toggle_crop();
            }
            if app.crop_mode
                && ui
                    .small_button("Original")
                    .on_hover_text("Zuschnitt aufheben")
                    .clicked()
            {
                app.reset_crop();
            }
            app.image_edit_ui(ui);
        }
    }
    if app.clipboard_len() > 0
        && icon_button(ui, Icon::Paste, false)
            .on_hover_text("Einfügen (Strg+V)")
            .clicked()
    {
        app.paste_clipboard();
    }
}

fn shape_controls(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut changed = ui
        .checkbox(&mut app.settings.shape_enabled, "Formen erkennen (halten)")
        .on_hover_text(
            "Linie, Pfeil, Kreis, Ellipse, Dreieck, Rechteck … zeichnen und den Stift am Ende \
             kurz still halten: die Form wird sauber gezogen.",
        )
        .changed();
    if app.settings.shape_enabled {
        let mut pct = app.settings.shape_tolerance * 100.0;
        if ui
            .add(
                crate::theme::slider(&mut pct, 0.0..=100.0)
                    .suffix(" %")
                    .max_decimals(0),
            )
            .on_hover_text("Toleranz: höher = auch krumme Formen werden erkannt")
            .changed()
        {
            app.settings.shape_tolerance = pct / 100.0;
            changed = true;
        }
    }
    if changed {
        app.settings_changed();
    }
}

pub(crate) fn set_color(app: &mut SchreibApp, c: Rgba) {
    // Mit Lasso-Auswahl färbt die Farbe die Auswahl um, nicht den Stift.
    if app.recolor_selection(c) {
        return;
    }
    if app.settings.tool == Tool::Text {
        app.set_text_color(c);
        return;
    }
    app.settings.set_pen_color(c);
    app.settings_changed();
}

/// Alle eigenen Farben im „+“-Menü; „Bearbeiten“ entfernt sie durch Antippen.
fn my_colors(app: &mut SchreibApp, ui: &mut egui::Ui) {
    if app.settings.favorites.is_empty() {
        return;
    }
    let editing = app.own_colors.editing;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Meine Farben").small().weak());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if editing { "Fertig" } else { "Bearbeiten" };
            if ui.small_button(label).clicked() {
                app.own_colors.editing = !editing;
            }
        });
    });
    let missing = app.settings.missing_standard_colors();
    if editing && !missing.is_empty() && ui.button("Standardfarben zurückholen").clicked() {
        app.settings.favorites.splice(0..0, missing);
        app.settings_changed();
    }
    let (current, _) = current_color(app);
    let favorites = app.settings.favorites.clone();
    let mut remove = None;
    // Sieben je Reihe, ab der fünften Reihe rollen: Der Farbwähler darunter soll
    // auch bei vielen Farben zu sehen bleiben.
    const SIZE: f32 = 34.0;
    let height = (SIZE + GAP) * favorites.len().div_ceil(7).min(4) as f32;
    let list = egui::ScrollArea::vertical()
        .id_salt("meine-farben")
        .max_height(height)
        .min_scrolled_height(height);
    let mut dots = |ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        for fav in &favorites {
            let same = !editing && same_rgb(*fav, current);
            let resp = color_dot(ui, to_color32(*fav).to_opaque(), same, SIZE);
            let removable = editing && !crate::settings::is_standard_color(*fav);
            if removable {
                let c = resp.rect.right_top() + egui::vec2(-8.0, 8.0);
                ui.painter().circle_filled(c, 7.0, REMOVE);
                ui.painter().text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(12.0),
                    Color32::WHITE,
                );
            }
            let resp = resp.on_hover_text(if removable {
                format!("{fav} löschen")
            } else {
                color_tip(*fav)
            });
            if resp.clicked() && removable {
                remove = Some(*fav);
            } else if resp.clicked() && !editing {
                set_color(app, *fav);
            }
            color_hold(app, &resp, *fav);
        }
    };
    list.show(ui, |ui| ui.horizontal_wrapped(|ui| dots(ui)));
    if let Some(c) = remove {
        remove_color(app, c);
    }
    ui.add_space(4.0);
}

fn color_picker(app: &mut SchreibApp, ui: &mut egui::Ui) {
    app.own_colors.open = true;
    ui.set_max_width(260.0);
    my_colors(app, ui);
    if ui
        .button("Pipette")
        .on_hover_text("Farbe von einem Strich, Text oder Bild auf der Seite übernehmen")
        .clicked()
    {
        app.start_color_pick();
        egui::Popup::close_all(ui.ctx());
    }
    let recent = app.settings.recent_colors.clone();
    if !recent.is_empty() {
        ui.label(egui::RichText::new("Zuletzt verwendet").small().weak());
        ui.horizontal_wrapped(|ui| {
            let (cur, _) = current_color(app);
            for c in recent {
                let dot = color_dot(ui, to_color32(c), same_rgb(c, cur), 30.0)
                    .on_hover_text(format!("{c} – lange drücken entfernt sie hier"));
                if dot.clicked() {
                    set_color(app, c);
                    app.own_colors.picked = Some(c);
                }
                if crate::press::held_in(&dot, REMOVE) {
                    app.settings.recent_colors.retain(|r| *r != c);
                    app.settings_changed();
                }
            }
        });
        ui.add_space(4.0);
    }
    {
        let (mut c, _) = current_color(app);
        if crate::color_ui::color_picker(ui, &mut c) {
            set_color(app, c);
            app.own_colors.picked = Some(c);
        }
        ui.horizontal(|ui| {
            ui.label("Hex");
            let current = current_color(app).0.to_string();
            let resp = ui.add(
                crate::theme::text_field(&mut app.hex_input)
                    .hint_text(current)
                    .desired_width(90.0),
            );
            let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (submit || ui.button("Übernehmen").clicked()) && !app.hex_input.trim().is_empty() {
                match app.hex_input.parse::<Rgba>() {
                    Ok(c) => {
                        set_color(app, c);
                        app.own_colors.picked = Some(c);
                        app.hex_input.clear();
                    }
                    Err(e) => app.set_status(e.to_string(), true),
                }
            }
        });
        let (c, known) = current_color(app);
        if ui
            .add_enabled(!known, egui::Button::new("Behalten und weitere wählen"))
            .on_hover_text(
                "Die gewählte Farbe bleibt auch so in der Leiste, sobald du das Menü schließt",
            )
            .clicked()
            && app.settings.add_favorite(c)
        {
            app.own_colors.picked = None;
            app.settings_changed();
        }
    }
}

fn presets_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let recent = app.settings.recent_styles.clone();
    if !recent.is_empty() {
        ui.strong("Zuletzt benutzt");
        ui.horizontal_wrapped(|ui| {
            for st in recent {
                let tip = to_color32(st.color).to_opaque();
                let r = icon_button(ui, pen_icon(st.pen, tip), false).on_hover_text(format!(
                    "{} · {} · {} pt",
                    st.pen.label(),
                    st.color,
                    crate::theme::decimal(st.width, 1)
                ));
                if crate::press::held_in(&r, REMOVE) {
                    app.settings.recent_styles.retain(|x| *x != st);
                    app.settings_changed();
                } else if r.clicked() {
                    app.settings.apply_preset(&Preset {
                        name: String::new(),
                        style: st.clone(),
                        extra: None,
                    });
                    app.set_tool(Tool::Pen);
                    app.settings_changed();
                }
            }
        });
        ui.add_space(6.0);
    }
    ui.strong("Presets");
    {
        if app.settings.presets.is_empty() {
            ui.weak("Noch keine Presets gespeichert.");
        }
        let mut apply = None;
        let mut remove = None;
        let mut overwrite = None;
        for (i, p) in app.settings.presets.iter().enumerate() {
            ui.horizontal(|ui| {
                swatch(ui, p.style.color, false, 14.0);
                let label = format!(
                    "{} · {} · {} pt",
                    p.name,
                    p.style.pen.label(),
                    crate::theme::decimal(p.style.width, 1)
                );
                let entry = ui
                    .button(label)
                    .on_hover_text("Antippen übernimmt, lange drücken löscht");
                if crate::press::held_in(&entry, REMOVE) {
                    remove = Some(i);
                } else if entry.clicked() {
                    apply = Some(i);
                }
                if ui
                    .small_button("↻")
                    .on_hover_text("Mit dem aktuellen Stift überschreiben")
                    .clicked()
                {
                    overwrite = Some(i);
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
        }
        if let Some(i) = overwrite
            && app.settings.overwrite_preset(i)
        {
            app.set_status("Preset überschrieben", false);
            app.settings_changed();
        }
        if let Some(i) = remove {
            let gone = app.settings.presets.remove(i);
            app.settings_changed();
            let msg = format!("Preset „{}“ gelöscht", gone.name);
            let preset = Box::new(gone);
            app.set_status_with(msg, TakeBack::Preset { at: i, preset });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                crate::theme::text_field(&mut app.preset_name)
                    .hint_text("Name")
                    .desired_width(120.0),
            );
            if ui.button("Aktuellen Stift speichern").clicked() {
                let name = if app.preset_name.trim().is_empty() {
                    format!("Preset {}", app.settings.presets.len() + 1)
                } else {
                    app.preset_name.trim().to_owned()
                };
                app.settings.save_preset(name);
                app.preset_name.clear();
                app.settings_changed();
            }
        });
    }
}

pub fn status_bar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        let strokes: usize = app.tab.doc.pages.iter().map(|p| p.item_count()).sum();
        ui.label(format!(
            "{} Seite(n), {strokes} Striche",
            app.tab.doc.pages.len()
        ));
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
    });
}

/// Breite, die der Titel eines Tabs höchstens bekommt: Bei wenigen Tabs steht der
/// ganze Name da, bei vielen wird er gekürzt, damit möglichst alle Platz haben.
fn tab_title_width(free: f32, tabs: usize) -> f32 {
    /// Ränder, Schließen-Knopf und Abstand zum nächsten Tab.
    const AROUND: f32 = 56.0;
    (free / tabs.max(1) as f32 - AROUND).clamp(150.0, 320.0)
}

/// Tab-Leiste: Bibliothek, offene Notizen (umsortierbar per Ziehen, schließbar), „+“.
pub fn tab_bar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut activate = None;
    let mut close: Vec<usize> = Vec::new();
    let mut new_note = false;
    let mut library = false;
    let mut float = None;
    let mut rects = Vec::with_capacity(app.tab_count());
    let pointer = ui.ctx().pointer_interact_pos();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if icon_button_sized(ui, Icon::Library, app.show_library, 36.0)
            .on_hover_text(if app.note_behind_library().is_some() {
                "Zurück zur Notiz"
            } else {
                "Bibliothek: alle Notizen und Ordner"
            })
            .clicked()
        {
            library = true;
        }
        ui.add_space(4.0);
        let free = ui.available_width() - 40.0;
        let title_width = tab_title_width(free, app.tab_count());
        // Passen nicht alle Tabs in die Leiste, soll der aktive zu sehen sein, sobald
        // er wechselt. Danach darf man frei scrollen.
        let seen_id = egui::Id::unique("tab-leiste-gezeigt");
        let active = (0..app.tab_count()).find(|&i| app.tab_info(i).is_some_and(|(_, _, on)| on));
        let state = (active, app.tab_count(), free.round() as i32);
        let reveal = ui.data(|d| d.get_temp(seen_id)) != Some(state);
        ui.data_mut(|d| d.insert_temp(seen_id, state));
        // Das Mausrad scrollt auch ohne Umschalttaste.
        ui.style_mut().always_scroll_the_only_direction = true;
        let salt = "tab-leiste";
        let area = crate::press::scroll_area_id(ui, salt);
        egui::ScrollArea::horizontal()
            .id_salt(salt)
            .auto_shrink([true, true])
            .max_width(free)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for i in 0..app.tab_count() {
                        let Some((title, dirty, active)) = app.tab_info(i) else {
                            continue;
                        };
                        let label = format!("{}{title}", if dirty { "• " } else { "" });
                        // Aktiver Tab: helle Pille mit Schatten und Akzent-Strich, weich eingeblendet.
                        let t = ui.ctx().animate_bool_with_time(
                            egui::Id::unique(("schreibapp-tab", i)),
                            active,
                            crate::theme::anim_time(ui.ctx()),
                        );
                        let p = crate::theme::pal(ui);
                        let frame = egui::Frame::new()
                            .inner_margin(egui::Margin {
                                left: 14,
                                right: 6,
                                top: 6,
                                bottom: 6,
                            })
                            .corner_radius(crate::theme::RADIUS_M)
                            .fill(p.tab_active.gamma_multiply(t))
                            .shadow(egui::Shadow {
                                offset: [0, 2],
                                blur: 10,
                                spread: 0,
                                color: p.shadow.gamma_multiply(t * 0.8),
                            });
                        let inner = frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let text = egui::RichText::new(label);
                                let text = if active { text.strong() } else { text };
                                let r = ui
                                    .scope(|ui| {
                                        ui.set_max_width(title_width);
                                        ui.add(egui::Label::new(text).truncate().selectable(false))
                                    })
                                    .inner;
                                let x = icon_button_sized(ui, Icon::Close, false, 24.0)
                                    .on_hover_text(with_key(
                                        app,
                                        "Schließen",
                                        crate::shortcuts::Action::CloseTab,
                                    ));
                                (r, x)
                            })
                            .inner
                        });
                        let (label, close_resp) = inner.inner;
                        let rect = inner.response.rect;
                        // Der ganze Tab reagiert, nicht nur die Schrift.
                        let mut grip = rect;
                        grip.max.x = close_resp.rect.left();
                        let mut label_resp = ui.interact(
                            grip,
                            egui::Id::unique(("tab-griff", i)),
                            Sense::click_and_drag(),
                        );
                        if label
                            .intrinsic_size()
                            .is_some_and(|s| s.x > label.rect.width() + 1.0)
                        {
                            label_resp = label_resp.on_hover_text(&title);
                        }
                        if t > 0.0 {
                            let y = rect.bottom() - 3.0;
                            let half = 10.0 * t;
                            ui.painter().line_segment(
                                [
                                    egui::pos2(rect.center().x - half, y),
                                    egui::pos2(rect.center().x + half, y),
                                ],
                                egui::Stroke::new(3.0, crate::theme::accent().gamma_multiply(t)),
                            );
                        }
                        rects.push((i, rect));
                        if active && reveal {
                            ui.scroll_to_rect(rect.expand2(egui::vec2(24.0, 0.0)), None);
                        }
                        if close_resp.clicked() || label_resp.middle_clicked() {
                            close = vec![i];
                        } else if label_resp.clicked() {
                            activate = Some(i);
                        }
                        crate::menu_ui::context_menu(&label_resp, |ui| {
                            if ui.button("Schwebend öffnen").clicked() {
                                float = Some(i);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("Schließen").clicked() {
                                close = vec![i];
                                ui.close();
                            }
                            let others = app.tab_count() > 1;
                            if ui
                                .add_enabled(others, egui::Button::new("Andere schließen"))
                                .clicked()
                            {
                                activate = Some(i);
                                close = (0..app.tab_count()).filter(|k| *k != i).collect();
                                ui.close();
                            }
                        });
                        let swiped = crate::press::swipe_scrolls(&label_resp, area);
                        let lifted = crate::press::lifted(&label_resp);
                        if lifted {
                            egui::Popup::close_all(ui.ctx());
                        }
                        if lifted || (label_resp.drag_started() && !swiped) {
                            app.tab_drag = Some(i);
                            activate = Some(i);
                        }
                    }
                });
            });
        if icon_button_sized(ui, Icon::Plus, false, 34.0)
            .on_hover_text(with_key(app, "Neue Notiz", crate::shortcuts::Action::New))
            .clicked()
        {
            new_note = true;
        }
    });

    // Vor dem Umsortieren: Danach steht an dieser Stelle schon ein anderer Tab.
    if let Some(i) = activate {
        app.activate(i);
    }
    // Umsortieren: gezogenen Tab an die Stelle des Tabs unter dem Zeiger setzen.
    if let Some(from) = app.tab_drag {
        if ui.input(|i| i.pointer.any_down()) {
            if let Some(p) = pointer
                && let Some(to) = tab_drop(&rects, from, p.x)
            {
                app.move_tab(from, to);
                app.tab_drag = Some(to);
            }
        } else {
            app.tab_drag = None;
        }
    }

    if library {
        match app.note_behind_library() {
            Some(i) => app.activate(i),
            None => app.open_library(),
        }
    }
    // Von hinten, damit die übrigen Stellen gültig bleiben. Fragt ein Entwurf nach,
    // bleiben weitere Entwürfe offen: Es gibt immer nur eine Rückfrage.
    close.sort_unstable();
    for i in close.into_iter().rev() {
        app.close_tab(i);
    }
    if let Some(i) = float {
        app.open_float_tab(i);
    }
    if new_note {
        let ctx = ui.ctx().clone();
        app.request(&ctx, PendingAction::New);
    }
}

/// Stelle, an die der gezogene Tab `from` rückt. Erst wenn er dort auch unter dem
/// Zeiger liegt, sonst sprängen ein schmaler und ein breiter Tab hin und her.
fn tab_drop(tabs: &[(usize, egui::Rect)], from: usize, x: f32) -> Option<usize> {
    let width = tabs.iter().find(|(i, _)| *i == from)?.1.width();
    let (to, over) = tabs.iter().find(|(_, r)| r.x_range().contains(x))?;
    let reached = match to.cmp(&from) {
        std::cmp::Ordering::Less => x <= over.left() + width,
        std::cmp::Ordering::Equal => false,
        std::cmp::Ordering::Greater => x >= over.right() - width,
    };
    reached.then_some(*to)
}

/// Meldung unten in der Mitte, verschwindet nach 6 s (Fehler nach 10 s).
pub fn toast(app: &mut SchreibApp, ctx: &egui::Context) {
    app.take_back_button = None;
    let Some((msg, err, at)) = &app.status else {
        return;
    };
    let limit = Duration::from_secs(if *err { 10 } else { 6 });
    if at.elapsed() >= limit {
        app.status = None;
        return;
    }
    let (msg, err) = (msg.clone(), *err);
    let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("meldung"));
    let mut offset = app.bottom.offset(18.0);
    offset.x = crate::app::bottom::beside_menu(ctx, layer);
    let tapped = egui::Area::new(layer.id)
        .anchor(egui::Align2::CENTER_BOTTOM, offset)
        .interactable(true)
        .order(layer.order)
        .show(ctx, |ui| message(ui, &msg, err, app.take_back_label()))
        .inner;
    app.take_back_button = tapped.button;
    if tapped.take_back {
        app.take_back();
    } else if tapped.dismiss {
        app.status = None;
    }
    ctx.request_repaint_after(Duration::from_millis(500));
}

/// Was mit der Meldung passiert ist.
#[derive(Debug, Default, PartialEq)]
struct Tapped {
    /// Fläche des Knopfs „Zurückholen“ oder „Rückgängig“.
    button: Option<egui::Rect>,
    take_back: bool,
    /// Meldung angetippt: Sie verschwindet.
    dismiss: bool,
}

/// Inhalt der Meldung: Text und, wenn es etwas zurückzunehmen gibt, ein Knopf.
fn message(ui: &mut egui::Ui, msg: &str, err: bool, button: Option<&str>) -> Tapped {
    let fill = if err {
        Color32::from_rgb(0xB3, 0x26, 0x1E)
    } else {
        Color32::from_rgb(0x2B, 0x2D, 0x33)
    };
    let mut tapped = Tapped::default();
    let frame = egui::Frame::new()
        .fill(fill.gamma_multiply(0.94))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(14, 8))
        .show(ui, |ui| {
            ui.set_max_width(640.0);
            let text = egui::Label::new(egui::RichText::new(msg).color(Color32::WHITE));
            let Some(button) = button else {
                ui.add(text);
                return;
            };
            ui.horizontal(|ui| {
                tapped.dismiss = ui.add(text.sense(Sense::click())).clicked();
                ui.add_space(6.0);
                let label = egui::RichText::new(button).strong().color(Color32::WHITE);
                let button = ui.add(egui::Button::new(label).fill(Color32::from_white_alpha(38)));
                tapped.button = Some(button.rect);
                tapped.take_back = button.clicked();
            });
        });
    // Läge die ganze Fläche über dem Knopf, bekäme sie dessen Klick.
    if button.is_none() {
        tapped.dismiss = frame.response.interact(Sense::click()).clicked();
    }
    tapped
}

#[cfg(test)]
mod tests {
    use super::{OwnColors, parse_page_range, tab_title_width};
    use ink_core::Rgba;

    #[test]
    fn every_color_picked_in_the_menu_stays() {
        let mut settings = crate::settings::Settings::default();
        let before = settings.favorites.len();
        let mut own = OwnColors::default();
        for i in 0..12_u8 {
            // Ziehen im Farbfeld: viele Zwischenfarben, nur die letzte zählt.
            for step in 0..30 {
                own.picked = Some(Rgba::rgb(step, 255, i));
                own.open = true;
                assert!(!own.settle(&mut settings));
            }
            assert!(own.settle(&mut settings), "Menü zu");
            assert!(!own.settle(&mut settings), "nur einmal");
        }
        assert_eq!(settings.favorites.len(), before + 12);
        // Eine vorhandene Farbe kommt nicht doppelt dazu.
        own.picked = Some(Rgba::rgb(29, 255, 3));
        assert!(!own.settle(&mut settings));
        assert_eq!(settings.favorites.len(), before + 12);
    }

    #[test]
    fn the_button_in_the_message_gets_its_own_click() {
        let tap = |button: Option<&str>, on_button: bool| {
            let ctx = egui::Context::default();
            let (mut seen, mut at) = (super::Tapped::default(), egui::pos2(30.0, 20.0));
            for n in 0..5 {
                let press = |pressed| egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                let input = egui::RawInput {
                    time: Some(f64::from(n) / 60.0),
                    events: match n {
                        2 => vec![egui::Event::PointerMoved(at), press(true)],
                        3 => vec![press(false)],
                        _ => Vec::new(),
                    },
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let now = super::message(ui, "Farbe gelöscht", false, button);
                    seen.take_back |= now.take_back;
                    seen.dismiss |= now.dismiss;
                    seen.button = now.button;
                });
                out.textures_delta.clear();
                if let Some(r) = seen.button.filter(|_| on_button) {
                    at = r.center();
                }
            }
            (seen.take_back, seen.dismiss)
        };
        assert_eq!(tap(Some("Zurückholen"), true), (true, false));
        assert_eq!(tap(Some("Zurückholen"), false), (false, true));
        assert_eq!(tap(None, false), (false, true));
    }

    #[test]
    fn a_dragged_tab_never_jumps_back_and_forth() {
        let row = |widths: [f32; 2]| {
            let mut x = 0.0;
            let mut tabs = Vec::new();
            for (i, w) in widths.into_iter().enumerate() {
                let at = egui::pos2(x, 0.0);
                tabs.push((i, egui::Rect::from_min_size(at, egui::vec2(w, 40.0))));
                x += w + 4.0;
            }
            tabs
        };
        // Schmaler Tab über einen breiten: erst, wenn er danach unter dem Zeiger liegt.
        let tabs = row([80.0, 200.0]);
        assert_eq!(super::tab_drop(&tabs, 0, 40.0), None);
        assert_eq!(super::tab_drop(&tabs, 0, 120.0), None);
        assert_eq!(super::tab_drop(&tabs, 0, 230.0), Some(1));
        let swapped = row([200.0, 80.0]);
        assert_eq!(super::tab_drop(&swapped, 1, 230.0), None);
        assert_eq!(super::tab_drop(&swapped, 1, 50.0), Some(0));
        // Ein breiter Tab rückt sofort.
        assert_eq!(super::tab_drop(&swapped, 0, 210.0), Some(1));
        // Neben der Leiste passiert nichts.
        assert_eq!(super::tab_drop(&tabs, 0, 900.0), None);
    }

    #[test]
    fn tab_titles_shrink_with_the_number_of_tabs() {
        // Wenige Tabs: lange Namen bleiben lesbar, sprengen die Leiste aber nicht.
        assert_eq!(tab_title_width(1300.0, 1), 320.0);
        assert_eq!(tab_title_width(1300.0, 3), 320.0);
        // Viele Tabs: alle passen, bis die Titel zu kurz würden.
        for tabs in 4..=6 {
            assert!((tab_title_width(1300.0, tabs) + 56.0) * tabs as f32 <= 1300.5);
        }
        assert_eq!(tab_title_width(1300.0, 30), 150.0);
        assert_eq!(tab_title_width(0.0, 0), 150.0);
    }

    #[test]
    fn page_ranges() {
        assert_eq!(parse_page_range("1-3, 5", 10), Ok(vec![0, 1, 2, 4]));
        assert_eq!(parse_page_range("8-", 10), Ok(vec![7, 8, 9]));
        assert_eq!(parse_page_range("3-1;2", 5), Ok(vec![0, 1, 2]));
        assert_eq!(parse_page_range("", 5), Ok(vec![]));
        assert!(parse_page_range("0", 5).is_err());
        assert!(parse_page_range("7", 5).is_err());
        assert!(parse_page_range("a-b", 5).is_err());
    }
}
