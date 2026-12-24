//! Dialog „Element einfügen“: Koordinatensystem, Funktionsgraph, Tabelle, Zahlenstrahl, Rechnung.

use super::SchreibApp;
use super::lasso::Selection;
use crate::settings::Tool;
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use ink_core::Point;
use ink_core::document::Item;
use ink_core::selection;
use ink_core::templates::{
    Calculation, CoordSystem, LogGrid, Logic, LogicKind, NumberLine, PLOT_COLORS, Plot,
    PlotFunction, PolarGrid, Table, Template,
};

const CM: f32 = 72.0 / 2.54;

fn to_color32(c: ink_core::Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn bounds(items: &[Item]) -> ink_core::Rect {
    let mut r = ink_core::Rect::EMPTY;
    for it in items {
        let b = it.bounds();
        if !b.is_empty() {
            r.include_point(b.min);
            r.include_point(b.max);
        }
    }
    r
}

/// Höhe der Vorschau im Dialog.
const PREVIEW_H: f32 = 260.0;
/// Reiter, Überschrift, Knöpfe und Ränder des Dialogs.
const DIALOG_REST_H: f32 = 222.0;
/// So viel Platz brauchen die Einstellungen einer Funktion.
const OPTIONS_H: f32 = 364.0;

/// Oberkante des Dialogs und größte Höhe der Einstellungen. Passen sie nicht
/// (kleines Fenster, viele Funktionen), scrollen sie; „Einfügen“ bleibt sichtbar.
fn dialog_layout(window: f32) -> (f32, f32) {
    let fixed = PREVIEW_H + DIALOG_REST_H;
    let top = ((window - fixed - OPTIONS_H) * 0.5).max(8.0);
    let options = (window - 2.0 * top - fixed).clamp(80.0, OPTIONS_H);
    (top, options)
}

/// Text der leeren Vorschau: Ohne Eingabe ist noch nichts falsch.
fn empty_text(tpl: &Template) -> &'static str {
    let expr = match tpl {
        Template::Logic(l) => &l.expr,
        Template::Calc(c) => &c.expr,
        _ => return "Ungültige Werte",
    };
    if expr.trim().is_empty() {
        "Vorschau erscheint nach der Eingabe"
    } else {
        "Ungültiger Ausdruck"
    }
}

/// Vorschau der Elemente, eingepasst in `area`; `empty` steht dort, wenn es
/// nichts zu zeigen gibt.
fn preview(painter: &egui::Painter, area: Rect, items: &[Item], empty: &str) {
    painter.rect_filled(area, 6.0, Color32::WHITE);
    let b = bounds(items);
    if b.is_empty() {
        painter.text(
            area.center(),
            egui::Align2::CENTER_CENTER,
            empty,
            egui::FontId::proportional(14.0),
            Color32::GRAY,
        );
        return;
    }
    let inner = area.shrink(14.0);
    let s = (inner.width() / b.width().max(1.0)).min(inner.height() / b.height().max(1.0));
    let off = inner.center().to_vec2()
        - vec2((b.min.x + b.max.x) * 0.5 * s, (b.min.y + b.max.y) * 0.5 * s);
    let map = |p: Point| pos2(p.x * s, p.y * s) + off;
    for it in items {
        match it {
            Item::Stroke(st) => {
                let pts: Vec<Pos2> = st.points.iter().map(|p| map(p.pos())).collect();
                let w = (st.style.width * s).clamp(0.5, 3.0);
                painter.add(egui::Shape::line(
                    pts,
                    Stroke::new(w, to_color32(st.style.color)),
                ));
            }
            Item::Text(t) => {
                let size = t.font_size * s;
                if size >= 4.0 {
                    painter.text(
                        map(t.placement.apply(Point::new(0.0, 0.0))),
                        egui::Align2::LEFT_TOP,
                        &t.text,
                        egui::FontId::proportional(size),
                        to_color32(t.color),
                    );
                }
            }
            Item::Image(_) => {}
        }
    }
}

fn num(
    ui: &mut egui::Ui,
    label: &str,
    v: &mut f32,
    speed: f32,
    range: std::ops::RangeInclusive<f32>,
) {
    ui.label(label);
    ui.add(
        crate::theme::number(v)
            .speed(speed)
            .range(range)
            .max_decimals(2),
    );
}

fn cm(ui: &mut egui::Ui, label: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>) {
    let mut c = *v / CM;
    ui.label(label);
    if ui
        .add(
            crate::theme::number(&mut c)
                .speed(0.05)
                .range(range)
                .suffix(" cm")
                .max_decimals(2),
        )
        .changed()
    {
        *v = c * CM;
    }
}

fn coord_fields(ui: &mut egui::Ui, c: &mut CoordSystem) {
    num(ui, "x von", &mut c.x_min, 0.5, -1000.0..=1000.0);
    num(ui, "bis", &mut c.x_max, 0.5, -1000.0..=1000.0);
    ui.end_row();
    num(ui, "y von", &mut c.y_min, 0.5, -1000.0..=1000.0);
    num(ui, "bis", &mut c.y_max, 0.5, -1000.0..=1000.0);
    ui.end_row();
    num(ui, "Schritt", &mut c.step, 0.1, 0.01..=1000.0);
    cm(ui, "Einheit", &mut c.unit, 0.1..=10.0);
    ui.end_row();
    ui.label("Achsen");
    ui.add(crate::theme::text_field(&mut c.x_name).desired_width(60.0));
    ui.label("/");
    ui.horizontal(|ui| {
        ui.add(crate::theme::text_field(&mut c.y_name).desired_width(60.0));
        if ui
            .small_button("Re/Im")
            .on_hover_text("Komplexe Zahlenebene")
            .clicked()
        {
            c.x_name = "Re".into();
            c.y_name = "Im".into();
        }
        if ui.small_button("x/y").clicked() {
            c.x_name = "x".into();
            c.y_name = "y".into();
        }
    });
    ui.end_row();
    ui.checkbox(&mut c.grid, "Gitter");
    ui.checkbox(&mut c.labels, "Beschriftung");
    ui.end_row();
}

fn decades(ui: &mut egui::Ui, label: &str, d: &mut u32, start: &mut i32) {
    ui.label(label);
    ui.add(
        crate::theme::number(d)
            .range(0..=8)
            .custom_formatter(|v, _| {
                if v < 0.5 {
                    "linear".into()
                } else {
                    format!("{v:.0} Dekaden")
                }
            }),
    );
    ui.label("ab 10^");
    ui.add(crate::theme::number(start).range(-12..=12));
    ui.end_row();
}

/// Liste der Funktionen mit Farbe, Fehleranzeige, Entfernen und Hinzufügen.
fn function_list(ui: &mut egui::Ui, p: &mut Plot) {
    let mut remove = None;
    let n = p.functions.len();
    for (i, f) in p.functions.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            crate::color_ui::color_button(ui, &mut f.color, "Farbe der Funktion");
            ui.label("f(x) =");
            ui.add(
                crate::theme::text_field(&mut f.expr)
                    .hint_text("z. B. sin(x) oder 0,5x^2 − 1")
                    .desired_width(300.0),
            );
            if n > 1 && ui.small_button("×").on_hover_text("Entfernen").clicked() {
                remove = Some(i);
            }
        });
        if !f.expr.trim().is_empty()
            && let Err(e) = ink_core::templates::parse_function(&f.expr)
        {
            ui.colored_label(crate::theme::danger(ui), e);
        }
    }
    if let Some(i) = remove {
        p.functions.remove(i);
    }
    ui.horizontal(|ui| {
        if p.functions.len() < PLOT_COLORS.len() && ui.button("+ Funktion").clicked() {
            let color = PLOT_COLORS
                .iter()
                .copied()
                .find(|c| !p.functions.iter().any(|f| f.color == *c))
                .unwrap_or(PLOT_COLORS[0]);
            p.functions.push(PlotFunction {
                expr: String::new(),
                color,
            });
            // Die Liste ist gewachsen: neue Zeile und Knopf im Blick behalten.
            ui.scroll_with_delta(vec2(0.0, -2.0 * crate::theme::CONTROL_H));
        }
        ui.label("Strichstärke");
        ui.add(
            crate::theme::number(&mut p.width)
                .speed(0.05)
                .range(0.3..=8.0)
                .suffix(" pt")
                .max_decimals(1),
        );
    });
}

impl SchreibApp {
    pub(crate) fn open_template_dialog(&mut self) {
        self.template_dialog = Some(Template::Coord(CoordSystem::default()));
    }

    /// Dialog direkt auf „Tabelle“ öffnen.
    pub(crate) fn open_table_dialog(&mut self) {
        self.template_dialog = Some(Template::Table(Table::default()));
    }

    /// Dialog direkt auf „Rechnung“ öffnen.
    pub(crate) fn open_calc_dialog(&mut self) {
        self.template_dialog = Some(Template::Calc(Calculation::default()));
    }

    /// Dialog zeichnen (falls offen).
    pub(crate) fn template_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(mut tpl) = self.template_dialog.take() else {
            return;
        };
        let mut insert = false;
        let mut close = false;
        let (top, options_h) = dialog_layout(ctx.content_rect().height());
        let id = egui::Id::unique("vorlage-dialog");
        // Fest am oberen Rand statt mittig: Die Arten sind verschieden hoch, und
        // die Reiter rutschten sonst beim Wechseln unter dem Stift weg.
        let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_TOP, vec2(0.0, top));
        egui::Modal::new(id).area(area).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.heading("Element einfügen");
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let is_coord = matches!(
                    tpl,
                    Template::Coord(_) | Template::Polar(_) | Template::Log(_)
                );
                if ui
                    .selectable_label(is_coord, "Koordinaten")
                    .clicked()
                    && !is_coord
                {
                    tpl = Template::Coord(CoordSystem::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::Table(_)), "Tabelle")
                    .clicked()
                {
                    tpl = Template::Table(Table::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::NumberLine(_)), "Zahlenstrahl")
                    .clicked()
                {
                    tpl = Template::NumberLine(NumberLine::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::Plot(_)), "Funktion")
                    .clicked()
                {
                    tpl = Template::Plot(Plot::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::Logic(_)), "Logik")
                    .clicked()
                {
                    tpl = Template::Logic(Logic::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::Symbol(_)), "Schaltzeichen")
                    .clicked()
                {
                    tpl = Template::Symbol(ink_core::circuit::Symbol::default());
                }
                if ui
                    .selectable_label(matches!(tpl, Template::Calc(_)), "Rechnung")
                    .clicked()
                {
                    tpl = Template::Calc(Calculation::default());
                }
            });
            ui.separator();
            crate::menu_ui::scroll_up_to(options_h).show(ui, |ui| {
                if matches!(
                    tpl,
                    Template::Coord(_) | Template::Polar(_) | Template::Log(_)
                ) {
                    ui.horizontal(|ui| {
                        ui.label("Art");
                        if ui
                            .selectable_label(matches!(tpl, Template::Coord(_)), "Kartesisch")
                            .clicked()
                        {
                            tpl = Template::Coord(CoordSystem::default());
                        }
                        if ui
                            .selectable_label(matches!(tpl, Template::Polar(_)), "Polar")
                            .clicked()
                        {
                            tpl = Template::Polar(PolarGrid::default());
                        }
                        if ui
                            .selectable_label(matches!(tpl, Template::Log(_)), "Logarithmisch")
                            .clicked()
                        {
                            tpl = Template::Log(LogGrid::default());
                        }
                    });
                }
                egui::Grid::new("vorlage-werte")
                    .num_columns(4)
                    .spacing(vec2(10.0, 6.0))
                    .show(ui, |ui| match &mut tpl {
                        Template::Coord(c) => coord_fields(ui, c),
                        Template::Plot(p) => coord_fields(ui, &mut p.coord),
                        Template::Polar(p) => {
                            num(ui, "Radius bis", &mut p.max_r, 0.5, 0.5..=100.0);
                            num(ui, "Schritt", &mut p.step, 0.1, 0.05..=100.0);
                            ui.end_row();
                            num(ui, "Winkel alle", &mut p.angle_step, 1.0, 5.0..=180.0);
                            cm(ui, "Einheit", &mut p.unit, 0.1..=10.0);
                            ui.end_row();
                            ui.checkbox(&mut p.labels, "Beschriftung");
                            ui.end_row();
                        }
                        Template::Log(l) => {
                            decades(ui, "x-Achse", &mut l.x_decades, &mut l.x_start);
                            decades(ui, "y-Achse", &mut l.y_decades, &mut l.y_start);
                            cm(ui, "Dekade", &mut l.decade, 1.0..=15.0);
                            ui.checkbox(&mut l.labels, "Beschriftung");
                            ui.end_row();
                        }
                        Template::Table(t) => {
                            ui.label("Zeilen");
                            ui.add(crate::theme::number(&mut t.rows).range(1..=60));
                            ui.label("Spalten");
                            ui.add(crate::theme::number(&mut t.cols).range(1..=30));
                            ui.end_row();
                            cm(ui, "Zellbreite", &mut t.cell_w, 0.3..=15.0);
                            cm(ui, "Zellhöhe", &mut t.cell_h, 0.3..=10.0);
                            ui.end_row();
                            ui.checkbox(&mut t.header, "Kopfzeile absetzen");
                            ui.end_row();
                        }
                        Template::NumberLine(n) => {
                            num(ui, "von", &mut n.min, 0.5, -1000.0..=1000.0);
                            num(ui, "bis", &mut n.max, 0.5, -1000.0..=1000.0);
                            ui.end_row();
                            num(ui, "Schritt", &mut n.step, 0.1, 0.01..=1000.0);
                            cm(ui, "Einheit", &mut n.unit, 0.1..=10.0);
                            ui.end_row();
                            ui.checkbox(&mut n.labels, "Beschriftung");
                            ui.end_row();
                        }
                        Template::Logic(l) => {
                            ui.label("Darstellung");
                            ui.horizontal(|ui| {
                                for k in LogicKind::ALL {
                                    ui.selectable_value(&mut l.kind, k, k.label());
                                }
                            });
                            ui.end_row();
                            ui.label("Ausdruck");
                            ui.add(
                                crate::theme::text_field(&mut l.expr)
                                    .hint_text("z. B. Y = A·B + !C")
                                    .min_size(vec2(300.0, 0.0)),
                            );
                            ui.end_row();
                            if let Err(e) = ink_core::logic::parse(&l.expr) {
                                ui.label("");
                                ui.colored_label(crate::theme::danger(ui), e.to_string());
                                ui.end_row();
                            } else if l.kind == LogicKind::KMap
                                && ink_core::logic::parse(&l.expr)
                                    .is_ok_and(|f| !(1..=4).contains(&f.vars.len()))
                            {
                                ui.label("");
                                ui.colored_label(
                                    crate::theme::danger(ui),
                                    "KV-Diagramm: 1 bis 4 Variablen",
                                );
                                ui.end_row();
                            }
                        }
                        Template::Symbol(s) => {
                            ui.label("Bauteil");
                            let before = s.kind;
                            egui::ComboBox::from_id_salt("schaltzeichen")
                                .selected_text(s.kind.label())
                                .height(420.0)
                                .show_ui(ui, |ui| {
                                    for k in ink_core::circuit::SymbolKind::ALL {
                                        ui.selectable_value(&mut s.kind, k, k.label());
                                    }
                                });
                            if s.kind != before {
                                s.kind.default_name().clone_into(&mut s.name);
                            }
                            ui.end_row();
                            ui.label("Bezeichnung");
                            ui.add(
                                crate::theme::text_field(&mut s.name)
                                    .hint_text("z. B. R1 = 1 kΩ")
                                    .desired_width(160.0),
                            );
                            ui.end_row();
                            ui.checkbox(&mut s.vertical, "Senkrecht");
                            ui.end_row();
                            cm(ui, "Raster", &mut s.grid, 0.2..=1.5);
                            ui.end_row();
                        }
                        Template::Calc(c) => {
                            ui.label("Ausdruck");
                            let r = ui.add(
                                crate::theme::text_field(&mut c.expr)
                                    .hint_text("z. B. 2·sin(pi/6) + sqrt(16)")
                                    .min_size(vec2(300.0, 0.0)),
                            );
                            // Nur wenn kein anderes Feld bearbeitet wird, sonst ließe
                            // sich die Schriftgröße nicht eintippen.
                            if c.expr.is_empty() && ui.memory(|m| m.focused().is_none()) {
                                r.request_focus();
                            }
                            ui.end_row();
                            ui.label("Ergebnis");
                            if c.expr.trim().is_empty() {
                                ui.weak("–");
                            } else {
                                match c.result() {
                                    Ok(v) => {
                                        ui.strong(v);
                                    }
                                    Err(e) => {
                                        ui.colored_label(crate::theme::danger(ui), e);
                                    }
                                }
                            }
                            ui.end_row();
                            num(ui, "Schriftgröße", &mut c.size, 0.5, 6.0..=72.0);
                            ui.end_row();
                        }
                    });
                if let Template::Plot(p) = &mut tpl {
                    ui.add_space(4.0);
                    function_list(ui, p);
                }
                if matches!(tpl, Template::Logic(_)) {
                    ui.weak(
                        "NICHT: ! ~ ¬ A' · UND: & * · oder nebeneinander · ODER: | + · XOR: ^ oder xor · \
                         Konstanten 0 und 1 · bis 6 Variablen",
                    );
                }
                if matches!(tpl, Template::Calc(_)) {
                    ui.weak(
                        "Funktionen: sin cos tan asin acos atan sinh cosh tanh exp ln log log2 \
                         sqrt abs floor ceil round sign · Konstanten: pi e · Komma oder Punkt",
                    );
                }
            });
            ui.add_space(6.0);
            let items = tpl.build();
            let (rect, _) =
                ui.allocate_exact_size(vec2(600.0, PREVIEW_H), egui::Sense::hover());
            preview(ui.painter(), rect, &items, empty_text(&tpl));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ok = !items.is_empty();
                if ui
                    .add_enabled(
                        ok,
                        egui::Button::new("Einfügen")
                            .fill(crate::theme::accent().gamma_multiply(0.2)),
                    )
                    .clicked()
                {
                    insert = true;
                }
                if ui.button("Abbrechen").clicked() {
                    close = true;
                }
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if insert {
            self.insert_template(&tpl);
        } else if !close {
            self.template_dialog = Some(tpl);
        } else {
            // Abgebrochen: ein Einfügeort aus dem Langdruck-Menü verfällt.
            self.insert_at = None;
        }
    }

    /// Fügt die Vorlage in der Mitte der Ansicht ein und wählt sie aus.
    fn insert_template(&mut self, tpl: &Template) {
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        self.commit_text();
        let items = tpl.build();
        let b = bounds(&items);
        if b.is_empty() {
            return;
        }
        let anchor = self
            .insert_at
            .take()
            .filter(|(p, _)| *p < self.tab.doc.pages.len());
        let page_idx = anchor.map_or_else(
            || {
                self.tab
                    .current_page
                    .min(self.tab.doc.pages.len().saturating_sub(1))
            },
            |(p, _)| p,
        );
        let slots = self.tab.slots();
        let Some(slot) = slots.get(page_idx) else {
            return;
        };
        let canvas = self.last_canvas;
        let Some(page) = self.tab.doc.pages.get(page_idx) else {
            return;
        };
        let (pw, ph) = page.size.dimensions();
        let target = if let Some((_, pt)) = anchor {
            pt
        } else if canvas.width() > 0.0 {
            self.tab.camera.page_point(canvas, slot, canvas.center())
        } else {
            Point::new(pw * 0.5, ph * 0.3)
        };
        let half = Point::new(b.width() * 0.5, b.height() * 0.5);
        let target = Point::new(
            target
                .x
                .clamp(half.x.min(pw * 0.5), (pw - half.x).max(pw * 0.5)),
            target
                .y
                .clamp(half.y.min(ph * 0.5), (ph - half.y).max(ph * 0.5)),
        );
        let offset = target - (b.min + b.max) * 0.5;
        let Some((tx, ids)) = selection::paste_items(page, &items, offset) else {
            return;
        };
        match self.tab.history.execute(&mut self.tab.doc, tx) {
            Ok(pages) => {
                self.invalidate(&pages);
                self.tab.dirty = true;
                if self.settings.tool != Tool::Lasso {
                    self.settings.tool = Tool::Lasso;
                    self.settings_changed();
                }
                self.tab.selection = Some(Selection {
                    page: page_idx,
                    ids: ids.into_iter().collect(),
                });
                self.set_status(format!("{} eingefügt", tpl.label()), false);
            }
            Err(e) => self.set_status(format!("Einfügen fehlgeschlagen: {e}"), true),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_insert_button_stays_inside_the_window() {
        for window in [600.0, 760.0, 912.0, 1400.0] {
            let (top, options) = dialog_layout(window);
            let bottom = top + options + PREVIEW_H + DIALOG_REST_H;
            assert!(
                bottom <= window,
                "Fenster {window}: Dialog endet bei {bottom}"
            );
        }
        // Genug Platz: nichts muss scrollen.
        assert_eq!(dialog_layout(912.0).1, OPTIONS_H);
    }
}
