//! Seiten: Papiervorlage zeichnen, Seitenleiste mit Miniaturen, Seiten-Menü.

use crate::app::SchreibApp;
use crate::toolbar::{swatch, to_color32};
use egui::{Painter, Pos2, Rect, Sense, Vec2};
use ink_core::document::PageMark;
use ink_core::pages;
use ink_core::paper::{PaperKind, PaperMark, PaperTemplate};
use ink_core::{PageSize, Rgba};
use ink_render::{CanvasFrame, PageDraw, PageView};

/// Breite der Seitenleiste in egui-Punkten.
pub const SIDEBAR_WIDTH: f32 = 150.0;
const THUMB_WIDTH: f32 = 112.0;
/// Höchstes Seitenverhältnis normaler Miniaturen (Endlos-Seiten wachsen dagegen nach unten).
const THUMB_MAX_ASPECT: f32 = 1.6;

/// Maßstab einer Miniatur: normale Seiten passen ganz hinein, Endlos-Seiten behalten
/// die volle Breite und werden mit ihrer Länge höher.
fn thumb_scale(w: f32, h: f32, endless: bool) -> f32 {
    let by_width = THUMB_WIDTH / w.max(1.0);
    if endless {
        by_width
    } else {
        by_width.min(THUMB_WIDTH * THUMB_MAX_ASPECT / h.max(1.0))
    }
}

/// Kleinster Linienabstand auf dem Bildschirm, der noch gezeichnet wird (egui-Punkte).
const MIN_SCREEN_PITCH: f32 = 4.0;

pub(crate) const PAPER_COLORS: [(&str, Rgba); 4] = [
    ("Weiß", Rgba::WHITE),
    ("Creme", Rgba::rgb(0xFF, 0xF8, 0xE7)),
    ("Hellgrau", Rgba::rgb(0xF0, 0xF0, 0xF0)),
    ("Dunkel", Rgba::rgb(0x2B, 0x2D, 0x31)),
];
const LINE_COLORS: [(&str, Rgba); 4] = [
    ("Blaugrau", Rgba::rgb(0xC8, 0xD3, 0xE0)),
    ("Grau", Rgba::rgb(0xC4, 0xC4, 0xC4)),
    ("Hellblau", Rgba::rgb(0x9F, 0xC3, 0xEE)),
    ("Dunkelgrau", Rgba::rgb(0x5A, 0x60, 0x6B)),
];

/// Zeichnet die Linien/Punkte der Vorlage einer Seite.
/// `screen` ist das Seitenrechteck auf dem Bildschirm, `visible` der sichtbare
/// Ausschnitt in Seitenkoordinaten.
pub fn paint_paper(
    painter: &Painter,
    template: &PaperTemplate,
    (w, h): (f32, f32),
    screen: Rect,
    visible: ink_core::Rect,
) {
    if template.kind == PaperKind::Blank || w <= 0.0 {
        return;
    }
    let zoom = screen.width() / w;
    if zoom <= 0.0 {
        return;
    }
    let to_screen =
        |p: ink_core::Point| Pos2::new(screen.min.x + p.x * zoom, screen.min.y + p.y * zoom);
    for mark in template.marks(w, h, visible, MIN_SCREEN_PITCH / zoom) {
        match mark {
            PaperMark::Line { a, b, width, color } => {
                painter.line_segment(
                    [to_screen(a), to_screen(b)],
                    egui::Stroke::new((width * zoom).max(0.6), to_color32(color)),
                );
            }
            PaperMark::Dot { c, r, color } => {
                painter.circle_filled(to_screen(c), (r * zoom).max(0.6), to_color32(color));
            }
        }
    }
}

/// Aktionen aus Seitenleiste und Menü (nach dem Zeichnen ausgeführt).
pub(crate) enum PageAction {
    Show(usize),
    /// Auswahl ändern: `toggle` (Strg/Auswahlmodus) oder `range` (Umschalt).
    Select {
        index: usize,
        toggle: bool,
        range: bool,
    },
    DuplicateSelection,
    CopySelection,
    Copy(usize),
    Paste(usize),
    SetTitle(usize, String),
    /// Farbe des Lesezeichens (Seitentitel) setzen.
    SetBookmarkColor(usize, Option<Rgba>),
    DeleteSelection,
    ClearSelection,
    InsertAt(usize),
    Duplicate(usize),
    Delete(usize),
    Move {
        from: usize,
        to: usize,
    },
    ToggleMark {
        pages: Vec<usize>,
        mark: PageMark,
    },
}

fn copy_pages(app: &mut SchreibApp, indices: &[usize]) {
    app.page_clipboard = ink_core::pages::PageClipboard::copy(&app.tab.doc, indices);
    let n = app.page_clipboard.pages.len();
    app.set_status(
        format!("{n} Seite(n) kopiert – in einem anderen Dokument über das Seitenmenü einfügen"),
        false,
    );
}

pub(crate) fn run(app: &mut SchreibApp, action: PageAction) {
    match action {
        PageAction::Show(i) => {
            app.tab.page_selection.clear();
            app.tab.select_anchor = Some(i);
            app.scroll_to_page(i);
        }
        PageAction::Select {
            index,
            toggle,
            range,
        } => select(app, index, toggle, range),
        PageAction::ClearSelection => {
            app.tab.page_selection.clear();
            app.select_mode = false;
        }
        PageAction::DuplicateSelection => {
            let sel = app.selected_indices();
            if let Some(tx) = pages::duplicate_many(&app.tab.doc, &sel) {
                let n = sel.len();
                app.apply(tx, "Seiten duplizieren");
                app.set_status(format!("{n} Seite(n) dupliziert"), false);
            }
        }
        PageAction::SetTitle(i, title) => {
            if let Some(tx) = pages::set_title(&app.tab.doc, i, &title) {
                app.apply(tx, "Seitentitel");
            }
        }
        PageAction::SetBookmarkColor(i, color) => {
            if let Some(tx) = pages::set_bookmark_color(&app.tab.doc, i, color) {
                app.apply(tx, "Lesezeichenfarbe");
            }
        }
        PageAction::CopySelection => {
            let sel = app.selected_indices();
            copy_pages(app, &sel);
        }
        PageAction::Copy(i) => copy_pages(app, &[i]),
        PageAction::Paste(at) => {
            let n = app.page_clipboard.pages.len();
            let clip = app.page_clipboard.clone();
            if let Some(tx) = clip.paste(&mut app.tab.doc, at) {
                app.apply(tx, "Seiten einfügen");
                app.scroll_to_page(at.min(app.tab.doc.pages.len().saturating_sub(1)));
                app.set_status(format!("{n} Seite(n) eingefügt"), false);
            }
        }
        PageAction::DeleteSelection => {
            let sel = app.selected_indices();
            match pages::delete_many(&app.tab.doc, &sel) {
                Some(tx) => {
                    let n = sel.len();
                    app.apply(tx, "Seiten löschen");
                    app.tab.page_selection.clear();
                    app.set_status_undo(if n == 1 {
                        "1 Seite gelöscht".to_owned()
                    } else {
                        format!("{n} Seiten gelöscht")
                    });
                }
                None => app.set_status("Mindestens eine Seite muss bleiben", true),
            }
        }
        PageAction::InsertAt(at) => {
            let tx = pages::insert_blank(&app.tab.doc, at);
            app.apply(tx, "Seite einfügen");
            app.scroll_to_page(at);
        }
        PageAction::Duplicate(i) => {
            if let Some(tx) = pages::duplicate_at(&app.tab.doc, i) {
                app.apply(tx, "Seite duplizieren");
                app.scroll_to_page(i + 1);
            }
        }
        PageAction::Delete(i) => match pages::delete_at(&app.tab.doc, i) {
            Some(tx) => {
                app.apply(tx, "Seite löschen");
                app.set_status_undo("Seite gelöscht");
            }
            None => app.set_status("Die letzte Seite kann nicht gelöscht werden", true),
        },
        PageAction::ToggleMark { pages, mark } => {
            if let Some(tx) = pages::toggle_mark(&app.tab.doc, &pages, mark) {
                app.apply(tx, "Seite markieren");
            }
        }
        PageAction::Move { from, to } => {
            if let Some(tx) = pages::move_to(&app.tab.doc, from, to) {
                app.apply(tx, "Seite verschieben");
                app.scroll_to_page(to);
            }
        }
    }
}

fn select(app: &mut SchreibApp, index: usize, toggle: bool, range: bool) {
    let Some(id) = app.tab.doc.pages.get(index).map(|p| p.id) else {
        return;
    };
    if range && let Some(anchor) = app.tab.select_anchor {
        let (a, b) = (anchor.min(index), anchor.max(index));
        for p in app.tab.doc.pages.iter().take(b + 1).skip(a) {
            app.tab.page_selection.insert(p.id);
        }
    } else if toggle {
        if !app.tab.page_selection.remove(&id) {
            app.tab.page_selection.insert(id);
        }
        app.tab.select_anchor = Some(index);
    }
}

/// Seitenleiste: Miniaturen aller Seiten. Antippen springt zur Seite. Mit der
/// Maus sortiert Ziehen um und die rechte Taste öffnet das Menü. Finger und Stift
/// wischen zum Scrollen, langes Drücken öffnet das Menü, Weiterziehen sortiert um.
pub fn sidebar(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let mut action: Option<PageAction> = None;
    // Die Leiste ist schmal: Mit den üblichen Abständen ragten „Anmerkungen“,
    // „Exportieren“ und der Seitenfilter über den Rand hinaus.
    ui.spacing_mut().button_padding.x = 6.0;
    ui.spacing_mut().item_spacing.x = 4.0;
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.strong("Seiten");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::theme::icon_button_sized(ui, crate::theme::Icon::Plus, false, 26.0)
                .on_hover_text("Neue Seite nach der aktuellen")
                .clicked()
            {
                action = Some(PageAction::InsertAt(app.tab.current_page + 1));
            }
        });
    });
    ui.horizontal(|ui| {
        if ui
            .selectable_label(app.select_mode, egui::RichText::new("Auswählen").small())
            .on_hover_text("Seiten antippen, um mehrere auszuwählen (auch Strg/Umschalt + Klick)")
            .clicked()
        {
            app.select_mode = !app.select_mode;
            if !app.select_mode {
                app.tab.page_selection.clear();
            }
        }
        if ui
            .selectable_label(
                app.annot_list.open,
                egui::RichText::new("Anmerkungen").small(),
            )
            .on_hover_text("Markierungen, Notizen und Lesezeichen dieses Dokuments")
            .clicked()
        {
            app.annot_list.open = !app.annot_list.open;
            app.annot_list.invalidate();
        }
    });
    if app.annot_list.open {
        ui.separator();
        app.annotation_list_ui(ui);
        if let Some(a) = action {
            run(app, a);
        }
        return;
    }
    ui.horizontal(|ui| {
        let toc: Vec<(usize, String, Rgba)> = pages::bookmarks(&app.tab.doc)
            .into_iter()
            .map(|e| (e.page, e.title.to_owned(), e.color))
            .collect();
        crate::menu_ui::menu_button(ui, egui::RichText::new("Inhalt").small(), |ui| {
            if toc.is_empty() {
                ui.weak("Noch keine Lesezeichen.\nTitel im Seitenmenü vergeben.");
            }
            for (i, t, c) in &toc {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot.center(), 5.0, to_color32(*c));
                    if ui.button(format!("{}  {t}", i + 1)).clicked() {
                        action = Some(PageAction::Show(*i));
                        ui.close();
                    }
                });
            }
        })
        .on_hover_text("Inhaltsverzeichnis (Seiten mit Titel)");
        let current = app.page_filter.map_or("Alle Seiten", PageMark::label);
        egui::ComboBox::from_id_salt("seitenfilter")
            .selected_text(egui::RichText::new(current).small())
            .width(ui.available_width())
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.page_filter, None, "Alle Seiten");
                for m in PageMark::ALL {
                    ui.selectable_value(&mut app.page_filter, Some(m), m.label());
                }
            })
            .response
            .on_hover_text("Nur markierte Seiten zeigen");
    });
    let selected = app.tab.page_selection.len();
    // Im Auswahlmodus steht die Leiste von Anfang an da. Erschiene sie erst mit der
    // ersten Seite, rutschten die Seiten unter dem Finger weg.
    if selected > 0 || app.select_mode {
        ui.label(format!("{selected} ausgewählt"));
        ui.horizontal_wrapped(|ui| {
            if selected == 0 {
                ui.disable();
            }
            if ui.small_button("Duplizieren").clicked() {
                action = Some(PageAction::DuplicateSelection);
            }
            if ui
                .small_button("Kopieren")
                .on_hover_text("Zum Einfügen in ein anderes Dokument")
                .clicked()
            {
                action = Some(PageAction::CopySelection);
            }
            if ui.small_button("Löschen").clicked() {
                action = Some(PageAction::DeleteSelection);
            }
            if ui.small_button("Aufheben").clicked() {
                action = Some(PageAction::ClearSelection);
            }
        });
        ui.weak("Vorlage und Format im Menü „Seite …“ gelten für die Auswahl.");
    }
    ui.separator();
    let frame_nr = ui.ctx().cumulative_pass_nr();
    let n = app.tab.doc.pages.len();
    let salt = "seitenleiste";
    let area = crate::press::scroll_area_id(ui, salt);
    egui::ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let dragged = egui::DragAndDrop::payload::<usize>(ui.ctx()).map(|p| *p);
            if dragged.is_some() {
                crate::press::scroll_at_edges(ui);
            }
            for i in 0..n {
                let Some(page) = app.tab.doc.pages.get(i) else {
                    break;
                };
                if let Some(f) = app.page_filter
                    && !page.marks.contains(&f)
                {
                    continue;
                }
                let (w, h) = page.size.dimensions();
                let endless = matches!(page.size, PageSize::Endless { .. });
                let in_selection = app.tab.page_selection.contains(&page.id);
                let scale = thumb_scale(w, h, endless);
                let thumb_w = w * scale;
                let thumb_h = h * scale;
                let (outer, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), thumb_h + 24.0),
                    Sense::click_and_drag(),
                );
                let rect = Rect::from_min_size(
                    Pos2::new(outer.center().x - thumb_w * 0.5, outer.min.y + 4.0),
                    Vec2::new(thumb_w, thumb_h),
                );
                if ui.is_rect_visible(outer) {
                    let painter = ui.painter_at(outer);
                    let paper = page.background.paper_color();
                    if in_selection {
                        painter.rect_filled(
                            rect.expand(4.0),
                            3.0,
                            ui.visuals().selection.bg_fill.gamma_multiply(0.35),
                        );
                    }
                    painter.rect_filled(rect, 1.0, to_color32(paper));
                    let ppp = ui.ctx().pixels_per_point();
                    app.pdf.paint_page(
                        &painter,
                        &app.tab.doc,
                        page,
                        crate::pdf_view::OnScreen {
                            screen: rect,
                            clip: painter.clip_rect(),
                            zoom: scale,
                            ppp,
                            priority: 3,
                        },
                    );
                    paint_paper(
                        &painter,
                        page.background.template(),
                        (w, h),
                        rect,
                        ink_core::Rect::new(ink_core::Point::ZERO, ink_core::Point::new(w, h)),
                    );
                    let surface =
                        u64::try_from(page.id.0.as_u128() & u128::from(u64::MAX)).unwrap_or(1) | 1;
                    // Nur den sichtbaren Teil an die GPU geben: egui klemmt den Viewport an den
                    // Bildschirmrand, eine lange Miniatur würde sonst gestaucht.
                    {
                        let origin = rect.min;
                        app.images.paint_page(&painter, &app.tab.doc, page, |p| {
                            egui::pos2(origin.x + p.x * scale, origin.y + p.y * scale)
                        });
                    }
                    let visible = rect.intersect(painter.clip_rect());
                    if app.renderer_ok && visible.width() > 0.0 && visible.height() > 0.0 {
                        let chunks = app.page_chunks(i);
                        let frame = CanvasFrame {
                            surface,
                            frame_nr,
                            canvas_size: [visible.width(), visible.height()],
                            pages: vec![PageDraw {
                                chunks,
                                view: PageView {
                                    origin: [
                                        rect.min.x - visible.min.x,
                                        rect.min.y - visible.min.y,
                                    ],
                                    zoom: scale,
                                },
                            }],
                            wet: None,
                            prepared_at: None,
                        };
                        painter.add(frame.into_paint_callback(visible));
                    }
                    if let Some(page) = app.tab.doc.pages.get(i) {
                        let origin = rect.min;
                        crate::app::text::paint_page_text(&painter, page, scale, None, None, |p| {
                            egui::pos2(origin.x + p.x * scale, origin.y + p.y * scale)
                        });
                    }
                    let is_current = i == app.tab.current_page;
                    let stroke = if is_current || in_selection {
                        egui::Stroke::new(2.5, ui.visuals().selection.bg_fill)
                    } else {
                        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                    };
                    painter.rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Outside);
                    // Lesezeichen als Band oben rechts in seiner Farbe.
                    if let Some(page) = app.tab.doc.pages.get(i)
                        && !page.title.is_empty()
                    {
                        let c = page.bookmark_color.unwrap_or(pages::BOOKMARK_COLORS[0].1);
                        draw_ribbon(
                            &painter,
                            Pos2::new(rect.max.x - 30.0, rect.min.y),
                            to_color32(c),
                        );
                    }
                    // Lern-Markierungen als farbige Fähnchen am linken Rand.
                    if let Some(page) = app.tab.doc.pages.get(i) {
                        for (k, m) in page.marks.iter().enumerate() {
                            let y = rect.min.y + 6.0 + k as f32 * 12.0;
                            let flag = Rect::from_min_size(
                                Pos2::new(rect.min.x - 4.0, y),
                                Vec2::new(10.0, 8.0),
                            );
                            painter.rect_filled(flag, 2.0, to_color32(m.color()));
                        }
                    }
                    if in_selection {
                        let c = Pos2::new(rect.max.x - 10.0, rect.min.y + 10.0);
                        painter.circle_filled(c, 8.0, ui.visuals().selection.bg_fill);
                        let mark = egui::Stroke::new(2.0, ui.visuals().selection.stroke.color);
                        painter.line_segment(
                            [c + Vec2::new(-4.0, 0.0), c + Vec2::new(-1.0, 3.0)],
                            mark,
                        );
                        painter.line_segment(
                            [c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.0, -3.0)],
                            mark,
                        );
                    }
                    if dragged == Some(i) {
                        // Diese Seite ist gerade „in der Hand“.
                        painter.rect_filled(rect, 1.0, ui.visuals().panel_fill.gamma_multiply(0.6));
                    }
                    // Ablagemarke beim Umsortieren per Ziehen.
                    if resp.dnd_hover_payload::<usize>().is_some() {
                        let y = if drop_slot(i, rect, ui.ctx().pointer_latest_pos()) > i {
                            outer.max.y - 1.0
                        } else {
                            rect.min.y - 3.0
                        };
                        painter.line_segment(
                            [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
                            egui::Stroke::new(3.0, ui.visuals().selection.bg_fill),
                        );
                    }
                    let title = app
                        .tab
                        .doc
                        .pages
                        .get(i)
                        .map(|p| short_title(&p.title))
                        .unwrap_or_default();
                    let label = match (endless, title.is_empty()) {
                        (true, true) => format!("{} · endlos", i + 1),
                        (_, false) => format!("{} · {title}", i + 1),
                        (false, true) => format!("{}", i + 1),
                    };
                    painter.text(
                        Pos2::new(outer.center().x, rect.max.y + 11.0),
                        egui::Align2::CENTER_CENTER,
                        label,
                        egui::FontId::proportional(12.0),
                        ui.visuals().text_color(),
                    );
                }
                if !crate::press::swipe_scrolls(&resp, area) {
                    resp.dnd_set_drag_payload(i);
                }
                if crate::press::lifted(&resp) {
                    egui::Popup::close_all(ui.ctx());
                    egui::DragAndDrop::set_payload(ui.ctx(), i);
                }
                if let Some(from) = resp.dnd_release_payload::<usize>() {
                    let slot = drop_slot(i, rect, ui.ctx().pointer_latest_pos());
                    action = move_into_slot(*from, slot);
                } else if resp.clicked() {
                    let mods = ui.input(|inp| inp.modifiers);
                    action = Some(if mods.shift {
                        PageAction::Select {
                            index: i,
                            toggle: false,
                            range: true,
                        }
                    } else if mods.command || app.select_mode {
                        PageAction::Select {
                            index: i,
                            toggle: true,
                            range: false,
                        }
                    } else {
                        PageAction::Show(i)
                    });
                }
                crate::menu_ui::context_menu(&resp, |ui| {
                    if ui.button("Neue Seite davor").clicked() {
                        action = Some(PageAction::InsertAt(i));
                    }
                    if ui.button("Neue Seite danach").clicked() {
                        action = Some(PageAction::InsertAt(i + 1));
                    }
                    if ui.button("Duplizieren").clicked() {
                        action = Some(PageAction::Duplicate(i));
                    }
                    if ui.button("Kopieren").clicked() {
                        action = Some(PageAction::Copy(i));
                    }
                    if ui
                        .add_enabled(
                            !app.page_clipboard.is_empty(),
                            egui::Button::new("Kopierte Seiten danach einfügen"),
                        )
                        .clicked()
                    {
                        action = Some(PageAction::Paste(i + 1));
                    }
                    ui.separator();
                    let marks = app
                        .tab
                        .doc
                        .pages
                        .get(i)
                        .map(|p| p.marks.clone())
                        .unwrap_or_default();
                    for m in PageMark::ALL {
                        let mut on = marks.contains(&m);
                        if ui.checkbox(&mut on, m.label()).clicked() {
                            action = Some(PageAction::ToggleMark {
                                pages: vec![i],
                                mark: m,
                            });
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(i > 0, egui::Button::new("Nach oben"))
                        .clicked()
                    {
                        action = Some(PageAction::Move { from: i, to: i - 1 });
                    }
                    if ui
                        .add_enabled(i + 1 < n, egui::Button::new("Nach unten"))
                        .clicked()
                    {
                        action = Some(PageAction::Move { from: i, to: i + 1 });
                    }
                    ui.separator();
                    if ui
                        .add_enabled(n > 1, egui::Button::new("Löschen"))
                        .clicked()
                    {
                        action = Some(PageAction::Delete(i));
                    }
                });
            }
            // Ablegen unterhalb der letzten Seite.
            let (_, end) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
            if let Some(from) = end.dnd_release_payload::<usize>() {
                action = move_into_slot(*from, n);
            }
        });
    if let Some(a) = action {
        run(app, a);
    }
}

/// Lücke, in die eine gezogene Seite fällt: über der oberen Hälfte der Miniatur
/// vor Seite `i`, über der unteren dahinter.
fn drop_slot(i: usize, thumb: Rect, pointer: Option<Pos2>) -> usize {
    i + usize::from(pointer.is_some_and(|p| p.y > thumb.center().y))
}

/// Seite `from` in die Lücke vor Seite `slot` schieben; `None`, wenn sie dort schon liegt.
fn move_into_slot(from: usize, slot: usize) -> Option<PageAction> {
    let to = if from < slot { slot - 1 } else { slot };
    (to != from).then_some(PageAction::Move { from, to })
}

/// Seiten, auf die das Seiten-Menü wirkt: alle, die Auswahl oder die aktuelle Seite.
fn targets(app: &SchreibApp) -> Vec<usize> {
    if app.apply_to_all {
        return (0..app.tab.doc.pages.len()).collect();
    }
    let sel = app.selected_indices();
    if sel.is_empty() {
        vec![app.tab.current_page]
    } else {
        sel
    }
}

fn set_template(app: &mut SchreibApp, t: PaperTemplate) {
    let tx = pages::set_template(&app.tab.doc, &targets(app), &t);
    app.apply(tx, "Vorlage ändern");
}

/// Grenzen für das eigene Seitenformat in mm.
const CUSTOM_MM_MIN: f32 = 50.0;
const CUSTOM_MM_MAX: f32 = 2000.0;

fn set_size(app: &mut SchreibApp, size: PageSize) {
    let tx = pages::set_size(&app.tab.doc, &targets(app), size);
    app.apply(tx, "Format ändern");
}

fn spacing_choices(kind: PaperKind) -> &'static [f32] {
    match kind {
        PaperKind::Lined | PaperKind::Cornell => &[6.0, 7.0, 8.0, 9.0, 10.0],
        PaperKind::Grid | PaperKind::Dotted => &[4.0, 5.0, 6.0, 7.0, 8.0, 10.0],
        PaperKind::Music => &[1.5, 1.75, 2.0, 2.5, 3.0],
        PaperKind::Hexagonal => &[3.0, 4.0, 5.0, 6.0, 8.0, 10.0],
        PaperKind::Isometric => &[4.0, 5.0, 6.0, 8.0, 10.0],
        PaperKind::Logarithmic => &[3.0, 4.0, 5.0, 6.0],
        PaperKind::Blank | PaperKind::Millimeter | PaperKind::Smith => &[],
    }
}

/// Seitentitel für die Seitenleiste kürzen.
/// Lesezeichen-Band (oben offen, unten eingekerbt) ab `top_left`.
fn draw_ribbon(painter: &Painter, top_left: Pos2, color: egui::Color32) {
    let (w, h, notch) = (9.0, 14.0, 4.0);
    let at = |x: f32, y: f32| top_left + Vec2::new(x, y);
    painter.rect_filled(
        Rect::from_min_max(at(0.0, 0.0), at(w, h - notch)),
        0.0,
        color,
    );
    // Zwei Zipfel unten (jeweils konvex, die Kerbe bleibt frei).
    for tail in [
        vec![at(0.0, h - notch), at(w * 0.5, h - notch), at(0.0, h)],
        vec![at(w * 0.5, h - notch), at(w, h - notch), at(w, h)],
    ] {
        painter.add(egui::Shape::convex_polygon(tail, color, egui::Stroke::NONE));
    }
}

fn short_title(t: &str) -> String {
    const MAX: usize = 14;
    if t.chars().count() > MAX {
        let s: String = t.chars().take(MAX - 1).collect();
        format!("{s}…")
    } else {
        t.to_owned()
    }
}

/// Menü „Seite“: Vorlage, Abstand, Farben, Format (für die aktuelle oder alle
/// Seiten, jederzeit änderbar) und Seitenaktionen.
pub fn page_menu(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let cur = app
        .tab
        .current_page
        .min(app.tab.doc.pages.len().saturating_sub(1));
    let Some(page) = app.tab.doc.pages.get(cur) else {
        return;
    };
    let tpl = page.background.template().clone();
    let size = page.size;
    let page_title = page.title.clone();
    let bookmark_color = page.bookmark_color;
    let n = app.tab.doc.pages.len();
    let mut action: Option<PageAction> = None;
    let button = crate::theme::icon_button(ui, crate::theme::Icon::Page, false)
        .on_hover_text("Seite: Vorlage, Format, Farben");
    let shown = crate::menu_ui::popover(&button, 300.0, |ui| {
        let selected = app.tab.page_selection.len();
        if selected > 0 {
            ui.label(format!("Auswahl: {selected} Seite(n)"));
        } else {
            if !app.title_editing {
                app.title_buf.clone_from(&page_title);
            }
            ui.horizontal(|ui| {
                ui.label(format!("Seite {} von {n}", cur + 1));
                let r = ui.add(
                    crate::theme::text_field(&mut app.title_buf)
                        .id_salt("seitentitel")
                        .hint_text("Titel (Inhaltsverzeichnis)")
                        .desired_width(180.0),
                );
                app.title_editing = r.has_focus();
                if r.lost_focus() && app.title_buf.trim() != page_title {
                    action = Some(PageAction::SetTitle(cur, app.title_buf.clone()));
                }
            });
            // Farbe des Lesezeichens (nur mit Titel).
            if !page_title.is_empty() {
                ui.horizontal(|ui| {
                    ui.label("Lesezeichen");
                    let current = bookmark_color.unwrap_or(pages::BOOKMARK_COLORS[0].1);
                    for (name, c) in pages::BOOKMARK_COLORS {
                        if swatch(ui, c, c == current, 18.0)
                            .on_hover_text(name)
                            .clicked()
                        {
                            // Standardfarbe nicht eigens speichern.
                            let pick = (c != pages::BOOKMARK_COLORS[0].1).then_some(c);
                            action = Some(PageAction::SetBookmarkColor(cur, pick));
                        }
                    }
                });
            }
        }
        ui.checkbox(&mut app.apply_to_all, "Änderungen auf alle Seiten anwenden");
        ui.separator();
        ui.strong("Markieren");
        ui.horizontal_wrapped(|ui| {
            let sel = app.selected_indices();
            let pages = if sel.is_empty() { vec![cur] } else { sel };
            let marks = app
                .tab
                .doc
                .pages
                .get(cur)
                .map(|p| p.marks.clone())
                .unwrap_or_default();
            for m in PageMark::ALL {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot.center(), 5.0, to_color32(m.color()));
                if ui.selectable_label(marks.contains(&m), m.label()).clicked() {
                    action = Some(PageAction::ToggleMark {
                        pages: pages.clone(),
                        mark: m,
                    });
                }
            }
        });
        ui.separator();
        ui.strong("Vorlage");
        ui.horizontal_wrapped(|ui| {
            for kind in PaperKind::ALL {
                if ui
                    .selectable_label(tpl.kind == kind, kind.label())
                    .clicked()
                {
                    set_template(
                        app,
                        PaperTemplate {
                            kind,
                            spacing_mm: kind.default_spacing_mm(),
                            ..tpl.clone()
                        },
                    );
                }
            }
        });
        let choices = spacing_choices(tpl.kind);
        if !choices.is_empty() {
            ui.horizontal(|ui| {
                ui.label(if tpl.kind == PaperKind::Music {
                    "Linienabstand"
                } else if tpl.kind == PaperKind::Hexagonal {
                    "Kantenlänge"
                } else if tpl.kind == PaperKind::Logarithmic {
                    "Abstand (Dekade = 10×)"
                } else {
                    "Abstand"
                });
                for &mm in choices {
                    let sel = (tpl.spacing_mm - mm).abs() < 0.01;
                    if ui.selectable_label(sel, format!("{mm} mm")).clicked() {
                        set_template(
                            app,
                            PaperTemplate {
                                spacing_mm: mm,
                                ..tpl.clone()
                            },
                        );
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label("Papier");
            for (name, c) in PAPER_COLORS {
                if swatch(ui, c, tpl.paper_color == c, 18.0)
                    .on_hover_text(name)
                    .clicked()
                {
                    set_template(
                        app,
                        PaperTemplate {
                            paper_color: c,
                            ..tpl.clone()
                        },
                    );
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Linien");
            for (name, c) in LINE_COLORS {
                if swatch(ui, c, tpl.line_color == c, 18.0)
                    .on_hover_text(name)
                    .clicked()
                {
                    set_template(
                        app,
                        PaperTemplate {
                            line_color: c,
                            ..tpl.clone()
                        },
                    );
                }
            }
        });
        match app.paper_presets_ui(ui, &tpl) {
            Some(crate::app::PaperChange::Apply(t)) => set_template(app, t),
            Some(crate::app::PaperChange::Preview(t)) => {
                app.preview_background(&targets(app), &t);
            }
            None => {}
        }
        ui.collapsing("Eigene Farbe …", |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut app.color_edit_lines, false, "Papier");
                ui.selectable_value(&mut app.color_edit_lines, true, "Linien");
            });
            let lines = app.color_edit_lines;
            let current = if lines {
                tpl.line_color
            } else {
                tpl.paper_color
            };
            let mut picked = current;
            if crate::color_ui::color_picker(ui, &mut picked) {
                let t = if lines {
                    PaperTemplate {
                        line_color: picked,
                        ..tpl.clone()
                    }
                } else {
                    PaperTemplate {
                        paper_color: picked,
                        ..tpl.clone()
                    }
                };
                app.preview_background(&targets(app), &t);
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.strong("Format");
            ui.weak(size.describe());
        });
        let landscape = size.is_landscape();
        ui.horizontal(|ui| {
            for preset in PageSize::presets() {
                if ui
                    .selectable_label(size.matches_preset(preset), preset.label())
                    .clicked()
                {
                    set_size(app, preset.oriented(landscape));
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Ausrichtung");
            if ui.selectable_label(!landscape, "Hochformat").clicked() {
                set_size(app, size.oriented(false));
            }
            if ui.selectable_label(landscape, "Querformat").clicked() {
                set_size(app, size.oriented(true));
            }
        });
        ui.horizontal(|ui| {
            ui.label("Eigenes Maß");
            let [w, h] = &mut app.custom_size_mm;
            ui.add(
                crate::theme::number(w)
                    .range(CUSTOM_MM_MIN..=CUSTOM_MM_MAX)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            ui.label("×");
            ui.add(
                crate::theme::number(h)
                    .range(CUSTOM_MM_MIN..=CUSTOM_MM_MAX)
                    .speed(1.0)
                    .suffix(" mm"),
            );
            if ui.button("Übernehmen").clicked() {
                let [w, h] = app.custom_size_mm;
                set_size(
                    app,
                    PageSize::from_dimensions(
                        w.clamp(CUSTOM_MM_MIN, CUSTOM_MM_MAX) * ink_core::document::PT_PER_MM,
                        h.clamp(CUSTOM_MM_MIN, CUSTOM_MM_MAX) * ink_core::document::PT_PER_MM,
                    ),
                );
            }
        });
        ui.separator();
        if ui.button("Neue Seite danach").clicked() {
            action = Some(PageAction::InsertAt(cur + 1));
        }
        if ui.button("Seite duplizieren").clicked() {
            action = Some(PageAction::Duplicate(cur));
        }
        if ui
            .button("Seite kopieren")
            .on_hover_text("Zum Einfügen in ein anderes Dokument")
            .clicked()
        {
            action = Some(PageAction::Copy(cur));
        }
        let n_clip = app.page_clipboard.pages.len();
        if ui
            .add_enabled(
                n_clip > 0,
                egui::Button::new(if n_clip > 1 {
                    format!("{n_clip} kopierte Seiten einfügen")
                } else {
                    "Kopierte Seite einfügen".to_owned()
                }),
            )
            .clicked()
        {
            action = Some(PageAction::Paste(cur + 1));
        }
        if ui
            .add_enabled(n > 1, egui::Button::new("Seite löschen"))
            .clicked()
        {
            action = Some(PageAction::Delete(cur));
        }
        ui.separator();
        app.page_columns_row(ui);
    });
    // Menü während der Titeleingabe geschlossen: Titel trotzdem übernehmen.
    if shown.is_none() && app.title_editing {
        app.title_editing = false;
        if action.is_none() && app.title_buf.trim() != page_title {
            action = Some(PageAction::SetTitle(cur, app.title_buf.clone()));
        }
    }
    if let Some(a) = action {
        run(app, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endless_thumbnail_keeps_full_width() {
        let (w, h) = (595.0, 842.0);
        let short = thumb_scale(w, h, true);
        let long = thumb_scale(w, h * 6.0, true);
        assert_eq!(short, long);
        assert!((w * long - THUMB_WIDTH).abs() < 1e-3);
        // Normale Seiten im Hochformat werden weiterhin ganz eingepasst.
        let normal = thumb_scale(w, h * 6.0, false);
        assert!(h * 6.0 * normal <= THUMB_WIDTH * THUMB_MAX_ASPECT + 1e-3);
    }

    #[test]
    fn a_dragged_page_lands_in_the_marked_gap() {
        let thumb = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(100.0, 140.0));
        let slot = |y| drop_slot(2, thumb, Some(Pos2::new(50.0, y)));
        assert_eq!((slot(110.0), slot(230.0)), (2, 3));
        let to = |from, slot| match move_into_slot(from, slot) {
            Some(PageAction::Move { from: f, to }) if f == from => Some(to),
            _ => None,
        };
        // Nach unten rückt die Lücke um die entnommene Seite auf.
        assert_eq!(to(0, 2), Some(1));
        assert_eq!(to(0, 4), Some(3));
        assert_eq!(to(3, 1), Some(1));
        // Direkt vor und hinter sich selbst bleibt sie liegen.
        assert_eq!((to(2, 2), to(2, 3)), (None, None));
    }
}
