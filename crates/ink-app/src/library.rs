//! Bibliothek: Notizen und Ordner im Speicherordner.
//!
//! Die Bibliothek ist ein normaler Ordnerbaum auf der Festplatte; Ordner der
//! App sind echte Ordner. Versteckt (Name beginnt mit `.`) bleiben u. a.
//! `.schreibapp/backups` und `.schreibapp/papierkorb`.

use crate::app::SchreibApp;
use crate::app::take_back::TakeBack;
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Breite der Vorschaubilder in Pixeln.
pub(crate) const THUMB_PX: u32 = 240;
const TILE_W: f32 = 150.0;
const TILE_H: f32 = 210.0;
/// So viel höher sind die Kacheln eines Ordners, in dem ein Name zwei Zeilen braucht.
const SECOND_ROW: f32 = 14.0;
const REFRESH: Duration = Duration::from_secs(3);

/// Ordnername unter „Dokumente“, wenn kein Speicherordner gewählt ist.
pub(crate) const DEFAULT_FOLDER: &str = "Schreibapp-Notizen";

fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("de", "Schreibapp", "Schreibapp")
}

/// Standard-Speicherordner: `Dokumente\Schreibapp-Notizen`.
pub(crate) fn default_library_dir() -> Option<PathBuf> {
    directories::UserDirs::new()
        .and_then(|u| u.document_dir().map(Path::to_path_buf))
        .or_else(|| directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf()))
        .map(|d| d.join(DEFAULT_FOLDER))
}

/// Absturz-Journale (lokal, nicht im evtl. synchronisierten Speicherordner).
pub(crate) fn recovery_dir() -> Option<PathBuf> {
    project_dirs().map(|d| d.data_local_dir().join("recovery"))
}

/// Zwischengespeicherte Vorschaubilder.
pub(crate) fn thumb_cache_dir() -> Option<PathBuf> {
    project_dirs().map(|d| d.cache_dir().join("vorschau"))
}

pub(crate) fn app_dir(library: &Path) -> PathBuf {
    library.join(".schreibapp")
}

pub(crate) fn backup_dir(library: &Path) -> PathBuf {
    app_dir(library).join("backups")
}

/// Unbeschriebene Fassungen fremder PDFs, in die geschrieben wurde.
pub(crate) fn originals_dir(library: &Path) -> PathBuf {
    app_dir(library).join("originale")
}

pub(crate) fn trash_dir(library: &Path) -> PathBuf {
    app_dir(library).join("papierkorb")
}

/// Macht aus einer Eingabe einen gültigen Datei-/Ordnernamen (Windows-tauglich).
pub(crate) fn sanitize_name(name: &str) -> Option<String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '-'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim().to_owned();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        return None;
    }
    // Reservierte Gerätenamen unter Windows.
    let upper = cleaned.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && upper.as_bytes()[3].is_ascii_digit());
    if reserved {
        return Some(format!("{cleaned}-"));
    }
    Some(cleaned.chars().take(120).collect())
}

/// Freier Pfad `<dir>/<stem>.<ext>` bzw. `<stem> (2).<ext>` …; `ext` leer = Ordner.
pub(crate) fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let make = |s: &str| {
        if ext.is_empty() {
            dir.join(s)
        } else {
            dir.join(format!("{s}.{ext}"))
        }
    };
    let first = make(stem);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| make(&format!("{stem} ({n})")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Name einer neuen Notiz, z. B. „Notiz 15.12.2026 22-50“.
pub(crate) fn new_note_name() -> String {
    chrono::Local::now()
        .format("Notiz %d.%m.%Y %H-%M")
        .to_string()
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) modified: Option<SystemTime>,
}

fn is_note(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ink_format::EXTENSION))
}

/// Ordner zuerst, dann Notizen; jeweils nach Name. Versteckte Einträge fehlen.
pub(crate) fn list(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let path = e.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let is_dir = meta.is_dir();
        if !is_dir && !is_note(&path) {
            continue;
        }
        let name = if is_dir {
            file_name.to_owned()
        } else {
            path.file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or(file_name)
                .to_owned()
        };
        out.push(Entry {
            path,
            name,
            is_dir,
            modified: meta.modified().ok(),
        });
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// Sortiert die Einträge: Ordner zuerst (nach Name), dann Notizen nach `sort`
/// (Datum: neueste zuerst; ohne Datum ans Ende, dann nach Name).
pub(crate) fn sort_entries(
    entries: &mut [Entry],
    sort: crate::settings::LibrarySort,
    opened: &std::collections::BTreeMap<String, u64>,
) {
    use crate::settings::LibrarySort;
    use std::cmp::Reverse;
    let name = |e: &Entry| e.name.to_lowercase();
    entries.sort_by(|a, b| {
        b.is_dir.cmp(&a.is_dir).then_with(|| {
            if a.is_dir {
                return name(a).cmp(&name(b));
            }
            let key = |e: &Entry| -> Option<u64> {
                match sort {
                    LibrarySort::Name => None,
                    LibrarySort::Modified => e
                        .modified
                        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs()),
                    LibrarySort::Opened => {
                        opened.get(&e.path.to_string_lossy().into_owned()).copied()
                    }
                }
            };
            Reverse(key(a))
                .cmp(&Reverse(key(b)))
                .then_with(|| name(a).cmp(&name(b)))
        })
    });
}

/// Benennt eine Notiz oder einen Ordner um (gleicher Ordner).
pub(crate) fn rename(path: &Path, new_name: &str) -> std::io::Result<PathBuf> {
    let name = sanitize_name(new_name).ok_or_else(|| std::io::Error::other("Ungültiger Name"))?;
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Kein übergeordneter Ordner"))?;
    let ext = if path.is_dir() {
        ""
    } else {
        ink_format::EXTENSION
    };
    let target = if ext.is_empty() {
        dir.join(&name)
    } else {
        dir.join(format!("{name}.{ext}"))
    };
    if target == path {
        return Ok(target);
    }
    // Nur Groß-/Kleinschreibung geändert: unter Windows derselbe Pfad.
    let same_ignoring_case =
        target.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
    if target.exists() && !same_ignoring_case {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("„{name}“ gibt es hier schon"),
        ));
    }
    crate::filelock::relocate(path, || {
        std::fs::rename(path, &target).map(|()| target.clone())
    })
}

/// Verschiebt in einen anderen Ordner (bei Namensgleichheit mit „(2)“ usw.).
pub(crate) fn move_into(path: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    if path.is_dir() && dir.starts_with(path) {
        return Err(std::io::Error::other(
            "Ein Ordner kann nicht in sich selbst verschoben werden",
        ));
    }
    let (stem, ext) = if path.is_dir() {
        (
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Ordner"),
            "",
        )
    } else {
        (
            path.file_stem().and_then(|n| n.to_str()).unwrap_or("Notiz"),
            ink_format::EXTENSION,
        )
    };
    let target = unique_path(dir, stem, ext);
    crate::filelock::relocate(path, || {
        std::fs::rename(path, &target).map(|()| target.clone())
    })
}

/// Legt eine verschobene Notiz (oder einen Ordner) an ihren alten Platz `before`
/// zurück. Ist er inzwischen besetzt, bekommt sie daneben einen freien Namen.
pub(crate) fn put_back(now: &Path, before: &Path) -> std::io::Result<PathBuf> {
    if before.exists() {
        let dir = before
            .parent()
            .ok_or_else(|| std::io::Error::other("Der alte Ordner fehlt"))?;
        return move_into(now, dir);
    }
    crate::filelock::relocate(now, || {
        std::fs::rename(now, before).map(|()| before.to_path_buf())
    })
}

/// Legt Notiz oder Ordner in den Papierkorb der Bibliothek (nichts wird endgültig gelöscht).
pub(crate) fn move_to_trash(library: &Path, path: &Path) -> std::io::Result<PathBuf> {
    let trash = trash_dir(library);
    std::fs::create_dir_all(&trash)?;
    move_into(path, &trash)
}

/// Name eines Ordners relativ zur Bibliothek, für die Anzeige.
pub(crate) fn folder_label(library: &Path, dir: &Path) -> String {
    dir.strip_prefix(library)
        .ok()
        .filter(|r| !r.as_os_str().is_empty())
        .map_or_else(|| "Bibliothek".to_owned(), |r| r.display().to_string())
}

/// Alle sichtbaren Ordner der Bibliothek (für „Verschieben nach“).
pub(crate) fn all_folders(library: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = list(dir) else { return };
        for e in entries.into_iter().filter(|e| e.is_dir) {
            out.push(e.path.clone());
            walk(&e.path, out, depth + 1);
        }
    }
    let mut out = vec![library.to_path_buf()];
    walk(library, &mut out, 0);
    out
}

/// Cache-Datei des Vorschaubilds; ändert sich mit Pfad und Änderungszeit.
pub(crate) fn thumb_cache_file(path: &Path, modified: Option<SystemTime>) -> Option<PathBuf> {
    use sha2::Digest;
    let stamp = modified
        .and_then(|m| m.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let mut h = sha2::Sha256::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(stamp.to_le_bytes());
    let hex: String = h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    thumb_cache_dir().map(|d| d.join(format!("{hex}.png")))
}

enum Thumb {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

/// Laufender Dialog der Bibliothek.
enum Dialog {
    Rename {
        path: PathBuf,
        name: String,
    },
    NewFolder {
        name: String,
    },
    Tags {
        path: PathBuf,
        name: String,
    },
    /// Ältere Stände einer Notiz aus den automatischen Backups.
    Versions {
        path: PathBuf,
        list: Vec<PathBuf>,
    },
}

/// Backups einer Notiz, neueste zuerst.
pub(crate) fn versions_of(library: &Path, note: &Path) -> Vec<PathBuf> {
    let Some(stem) = note.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let dir = backup_dir(library).join(stem);
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| is_note(p))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// Zeitstempel aus „Name 2026-12-16 01-30-00.snote“ lesbar machen („16.12.2026 01:30:00“).
pub(crate) fn version_label(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let n = stem.len();
    let stamp = stem.get(n.saturating_sub(19)..).unwrap_or(stem);
    match chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H-%M-%S") {
        Ok(t) => t.format("%d.%m.%Y %H:%M:%S").to_string(),
        Err(_) => stem.to_owned(),
    }
}

/// Ordnerfarben zur Auswahl.
const FOLDER_COLORS: [(&str, Color32); 7] = [
    ("Gelb", Color32::from_rgb(0xF2, 0xC1, 0x4E)),
    ("Orange", Color32::from_rgb(0xF5, 0x8B, 0x3C)),
    ("Rot", Color32::from_rgb(0xE5, 0x57, 0x4F)),
    ("Violett", Color32::from_rgb(0x9B, 0x6B, 0xE8)),
    ("Blau", Color32::from_rgb(0x4A, 0x8B, 0xF0)),
    ("Grün", Color32::from_rgb(0x4C, 0xB0, 0x6B)),
    ("Grau", Color32::from_rgb(0x9A, 0xA3, 0xAE)),
];

/// Tags aus „Mathe, Klausur 2“ (Komma/Semikolon getrennt, ohne „#“, ohne Doppelte).
pub(crate) fn parse_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in text.split([',', ';']) {
        let t = t.trim().trim_start_matches('#').trim();
        if !t.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_owned());
        }
    }
    out
}

fn path_key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Zustand der Bibliotheksansicht.
#[derive(Default)]
pub(crate) struct LibraryView {
    entries: Vec<Entry>,
    listed: Option<(PathBuf, Instant)>,
    thumbs: HashMap<PathBuf, (Option<SystemTime>, Thumb)>,
    dialog: Option<Dialog>,
    error: Option<String>,
    /// Nur Einträge mit diesem Tag zeigen.
    tag_filter: Option<String>,
}

impl LibraryView {
    /// Inhalt beim nächsten Zeichnen neu einlesen.
    pub(crate) fn refresh(&mut self) {
        self.listed = None;
    }

    /// Ergebnis eines Vorschaubilds vom PDF-Dienst.
    pub(crate) fn thumbnail_ready(
        &mut self,
        ctx: &egui::Context,
        file: &Path,
        result: Result<ink_pdf::Thumbnail, String>,
    ) {
        let Some((_, slot)) = self.thumbs.get_mut(file) else {
            return;
        };
        *slot = match result {
            Ok(t) => {
                let size = [t.width as usize, t.height as usize];
                if t.rgba.len() == size[0] * size[1] * 4 {
                    let img = egui::ColorImage::from_rgba_unmultiplied(size, &t.rgba);
                    Thumb::Ready(ctx.load_texture(
                        format!("vorschau:{}", file.display()),
                        img,
                        egui::TextureOptions::LINEAR,
                    ))
                } else {
                    Thumb::Failed
                }
            }
            Err(e) => {
                tracing::warn!(?file, "Vorschaubild fehlgeschlagen: {e}");
                Thumb::Failed
            }
        };
    }

    fn ensure_listed(&mut self, dir: &Path) {
        let fresh = self
            .listed
            .as_ref()
            .is_some_and(|(d, t)| d == dir && t.elapsed() < REFRESH);
        if fresh {
            return;
        }
        if !dir.exists()
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            tracing::warn!(?dir, "Speicherordner konnte nicht angelegt werden: {e}");
        }
        match list(dir) {
            Ok(e) => {
                self.entries = e;
                self.error = None;
            }
            Err(e) => {
                self.entries.clear();
                self.error = Some(format!("Ordner nicht lesbar: {e}"));
            }
        }
        self.listed = Some((dir.to_path_buf(), Instant::now()));
    }
}

/// Aktion aus der Bibliothek, ausgeführt nach dem Zeichnen.
enum Action {
    Open(PathBuf),
    Enter(PathBuf),
    NewNote,
    NewFolder(String),
    Rename(PathBuf, String),
    Move(PathBuf, PathBuf),
    Trash(PathBuf),
    ChooseLibrary,
    /// Backup als neue Notiz neben das Original legen und öffnen.
    RestoreCopy {
        backup: PathBuf,
        note: PathBuf,
    },
}

/// Ordner vom Speicherordner bis zum gezeigten Ordner.
fn crumbs(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let mut crumbs = vec![root.to_path_buf()];
    if let Ok(rel) = dir.strip_prefix(root) {
        let mut acc = root.to_path_buf();
        for c in rel.components() {
            acc = acc.join(c);
            crumbs.push(acc.clone());
        }
    }
    crumbs
}

/// Ordnerpfad als Überschrift; ein Klick springt in den Ordner.
fn crumbs_ui(ui: &mut egui::Ui, crumbs: &[PathBuf], action: &mut Option<Action>) {
    for (i, c) in crumbs.iter().enumerate() {
        if i > 0 {
            ui.label(egui::RichText::new("›").size(22.0).weak());
        }
        let name = if i == 0 {
            "Alle Notizen".to_owned()
        } else {
            c.file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        };
        let last = i + 1 == crumbs.len();
        let text = egui::RichText::new(name).size(22.0);
        let text = if last { text.strong() } else { text.weak() };
        let label = egui::Label::new(text)
            .sense(Sense::click())
            .selectable(false);
        let resp = ui.add(label);
        if resp.clicked() && !last {
            *action = Some(Action::Enter(c.clone()));
        }
        // Auf den Pfad gezogen: Notiz in einen Ordner weiter oben verschieben.
        if let Some(moved) = drop_target(ui, &resp, resp.rect.expand(4.0), c) {
            *action = Some(moved);
        }
    }
}

/// Notiz oder Ordner, der gerade gezogen wird.
struct Dragged(PathBuf);

fn dragged_entry(ctx: &egui::Context) -> Option<std::sync::Arc<Dragged>> {
    egui::DragAndDrop::payload::<Dragged>(ctx)
}

/// Darf `entry` in den Ordner `dir`? Nicht dorthin, wo er schon liegt, und kein
/// Ordner in sich selbst.
fn may_drop(entry: &Path, dir: &Path) -> bool {
    entry.parent() != Some(dir) && !dir.starts_with(entry)
}

/// Ordner als Ablageziel: beim Darüberziehen umrandet, Loslassen verschiebt.
fn drop_target(ui: &egui::Ui, resp: &egui::Response, rect: Rect, dir: &Path) -> Option<Action> {
    if !ui.is_visible() {
        // Der Pfad wird erst unsichtbar gemessen. Dieser Durchgang darf den
        // Eintrag nicht schon entgegennehmen.
        return None;
    }
    let over = resp.dnd_hover_payload::<Dragged>()?;
    if !may_drop(&over.0, dir) {
        return None;
    }
    let accent = crate::theme::accent();
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, accent.gamma_multiply(0.12));
    let frame = egui::Stroke::new(2.0, accent);
    painter.rect_stroke(rect, 10.0, frame, egui::StrokeKind::Inside);
    let entry = resp.dnd_release_payload::<Dragged>()?;
    Some(Action::Move(entry.0.clone(), dir.to_path_buf()))
}

/// Name des gezogenen Eintrags neben dem Zeiger.
fn hand_label(ui: &egui::Ui, name: &str) {
    let Some(at) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("bibliothek-ziehen"));
    let painter = ui.ctx().layer_painter(layer);
    let text = tile_name(&painter, name, Color32::WHITE);
    let rect = Rect::from_min_size(
        at + Vec2::new(16.0, 12.0),
        text.size() + Vec2::new(20.0, 10.0),
    );
    painter.rect_filled(rect, 8.0, crate::theme::accent());
    painter.galley(rect.min + Vec2::new(10.0, 5.0), text, Color32::WHITE);
}

/// Knöpfe rechts in der Kopfzeile, von rechts nach links.
fn header_buttons(app: &mut SchreibApp, ui: &mut egui::Ui, action: &mut Option<Action>) {
    let primary = egui::Button::new(
        egui::RichText::new("+ Neue Notiz")
            .color(Color32::WHITE)
            .strong(),
    )
    .fill(crate::theme::accent());
    if ui.add(primary).clicked() {
        *action = Some(Action::NewNote);
    }
    if ui.button("Neuer Ordner").clicked() {
        app.library.dialog = Some(Dialog::NewFolder {
            name: "Neuer Ordner".into(),
        });
    }
    if ui
        .add_enabled(app.pdf.available(), egui::Button::new("PDF öffnen …"))
        .on_hover_text(
            "Die PDF an ihrem Ort bearbeiten; Speichern schreibt die Notizen in diese PDF",
        )
        .clicked()
    {
        app.open_pdf_dialog();
    }
    if ui
        .button("Öffnen …")
        .on_hover_text("Notiz oder PDF aus einem beliebigen Ordner öffnen")
        .clicked()
    {
        app.open_dialog();
    }
}

pub(crate) fn library_ui(app: &mut SchreibApp, ui: &mut egui::Ui) {
    let Some(root) = app.library_root() else {
        ui.label("Kein Speicherordner verfügbar. Bitte einen Ordner wählen.");
        if ui.button("Speicherordner wählen …").clicked() {
            choose_library(app);
        }
        return;
    };
    let dir = app.library_folder(&root);
    app.library.ensure_listed(&dir);
    let mut action = None;

    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(24, 18))
        .show(ui, |ui| {
            // Kopfzeile: Ordnerpfad als Überschrift, rechts die Aktionen.
            let crumbs = crumbs(&root, &dir);
            let gap = ui.spacing().item_spacing.x;
            let needed = crate::toolbar::width_of(ui, "bibliothek-pfad", |ui| {
                ui.horizontal(|ui| crumbs_ui(ui, &crumbs, &mut None));
            }) + crate::toolbar::width_of(ui, "bibliothek-aktionen", |ui| {
                ui.horizontal(|ui| header_buttons(app, ui, &mut None));
            }) + gap;
            let right = egui::Layout::right_to_left(egui::Align::Center);
            if needed <= ui.available_width() {
                ui.horizontal(|ui| {
                    crumbs_ui(ui, &crumbs, &mut action);
                    ui.with_layout(right, |ui| header_buttons(app, ui, &mut action));
                });
            } else {
                // Zu schmal für beides: Der Pfad bekommt eine eigene Zeile.
                ui.horizontal_wrapped(|ui| crumbs_ui(ui, &crumbs, &mut action));
                ui.horizontal(|ui| {
                    ui.with_layout(right.with_main_wrap(true), |ui| {
                        header_buttons(app, ui, &mut action);
                    });
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.weak(format!("Gespeichert in {}", root.display()));
                if ui.link("ändern").clicked() {
                    action = Some(Action::ChooseLibrary);
                }
                ui.weak("·");
                if ui
                    .checkbox(&mut app.settings.backups, egui::RichText::new("Backups").weak())
                    .on_hover_text(format!(
                        "Beim Speichern alle {} min eine Kopie in {} (die letzten {})",
                        crate::storage::BACKUP_INTERVAL.as_secs() / 60,
                        backup_dir(&root).display(),
                        crate::storage::BACKUPS_KEEP
                    ))
                    .changed()
                {
                    app.settings_changed();
                }
                ui.weak("·");
                if ui
                    .link("Als ZIP sichern …")
                    .on_hover_text(
                        "Den ganzen Notizordner (mit Unterordnern, Stickern und Papierkorb, \
                         ohne automatische Backups) als ZIP-Datei sichern",
                    )
                    .clicked()
                {
                    app.backup_library_zip();
                }
                ui.weak("·");
                let before = app.settings.library_sort;
                egui::ComboBox::from_id_salt("bibliothek-sortierung")
                    .selected_text(format!("Sortieren: {}", before.label()))
                    .show_ui(ui, |ui| {
                        for s in crate::settings::LibrarySort::ALL {
                            ui.selectable_value(&mut app.settings.library_sort, s, s.label());
                        }
                    });
                if app.settings.library_sort != before {
                    app.settings_changed();
                }
                let tags = app.settings.all_tags();
                if !tags.is_empty() || app.library.tag_filter.is_some() {
                    ui.weak("·");
                    let shown = app
                        .library
                        .tag_filter
                        .as_ref()
                        .map_or_else(|| "Alle Tags".to_owned(), |t| format!("#{t}"));
                    egui::ComboBox::from_id_salt("bibliothek-tags")
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut app.library.tag_filter, None, "Alle Tags");
                            for t in tags {
                                let label = format!("#{t}");
                                ui.selectable_value(&mut app.library.tag_filter, Some(t), label);
                            }
                        });
                }
            });
            if dir == root {
                let recent = recent_files(app, 8);
                if !recent.is_empty() {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.weak("Zuletzt geöffnet:");
                        for p in recent {
                            let name = p.file_name().map_or_else(String::new, |n| {
                                n.to_string_lossy().into_owned()
                            });
                            let outside = !p.starts_with(&root);
                            let label = if outside {
                                let folder = p
                                    .parent()
                                    .and_then(Path::file_name)
                                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                                format!("{name}  ·  {folder}")
                            } else {
                                name
                            };
                            let entry = ui
                                .add(egui::Button::new(label).truncate())
                                .on_hover_text(p.display().to_string());
                            crate::menu_ui::context_menu(&entry, |ui| {
                                if ui
                                    .button("Aus dieser Liste entfernen")
                                    .on_hover_text("Die Datei selbst bleibt, wo sie ist")
                                    .clicked()
                                {
                                    app.settings.opened_at.retain(|k, _| Path::new(k) != p);
                                    app.settings_changed();
                                    ui.close();
                                }
                            });
                            if entry.clicked() {
                                action = Some(Action::Open(p));
                            }
                        }
                    });
                }
            }
            ui.add_space(10.0);
            if let Some(e) = &app.library.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }

            let mut entries = app.library.entries.clone();
            if let Some(tag) = &app.library.tag_filter {
                entries.retain(|e| {
                    app.settings
                        .tags
                        .get(&path_key(&e.path))
                        .is_some_and(|ts| ts.iter().any(|t| t.eq_ignore_ascii_case(tag)))
                });
            }
            sort_entries(&mut entries, app.settings.library_sort, &app.settings.opened_at);
            crate::library_pins::pinned_first(&mut entries, &app.settings.pinned);
            if entries.is_empty() {
                ui.add_space(20.0);
                ui.label("Hier ist noch nichts. „+ Neue Notiz“ legt eine an, oder zieh eine PDF ins Fenster.");
            }
            let folders = all_folders(&root);
            let salt = "bibliothek-kacheln";
            let area = crate::press::scroll_area_id(ui, salt);
            egui::ScrollArea::vertical()
                .id_salt(salt)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if dragged_entry(ui.ctx()).is_some() {
                        crate::press::scroll_at_edges(ui);
                    }
                    let color = ui.visuals().text_color();
                    let names: Vec<_> = entries
                        .iter()
                        .map(|e| tile_name(ui.painter(), &e.name, color))
                        .collect();
                    let height = tile_height(names.iter().map(|g| g.rows.len()).max());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(14.0);
                        for (e, name) in entries.iter().zip(names) {
                            if let Some(a) = tile(app, ui, e, name, (height, area), &folders) {
                                action = Some(a);
                            }
                        }
                    });
                });
        });

    dialogs(app, ui.ctx(), &dir, &mut action);

    if let Some(a) = action {
        perform(app, &root, &dir, a);
    }
}

/// Name unter einer Kachel: höchstens zwei Zeilen, der Rest wird mit „…“ gekürzt.
fn tile_name(painter: &egui::Painter, name: &str, color: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(
        name.to_owned(),
        egui::FontId::proportional(13.0),
        color,
        TILE_W - 12.0,
    );
    job.wrap.max_rows = 2;
    painter.layout_job(job)
}

/// Kachelhöhe eines Ordners aus der größten Zeilenzahl seiner Namen, damit kein
/// Name auf dem Datum liegt.
fn tile_height(rows: Option<usize>) -> f32 {
    if rows.unwrap_or(1) > 1 {
        TILE_H + SECOND_ROW
    } else {
        TILE_H
    }
}

fn tile(
    app: &mut SchreibApp,
    ui: &mut egui::Ui,
    e: &Entry,
    name: std::sync::Arc<egui::Galley>,
    (height, area): (f32, egui::Id),
    folders: &[PathBuf],
) -> Option<Action> {
    let size = Vec2::new(TILE_W, height);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let mut action = None;
    // Ziehen auf einen Ordner verschiebt; Finger und Stift halten dafür erst kurz.
    let mut picked_up = !crate::press::swipe_scrolls(&resp, area) && resp.drag_started();
    if crate::press::lifted(&resp) {
        egui::Popup::close_all(ui.ctx());
        picked_up = true;
    }
    if picked_up {
        egui::DragAndDrop::set_payload(ui.ctx(), Dragged(e.path.clone()));
    }
    if e.is_dir {
        action = drop_target(ui, &resp, rect.expand(2.0), &e.path);
    }
    let in_hand = dragged_entry(ui.ctx()).is_some_and(|d| d.0 == e.path);
    if name.elided {
        resp = resp.on_hover_text(&e.name);
    }
    let visuals = ui.visuals().clone();
    let painter = ui.painter_at(rect.expand(2.0));
    if resp.hovered() {
        painter.rect_filled(rect.expand(2.0), 10.0, Color32::from_black_alpha(10));
    }
    let img_rect = Rect::from_min_size(
        rect.min + Vec2::new(6.0, 6.0),
        Vec2::new(TILE_W - 12.0, TILE_H - 52.0),
    );
    let key = path_key(&e.path);
    if e.is_dir {
        let color = app
            .settings
            .folder_colors
            .get(&key)
            .map_or(FOLDER_COLORS[0].1, |c| Color32::from_rgb(c.r, c.g, c.b));
        draw_folder(&painter, img_rect, &visuals, color);
    } else {
        let tex = thumbnail(app, ui.ctx(), e);
        draw_note(&painter, img_rect, tex.as_ref());
    }
    // Tags als kleines Etikett unten im Bild.
    if let Some(tags) = app.settings.tags.get(&key).filter(|t| !t.is_empty()) {
        let text = tags
            .iter()
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        let galley = painter.layout(
            text,
            egui::FontId::proportional(11.0),
            Color32::WHITE,
            img_rect.width() - 12.0,
        );
        let size = galley.size() + Vec2::new(10.0, 4.0);
        let chip = Rect::from_min_size(
            Pos2::new(img_rect.min.x + 4.0, img_rect.max.y - size.y - 2.0),
            size,
        );
        painter.rect_filled(chip, 8.0, crate::theme::accent().gamma_multiply(0.9));
        painter.galley(chip.min + Vec2::new(5.0, 2.0), galley, Color32::WHITE);
    }
    if crate::library_pins::is_pinned(&app.settings.pinned, &e.path) {
        crate::library_pins::draw_pin(&painter, img_rect.right_top(), crate::theme::accent());
    }
    let text_pos = rect.left_top() + Vec2::new(6.0, TILE_H - 42.0);
    painter.galley(text_pos, name, visuals.text_color());
    if let Some(m) = e.modified {
        let when: chrono::DateTime<chrono::Local> = m.into();
        painter.text(
            rect.left_bottom() + Vec2::new(6.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            when.format("%d.%m.%Y %H:%M").to_string(),
            egui::FontId::proportional(11.0),
            visuals.weak_text_color(),
        );
    }

    if in_hand {
        painter.rect_filled(
            rect.expand(2.0),
            10.0,
            visuals.panel_fill.gamma_multiply(0.6),
        );
        hand_label(ui, &e.name);
    }

    if resp.clicked() {
        action = Some(if e.is_dir {
            Action::Enter(e.path.clone())
        } else {
            Action::Open(e.path.clone())
        });
    }
    crate::menu_ui::context_menu(&resp, |ui| {
        if e.is_dir {
            ui.label(egui::RichText::new("Farbe").small().weak());
            ui.horizontal(|ui| {
                for (name, c) in FOLDER_COLORS {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                    ui.painter().circle_filled(r.center(), 9.0, c);
                    if resp.on_hover_text(name).clicked() {
                        let [cr, cg, cb, _] = c.to_array();
                        app.settings
                            .folder_colors
                            .insert(key.clone(), ink_core::Rgba::rgb(cr, cg, cb));
                        app.settings_changed();
                        ui.close();
                    }
                }
            });
            ui.separator();
        }
        let pinned = crate::library_pins::is_pinned(&app.settings.pinned, &e.path);
        if ui
            .button(if pinned { "Lösen" } else { "Anheften" })
            .on_hover_text("Angeheftete Einträge stehen ganz oben")
            .clicked()
        {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            crate::library_pins::toggle(&mut app.settings.pinned, &e.path, now);
            app.settings_changed();
            ui.close();
        }
        if !e.is_dir && ui.button("Ältere Versionen …").clicked() {
            let root = folders.first().cloned().unwrap_or_default();
            app.library.dialog = Some(Dialog::Versions {
                path: e.path.clone(),
                list: versions_of(&root, &e.path),
            });
            ui.close();
        }
        if ui.button("Tags …").clicked() {
            let current = app.settings.tags.get(&key).cloned().unwrap_or_default();
            app.library.dialog = Some(Dialog::Tags {
                path: e.path.clone(),
                name: current.join(", "),
            });
            ui.close();
        }
        if ui.button("Umbenennen …").clicked() {
            app.library.dialog = Some(Dialog::Rename {
                path: e.path.clone(),
                name: e.name.clone(),
            });
            ui.close();
        }
        crate::menu_ui::menu_button(ui, "Verschieben nach", |ui| {
            let root = folders.first().cloned().unwrap_or_default();
            let here = e.path.parent().map(Path::to_path_buf);
            for f in folders {
                let invalid = Some(f) == here.as_ref() || (e.is_dir && f.starts_with(&e.path));
                if ui
                    .add_enabled(!invalid, egui::Button::new(folder_label(&root, f)))
                    .clicked()
                {
                    action = Some(Action::Move(e.path.clone(), f.clone()));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button("In den Papierkorb").clicked() {
            action = Some(Action::Trash(e.path.clone()));
            ui.close();
        }
    });
    action
}

fn thumbnail(app: &mut SchreibApp, ctx: &egui::Context, e: &Entry) -> Option<egui::TextureHandle> {
    let entry = app.library.thumbs.get(&e.path);
    let stale = entry.is_none_or(|(m, _)| *m != e.modified);
    if stale {
        let requested = app.pdf.request_thumbnail(
            e.path.clone(),
            thumb_cache_file(&e.path, e.modified),
            THUMB_PX,
        );
        let state = if requested {
            Thumb::Loading
        } else {
            Thumb::Failed
        };
        // Bisheriges Bild bis zum neuen weiter anzeigen.
        let keep = match app.library.thumbs.remove(&e.path) {
            Some((_, Thumb::Ready(t))) if requested => Some(t),
            _ => None,
        };
        app.library.thumbs.insert(
            e.path.clone(),
            (e.modified, keep.map_or(state, Thumb::Ready)),
        );
        ctx.request_repaint_after(Duration::from_millis(200));
    }
    match app.library.thumbs.get(&e.path) {
        Some((_, Thumb::Ready(t))) => Some(t.clone()),
        _ => None,
    }
}

fn draw_folder(painter: &egui::Painter, r: Rect, v: &egui::Visuals, color: Color32) {
    let body = Rect::from_min_max(r.min + Vec2::new(4.0, 30.0), r.max - Vec2::new(4.0, 20.0));
    let tab = Rect::from_min_size(
        body.min - Vec2::new(0.0, 12.0),
        Vec2::new(body.width() * 0.4, 16.0),
    );
    painter.rect_filled(tab, 4.0, color.gamma_multiply(0.85));
    painter.rect_filled(body, 6.0, color);
    painter.rect_stroke(
        body,
        6.0,
        egui::Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );
}

fn draw_note(painter: &egui::Painter, r: Rect, tex: Option<&egui::TextureHandle>) {
    let (rect, uv) = match tex {
        Some(t) => {
            let [w, h] = t.resolution_vec2().into();
            let scale = (r.width() / w).min(r.height() / h);
            let size = Vec2::new(w, h) * scale;
            (
                Rect::from_center_size(r.center_top() + Vec2::new(0.0, size.y * 0.5), size),
                Some(t.id()),
            )
        }
        None => {
            let size = Vec2::new(r.height() / 1.414, r.height());
            (Rect::from_center_size(r.center(), size.min(r.size())), None)
        }
    };
    painter.rect_filled(
        rect.translate(Vec2::new(2.0, 3.0)),
        2.0,
        Color32::from_black_alpha(50),
    );
    painter.rect_filled(rect, 2.0, Color32::WHITE);
    if let Some(id) = uv {
        painter.image(
            id,
            rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        // Platzhalter: angedeutete Linien.
        for i in 1..8 {
            let y = rect.top() + rect.height() * i as f32 / 8.0;
            painter.line_segment(
                [
                    egui::pos2(rect.left() + 8.0, y),
                    egui::pos2(rect.right() - 8.0, y),
                ],
                egui::Stroke::new(1.0, Color32::from_gray(225)),
            );
        }
    }
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0, Color32::from_gray(170)),
        egui::StrokeKind::Outside,
    );
}

/// Ganzen Text eines Eingabefelds markieren.
fn select_all(ctx: &egui::Context, field: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    let end = CCursor::new(text.chars().count());
    state
        .cursor
        .set_char_range(Some(CCursorRange::two(CCursor::new(0), end)));
    state.store(ctx, field);
}

fn dialogs(app: &mut SchreibApp, ctx: &egui::Context, _dir: &Path, action: &mut Option<Action>) {
    if let Some(Dialog::Versions { path, list }) = &app.library.dialog {
        let mut close = false;
        egui::Modal::new(egui::Id::unique("bibliothek-versionen")).show(ctx, |ui| {
            ui.set_width(420.0);
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Notiz");
            ui.heading(format!("Versionen von „{name}“"));
            ui.weak("Aus den automatischen Backups. „Als Kopie öffnen“ legt den Stand als neue Notiz daneben – das Original bleibt unverändert.");
            ui.add_space(6.0);
            if list.is_empty() {
                ui.label(format!(
                    "Noch keine Backups. Sie entstehen beim Speichern höchstens alle {} min, \
                     solange „Backups“ in der Bibliothek an ist.",
                    crate::storage::BACKUP_INTERVAL.as_secs() / 60
                ));
            }
            crate::menu_ui::scroll_up_to(320.0)
                .show(ui, |ui| {
                    for b in list {
                        ui.horizontal(|ui| {
                            ui.label(version_label(b));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Als Kopie öffnen").clicked() {
                                        *action = Some(Action::RestoreCopy {
                                            backup: b.clone(),
                                            note: path.clone(),
                                        });
                                        close = true;
                                    }
                                },
                            );
                        });
                    }
                });
            ui.add_space(8.0);
            if ui.button("Schließen").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
        if close {
            app.library.dialog = None;
        }
        return;
    }
    let Some(dialog) = &mut app.library.dialog else {
        return;
    };
    let mut close = false;
    let mut result = None;
    egui::Modal::new(egui::Id::unique("bibliothek-dialog")).show(ctx, |ui| {
        let is_tags = matches!(dialog, Dialog::Tags { .. });
        let (title, name) = match dialog {
            Dialog::Rename { name, .. } => ("Umbenennen", name),
            Dialog::NewFolder { name } => ("Neuer Ordner", name),
            Dialog::Tags { name, .. } => ("Tags", name),
            Dialog::Versions { .. } => return,
        };
        ui.heading(title);
        let edit = ui.add(crate::theme::text_field(name));
        if !edit.has_focus() && !edit.lost_focus() {
            edit.request_focus();
            // Vorgeschlagenen Namen markieren, damit Tippen ihn ersetzt.
            if !is_tags {
                select_all(ui.ctx(), edit.id, name);
            }
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if is_tags {
            ui.weak("Mehrere Tags mit Komma trennen, z. B. „Mathe, Klausur“. Leer = keine Tags.");
        }
        let valid = is_tags || sanitize_name(name).is_some();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(valid, egui::Button::new("OK")).clicked() || (enter && valid) {
                result = Some(name.clone());
            }
            if ui.button("Abbrechen").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
    });
    if let Some(name) = result {
        match app.library.dialog.take() {
            Some(Dialog::Rename { path, .. }) => *action = Some(Action::Rename(path, name)),
            Some(Dialog::Tags { path, .. }) => {
                let tags = parse_tags(&name);
                if tags.is_empty() {
                    app.settings.tags.remove(&path_key(&path));
                } else {
                    app.settings.tags.insert(path_key(&path), tags);
                }
                app.settings_changed();
            }
            _ => *action = Some(Action::NewFolder(name)),
        }
    } else if close {
        app.library.dialog = None;
    }
}

/// Zuletzt geöffnete, noch vorhandene Dateien (auch außerhalb des
/// Speicherordners, z. B. PDFs aus dem Uni-Ordner), neueste zuerst.
fn recent_files(app: &SchreibApp, n: usize) -> Vec<PathBuf> {
    let mut v: Vec<(&String, &u64)> = app.settings.opened_at.iter().collect();
    v.sort_by_key(|(_, t)| std::cmp::Reverse(**t));
    v.into_iter()
        .map(|(k, _)| PathBuf::from(k))
        .filter(|p| !app.is_draft_path(p) && p.is_file())
        .take(n)
        .collect()
}

fn choose_library(app: &mut SchreibApp) {
    let mut dialog = rfd::FileDialog::new();
    if let Some(root) = app.library_root() {
        dialog = dialog.set_directory(root);
    }
    if let Some(dir) = dialog.pick_folder() {
        app.settings.library_dir = Some(dir);
        app.settings.library_folder = None;
        app.settings_changed();
        app.library.refresh();
        app.set_status(
            "Speicherordner geändert. Vorhandene Notizen bleiben, wo sie sind.",
            false,
        );
    }
}

fn perform(app: &mut SchreibApp, root: &Path, dir: &Path, a: Action) {
    let result: std::io::Result<()> = match a {
        Action::Open(path) => {
            app.open_file(&path);
            Ok(())
        }
        Action::RestoreCopy { backup, note } => {
            let dir = note
                .parent()
                .map_or_else(|| root.to_path_buf(), Path::to_path_buf);
            let stem = note.file_stem().and_then(|s| s.to_str()).unwrap_or("Notiz");
            let when = version_label(&backup).replace(':', ".");
            let target = unique_path(
                &dir,
                &format!("{stem} (Stand {when})"),
                ink_format::EXTENSION,
            );
            std::fs::copy(&backup, &target).map(|_| {
                app.library.refresh();
                app.open_file(&target);
            })
        }
        Action::Enter(path) => {
            app.settings.library_folder = (path != root).then_some(path);
            app.settings_changed();
            app.library.refresh();
            Ok(())
        }
        Action::NewNote => {
            app.new_note(dir);
            Ok(())
        }
        Action::NewFolder(name) => match sanitize_name(&name) {
            Some(n) => std::fs::create_dir(unique_path(dir, &n, "")),
            None => Err(std::io::Error::other("Ungültiger Name")),
        },
        Action::Rename(path, name) => {
            app.settle_openings();
            app.settle_saves();
            rename(&path, &name).map(|new| app.path_moved(&path, &new))
        }
        Action::Move(path, to) => {
            app.settle_openings();
            app.settle_saves();
            move_into(&path, &to).map(|new| {
                app.path_moved(&path, &new);
                let name = |p: &Path| {
                    let n = if p.is_dir() {
                        p.file_name()
                    } else {
                        p.file_stem()
                    };
                    n.map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                };
                let target = if to == root {
                    "Alle Notizen".to_owned()
                } else {
                    name(&to)
                };
                let msg = format!("„{}“ nach „{target}“ verschoben", name(&new));
                let what = TakeBack::File {
                    now: new,
                    before: path.clone(),
                };
                app.set_status_with(msg, what);
            })
        }
        Action::Trash(path) => {
            app.settle_openings();
            app.close_tabs_under(&path);
            app.settle_saves();
            move_to_trash(root, &path).map(|now| {
                let msg = format!(
                    "In den Papierkorb gelegt (wiederherstellbar in {})",
                    trash_dir(root).display()
                );
                let before = path.clone();
                app.set_status_with(msg, TakeBack::File { now, before });
            })
        }
        Action::ChooseLibrary => {
            choose_library(app);
            Ok(())
        }
    };
    if let Err(e) = result {
        app.set_status(format!("Bibliothek: {e}"), true);
    }
    app.library.refresh();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lange Namen dürfen nicht bis auf das Datum darunter laufen.
    #[test]
    fn tile_names_never_reach_the_date() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        for name in [
            "Mathe",
            "Vorlesung Thermodynamik Kapitel 1",
            "Höhere Mathematik 2 – Übungsblatt 07 Lineare Abbildungen und Eigenwerte",
            "Hoehere_Mathematik_2_Uebungsblatt_07_Lineare_Abbildungen_und_Eigenwerte",
        ] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let galley = tile_name(ui.painter(), name, Color32::BLACK);
                let height = tile_height(Some(galley.rows.len()));
                // Der Name beginnt 42 über der Unterkante, das Datum ist 11 hoch.
                let room = 42.0 + (height - TILE_H) - 4.0 - 11.0;
                assert!(galley.size().y <= room, "{name}: {}", galley.size().y);
                assert!(galley.size().x <= TILE_W - 12.0, "{name}");
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn names_are_sanitized() {
        assert_eq!(
            sanitize_name("  Mathe: Übung 3? "),
            Some("Mathe- Übung 3-".into())
        );
        assert_eq!(sanitize_name("a/b\\c"), Some("a-b-c".into()));
        assert_eq!(sanitize_name("   "), None);
        assert_eq!(sanitize_name(".versteckt"), None);
        assert_eq!(sanitize_name("Ende..."), Some("Ende".into()));
        assert_eq!(sanitize_name("con"), Some("con-".into()));
        assert_eq!(sanitize_name("COM1"), Some("COM1-".into()));
        assert_eq!(sanitize_name("Comic"), Some("Comic".into()));
    }

    #[test]
    fn dropping_is_only_offered_where_it_changes_something() {
        let p = Path::new;
        assert!(may_drop(p("/n/a.snote"), p("/n/Mathe")));
        assert!(may_drop(p("/n/Mathe/a.snote"), p("/n")));
        // Liegt schon dort, Ordner auf sich selbst oder in seinen Unterordner.
        assert!(!may_drop(p("/n/a.snote"), p("/n")));
        assert!(!may_drop(p("/n/Mathe"), p("/n/Mathe")));
        assert!(!may_drop(p("/n/Mathe"), p("/n/Mathe/Alt")));
    }

    #[test]
    fn a_note_dropped_on_the_path_moves_although_the_path_is_measured_first() {
        let crumbs = [PathBuf::from("/n"), PathBuf::from("/n/Mathe")];
        let note = PathBuf::from("/n/Mathe/A.snote");
        let ctx = egui::Context::default();
        let at = egui::pos2(30.0, 15.0);
        let mut moved = None;
        for n in 0..4 {
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let input = egui::RawInput {
                events: match n {
                    1 => vec![egui::Event::PointerMoved(at), press(true)],
                    3 => vec![press(false)],
                    _ => Vec::new(),
                },
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                if n == 2 {
                    egui::DragAndDrop::set_payload(ui.ctx(), Dragged(note.clone()));
                }
                crate::toolbar::width_of(ui, "pfad", |ui| {
                    ui.horizontal(|ui| crumbs_ui(ui, &crumbs, &mut None));
                });
                ui.horizontal(|ui| crumbs_ui(ui, &crumbs, &mut moved));
            });
            out.textures_delta.clear();
        }
        let ok =
            matches!(&moved, Some(Action::Move(from, to)) if *from == note && *to == crumbs[0]);
        assert!(ok, "nicht verschoben");
    }

    #[test]
    fn a_moved_note_goes_back_to_its_old_place() {
        let tmp = tempfile::tempdir().unwrap();
        let before = tmp.path().join("a.snote");
        std::fs::write(&before, b"x").unwrap();
        let now = move_to_trash(tmp.path(), &before).unwrap();
        assert_eq!(put_back(&now, &before).unwrap(), before);
        // Ist der Platz inzwischen besetzt, wird nichts überschrieben.
        let now = move_to_trash(tmp.path(), &before).unwrap();
        std::fs::write(&before, b"neu").unwrap();
        let back = put_back(&now, &before).unwrap();
        assert_ne!(back, before);
        assert_eq!(std::fs::read(&before).unwrap(), b"neu");
        assert_eq!(std::fs::read(&back).unwrap(), b"x");
    }

    #[test]
    fn listing_renaming_moving_and_trash() {
        let tmp = tempfile::tempdir().unwrap();
        let lib = tmp.path();
        std::fs::create_dir(lib.join("Schule")).unwrap();
        std::fs::create_dir_all(lib.join(".schreibapp")).unwrap();
        std::fs::write(lib.join("b.snote"), b"x").unwrap();
        std::fs::write(lib.join("A.snote"), b"x").unwrap();
        std::fs::write(lib.join("notizen.txt"), b"x").unwrap();
        let names: Vec<String> = list(lib).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, vec!["Schule", "A", "b"]);

        let p = unique_path(lib, "A", "snote");
        assert_eq!(p, lib.join("A (2).snote"));

        let renamed = rename(&lib.join("b.snote"), "Bio: Zelle").unwrap();
        assert_eq!(renamed, lib.join("Bio- Zelle.snote"));
        assert!(rename(&renamed, "A").is_err(), "Ziel existiert");

        let moved = move_into(&renamed, &lib.join("Schule")).unwrap();
        assert_eq!(moved, lib.join("Schule").join("Bio- Zelle.snote"));
        assert!(move_into(&lib.join("Schule"), &lib.join("Schule")).is_err());

        let trashed = move_to_trash(lib, &lib.join("A.snote")).unwrap();
        assert!(trashed.starts_with(trash_dir(lib)));
        assert!(!lib.join("A.snote").exists());
        // Gleicher Name nochmal in den Papierkorb → „(2)“.
        std::fs::write(lib.join("A.snote"), b"y").unwrap();
        let again = move_to_trash(lib, &lib.join("A.snote")).unwrap();
        assert_eq!(again, trash_dir(lib).join("A (2).snote"));

        let folders = all_folders(lib);
        assert_eq!(folders, vec![lib.to_path_buf(), lib.join("Schule")]);
        assert_eq!(folder_label(lib, &lib.join("Schule")), "Schule");
        assert_eq!(folder_label(lib, lib), "Bibliothek");
    }

    #[test]
    fn thumb_cache_name_changes_with_mtime() {
        let p = Path::new("/x/y.snote");
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(10);
        let t1 = SystemTime::UNIX_EPOCH + Duration::from_secs(11);
        if let (Some(a), Some(b)) = (thumb_cache_file(p, Some(t0)), thumb_cache_file(p, Some(t1))) {
            assert_ne!(a, b);
            assert_eq!(thumb_cache_file(p, Some(t0)), Some(a));
        }
    }

    #[test]
    fn versions_are_listed_newest_first() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path();
        let b = backup_dir(root).join("Mathe");
        std::fs::create_dir_all(&b).unwrap_or_else(|e| panic!("{e}"));
        for stamp in ["2026-12-15 10-00-00", "2026-12-16 01-30-05"] {
            std::fs::write(b.join(format!("Mathe {stamp}.snote")), b"x")
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let v = versions_of(root, &root.join("Uni").join("Mathe.snote"));
        assert_eq!(v.len(), 2);
        assert_eq!(version_label(&v[0]), "16.12.2026 01:30:05");
        assert!(versions_of(root, &root.join("Physik.snote")).is_empty());
    }

    #[test]
    fn tags_are_parsed_and_follow_renames() {
        assert_eq!(
            parse_tags(" #Mathe, klausur ;mathe,, "),
            ["Mathe", "klausur"]
        );
        let mut s = crate::settings::Settings::default();
        s.tags.insert("/n/Uni/a.snote".into(), vec!["Mathe".into()]);
        s.folder_colors
            .insert("/n/Uni".into(), ink_core::Rgba::rgb(1, 2, 3));
        s.path_moved(Path::new("/n/Uni"), Path::new("/n/Studium"));
        let moved =
            |m: Vec<&String>, p: &str| m.iter().any(|k| Path::new(k.as_str()) == Path::new(p));
        assert!(moved(s.tags.keys().collect(), "/n/Studium/a.snote"));
        assert!(moved(s.folder_colors.keys().collect(), "/n/Studium"));
        assert_eq!(s.all_tags(), ["Mathe"]);
    }

    #[test]
    fn sorting_keeps_folders_first() {
        use crate::settings::LibrarySort;
        use std::time::{Duration, UNIX_EPOCH};
        let e = |name: &str, dir: bool, secs: u64| Entry {
            path: PathBuf::from(format!("/x/{name}")),
            name: name.to_owned(),
            is_dir: dir,
            modified: Some(UNIX_EPOCH + Duration::from_secs(secs)),
        };
        let mut v = vec![
            e("b", false, 10),
            e("Z", true, 0),
            e("a", false, 5),
            e("c", false, 30),
        ];
        sort_entries(&mut v, LibrarySort::Name, &Default::default());
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Z", "a", "b", "c"]);
        sort_entries(&mut v, LibrarySort::Modified, &Default::default());
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Z", "c", "b", "a"]);
        let mut opened = std::collections::BTreeMap::new();
        opened.insert("/x/a".to_owned(), 99);
        sort_entries(&mut v, LibrarySort::Opened, &opened);
        let names: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Z", "a", "b", "c"]);
    }
}
