//! Hauptfenster der Schreibapp.

mod aids;
mod annot_list;
mod barrel;
pub(crate) mod bottom;
mod buttons_ui;
mod callout;
mod cover;
mod curve_edit;
pub(crate) mod export_annots_ui;
mod files;
mod float_doc;
mod gestures;
mod guide;
mod image_edit;
mod insert;
mod laser;
mod lasso;
mod learn;
mod loading;
mod markup_pages;
mod measure;
mod menus;
mod outside;
mod palette;
mod palette_file;
mod paper_presets;
mod pdf_gesture;
pub(crate) use pdf_gesture::{TOGGLE_HELP as PDF_GESTURE_HELP, TOGGLE_LABEL as PDF_GESTURE_LABEL};
mod page_view;
mod pdf_text;
mod pipette;
mod quick_diagram;
mod redact_ui;
mod replay;
mod ruler;
mod scroller;
mod settings_ui;
mod snap;
mod snip;
pub(crate) mod stamps;
mod stickers;
pub(crate) mod take_back;
pub(crate) use paper_presets::Change as PaperChange;
pub(crate) use stickers::paint_preview as paint_sticker_preview;
mod templates_ui;
pub(crate) mod text;
mod tidy;
mod timer;
mod toolbar_profile_ui;
mod touch;
mod touch_menu;
mod zoom_box;

use crate::canvas::{self, Camera, PageSlot};
use crate::settings::{PreviewMode, Settings, Tool};
use egui::{Color32, Pos2, Rect, Sense, Vec2};
use ink_core::document::Item;
use ink_core::edit;
use ink_core::erase_session::EraseStroke;
use ink_core::history::{Change, History, Transaction};
use ink_core::id::PageId;
use ink_core::mesh_cache::{ChunkedMesh, Counter, SyncStats};
use ink_core::pages;
use ink_core::rub::Rub;
use ink_core::shapes::{self, Shape};
use ink_core::smoothing::{self, Stabilizer};
use ink_core::tessellate::{self, LayeredMesh, TessOptions};
use ink_core::{Document, Point, Stroke, StrokePoint};
use ink_input::{PenCursor, PenInput, PenPhase, PenSample};
use ink_render::{CanvasFrame, CanvasRenderer, ChunkDraw, PageDraw, PageView};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Mindestabstand zweier Strichpunkte in Bildschirm-Punkten.
const MIN_POINT_DISTANCE_SCREEN: f32 = 0.35;
/// So lange muss der Stift am Strichende stillstehen, bis die Form einrastet.
const SHAPE_HOLD: Duration = Duration::from_millis(450);
/// Bewegung unterhalb dieses Radius (Bildschirmpunkte) gilt als Stillstand.
const SHAPE_STILL_RADIUS: f32 = 2.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InputSource {
    /// Windows Pointer API (Druck, Neigung, Radierer).
    NativePen,
    /// Maus/Touchpad bzw. Stift über egui (ohne Neigung).
    Pointer,
    /// Finger (nur zum Verschieben des Lineals).
    Touch,
}

struct ActiveStroke {
    page: usize,
    stroke: Stroke,
    /// Ungeglättete Positionen für die Durchstreichen-Erkennung.
    raw: Vec<Point>,
    stabilizer: Stabilizer,
    /// Spitzenform, wird beim Schreiben in den Druck eingerechnet.
    tip: ink_core::tip::TipBaker,
    /// Glättung dieses Stifttyps.
    smoothing: f32,
    last_raw: StrokePoint,
    source: InputSource,
    pointer_id: u32,
    start_ms: u32,
    started: Instant,
    /// Seit wann der Stift (fast) stillsteht, und wo.
    still_since: Instant,
    still_at: Point,
    /// Erkannte Form: der Strich ist eingerastet und folgt dem Stift nicht mehr.
    shape: Option<Shape>,
    /// Führung einer Zeichenhilfe (Kante oder Zirkelkreis), auf die alle Punkte gelegt werden.
    ruler_edge: Option<aids::Guide>,
    /// Gerade-Linie-Stift: Anfangspunkt (Druck = bisher stärkster Druck).
    straight: Option<StrokePoint>,
}

/// Laufende Radierbewegung. Änderungen werden live angewendet und beim
/// Absetzen als ein einziger Undo-Schritt aufgezeichnet.
struct EraseSession {
    page: usize,
    source: InputSource,
    pointer_id: u32,
    stroke: EraseStroke,
    /// Aufsetzen; Zeitbasis für `rub`.
    started: Instant,
    /// Wächst bei schnellem Reiben.
    rub: Rub,
    /// Letzte Position auf der Seite.
    at: Point,
}

/// Netz einer Seite in Blöcken; `dirty` = beim nächsten Zeichnen abgleichen.
#[derive(Default)]
struct PageMesh {
    chunks: ChunkedMesh,
    dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PendingAction {
    New,
    Open,
}

/// Verbindung eines Tabs zu seinem Absturz-Journal.
struct JournalLink {
    key: u64,
    /// Laufende Nummer des letzten Journal-Eintrags.
    seq: u64,
    /// Bereits ins Journal geschriebene Assets.
    known_assets: BTreeSet<ink_core::asset::AssetId>,
}

/// Ein geöffnetes Dokument (Tab) mit allem, was zu ihm gehört.
pub(crate) struct DocTab {
    pub(crate) doc: Document,
    /// Datei der Notiz; `None` nur beim Platzhalter ohne geöffnete Notiz.
    pub(crate) path: Option<PathBuf>,
    /// Ungespeicherte Änderungen.
    pub(crate) dirty: bool,
    pub(crate) history: History,
    pub(crate) camera: Camera,
    pub(crate) needs_fit: bool,
    /// Zoomstufe aus der Leiste, beim nächsten Bild anzuwenden.
    pub(crate) zoom_to: Option<canvas::ZoomTo>,
    /// Seiten nebeneinander (1, 2 oder 4), siehe `app/page_view.rs`.
    pub(crate) columns: usize,
    meshes: HashMap<PageId, PageMesh>,
    /// Seite in der Mitte der Ansicht (Ziel von Seiten-Menü und Vorlagenwechsel).
    pub(crate) current_page: usize,
    /// Mehrfachauswahl in der Seitenleiste.
    pub(crate) page_selection: BTreeSet<PageId>,
    /// Ausgangspunkt für Bereichsauswahl mit Umschalt.
    pub(crate) select_anchor: Option<usize>,
    /// Laufende Live-Vorschau des Hintergrunds (Farbwähler): Originale je Seite.
    live_bg: pages::BackgroundPreview,
    /// Beim nächsten Frame zu dieser Seite scrollen.
    scroll_target: Option<usize>,
    journal: Option<JournalLink>,
    /// Zeitpunkt der letzten Änderung (für Autosave nach Leerlauf).
    last_change: Instant,
    /// Seit wann es ungespeicherte Änderungen gibt (Höchstabstand fürs Autosave).
    dirty_since: Option<Instant>,
    /// Ein Speichern läuft im Hintergrund.
    saving: bool,
    /// Lasso-Auswahl.
    selection: Option<lasso::Selection>,
    /// Dateistand beim Öffnen bzw. letzten Speichern (erkennt fremde Änderungen).
    disk: Option<crate::docfile::Stamp>,
    /// Dateistand, den die App zuletzt gesehen hat; weicht die Datei davon ab,
    /// wird nachgesehen, was sich geändert hat (`app/outside.rs`).
    seen: Option<crate::docfile::Stamp>,
    /// Kennzeichnung der zuletzt geladenen bzw. gespeicherten Fassung.
    marker: Option<ink_format::SaveMarker>,
    /// Strg+S: nach dem Speichern den Ort nennen.
    announce_save: bool,
    /// PDF ohne Schreibapp-Notizen: vor dem ersten Überschreiben Original sichern.
    foreign_pdf: bool,
    /// Neues Dokument ohne gewählten Ort (liegt im Entwurfsordner).
    draft: bool,
    /// Entwurfsdatei, die nach dem ersten erfolgreichen Speichern gelöscht wird.
    old_draft: Option<PathBuf>,
    save_block: files::SaveBlock,
    /// Schreibgeschützt geöffnet (Datei von einem anderen Programm gesperrt):
    /// kein Autosave, Strg+S fragt nach einem neuen Ort.
    read_only: bool,
}

impl DocTab {
    fn new(doc: Document, path: Option<PathBuf>) -> Self {
        Self {
            doc,
            path,
            dirty: false,
            history: History::default(),
            camera: Camera::default(),
            needs_fit: true,
            zoom_to: None,
            columns: 1,
            meshes: HashMap::new(),
            current_page: 0,
            page_selection: BTreeSet::new(),
            select_anchor: None,
            live_bg: pages::BackgroundPreview::default(),
            selection: None,
            scroll_target: None,
            journal: None,
            last_change: Instant::now(),
            dirty_since: None,
            saving: false,
            disk: None,
            seen: None,
            marker: None,
            announce_save: false,
            foreign_pdf: false,
            draft: false,
            old_draft: None,
            save_block: files::SaveBlock::None,
            read_only: false,
        }
    }

    /// Platzhalter, solange keine Notiz geöffnet ist (wird nie gespeichert).
    fn placeholder() -> Self {
        Self::new(Document::default(), None)
    }

    fn is_placeholder(&self) -> bool {
        self.path.is_none()
    }

    pub(crate) fn title(&self) -> String {
        self.path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map_or_else(|| self.doc.title.clone(), str::to_owned)
    }
}

/// Autosave: so lange nach der letzten Änderung warten.
const AUTOSAVE_IDLE: Duration = Duration::from_secs(2);
/// Autosave spätestens nach dieser Zeit, auch bei Dauerschreiben (zwischen Strichen).
const AUTOSAVE_MAX: Duration = Duration::from_secs(30);
/// PDFs schreiben ist teurer (ganze PDF mit Strichen + eingebetteter Notiz), deshalb seltener.
/// Bis dahin schützt das Journal vor Datenverlust; Strg+S speichert sofort.
const AUTOSAVE_IDLE_PDF: Duration = Duration::from_secs(8);
const AUTOSAVE_MAX_PDF: Duration = Duration::from_secs(120);

/// Wartezeiten fürs Autosave je nach Dateiart: (Leerlauf, Höchstabstand).
fn autosave_timing(path: Option<&std::path::Path>) -> (Duration, Duration) {
    match path.map(crate::docfile::kind_of) {
        Some(crate::docfile::FileKind::Pdf) => (AUTOSAVE_IDLE_PDF, AUTOSAVE_MAX_PDF),
        _ => (AUTOSAVE_IDLE, AUTOSAVE_MAX),
    }
}

/// Ist jetzt ein Autosave fällig? `busy`: Eingabe läuft (Maustaste oder Finger
/// unten); `editing`: Das Dokument ist mitten in einer Bearbeitung, die noch
/// nicht im Journal steht (Strich, Radieren, Auswahl ziehen). Dann wird nie
/// gespeichert, sonst passte das Journal nicht mehr zur Datei.
fn autosave_due(
    (idle_needed, max): (Duration, Duration),
    idle: Duration,
    unsaved_for: Duration,
    busy: bool,
    editing: bool,
) -> bool {
    !editing && ((!busy && idle >= idle_needed) || unsaved_for >= max)
}

#[derive(Default)]
pub(crate) struct DebugInfo {
    pub(crate) last_sample: Option<PenSample>,
    pub(crate) sample_times: VecDeque<Instant>,
    last_frame: Option<Instant>,
    pub(crate) frame_ms: f32,
    /// Letzter Netz-Abgleich: Statistik und Dauer.
    pub(crate) last_sync: Option<(SyncStats, Duration)>,
    /// Dauer des letzten und längsten Radier-Ereignisses (seit Programmstart).
    pub(crate) erase_last: Duration,
    pub(crate) erase_max: Duration,
    /// Radierer-Vorschau läuft gerade über den Systemzeiger.
    pub(crate) native_cursor: bool,
    /// Frame-Zeitpunkte der letzten Sekunde (für FPS und Frame-Zeiten).
    pub(crate) frames: VecDeque<(Instant, f32)>,
    /// Alter des neuesten Stiftpunkts beim Zeichnen (Eingabe → Frame), ms.
    pub(crate) input_age_ms: Option<f32>,
    /// Beginn des laufenden Frames und Rechenzeit des vorigen (ms).
    pub(crate) frame_start: Option<Instant>,
    pub(crate) last_cpu_ms: f32,
    /// Zuletzt gemessener Arbeitsspeicher (Bytes) und Zeitpunkt der Messung.
    pub(crate) memory: Option<(u64, Instant)>,
}

impl DebugInfo {
    fn record_erase(&mut self, d: Duration) {
        self.erase_last = d;
        self.erase_max = self.erase_max.max(d);
    }

    /// Merkt die Frame-Zeit (für die Leistungsanzeige).
    fn record_frame(&mut self, now: Instant, ms: f32) {
        self.frames.push_back((now, ms));
        while self
            .frames
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.frames.pop_front();
        }
    }

    fn record(&mut self, s: PenSample) {
        let now = Instant::now();
        self.input_age_ms = Some(now.duration_since(s.received).as_secs_f32() * 1000.0);
        self.last_sample = Some(s);
        self.sample_times.push_back(now);
        while self
            .sample_times
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.sample_times.pop_front();
        }
    }
}

pub struct SchreibApp {
    /// Aktiver Tab (bzw. Platzhalter, wenn keine Notiz offen ist).
    pub(crate) tab: DocTab,
    /// Alle Tabs in Anzeigereihenfolge; an der Stelle des aktiven steht `None`.
    tabs: Vec<Option<Box<DocTab>>>,
    /// Index des aktiven Tabs in `tabs`.
    active_tab: Option<usize>,
    /// Bibliothek statt Notiz anzeigen.
    pub(crate) show_library: bool,
    pub(crate) library: crate::library::LibraryView,
    storage: crate::storage::Storage,
    /// Tab, der gerade gezogen wird (Umsortieren).
    pub(crate) tab_drag: Option<usize>,
    pub(crate) settings: Settings,
    settings_path: Option<PathBuf>,
    settings_dirty: Option<Instant>,
    pen: Option<PenInput>,
    pub(crate) pen_backend: String,
    active: Option<ActiveStroke>,
    erasing: Option<EraseSession>,
    /// Laufende Lasso-Eingabe (Lasso zeichnen oder Auswahl ziehen).
    lasso: Option<lasso::LassoInput>,
    /// Werkzeug für den laufenden Strich, wenn die Seitentaste es vorgibt.
    barrel: barrel::BarrelSwitch,
    /// Zuletzt erkannte Fensterausrichtung (Werkzeugleisten-Profil).
    orientation: Option<crate::toolbar_profiles::Orientation>,
    /// Kopierte Elemente (Lasso) und die Bilddaten dazu.
    clipboard: Vec<Item>,
    clipboard_assets: Vec<ink_core::asset::Asset>,
    /// Kopierte Seiten (über Tabs hinweg).
    pub(crate) page_clipboard: ink_core::pages::PageClipboard,
    /// Zeichenfläche des letzten Frames (Einfügen in der Mitte der Ansicht).
    last_canvas: Rect,
    /// Was am unteren Rand schon belegt ist (Leisten, Zoom-Box).
    pub(crate) bottom: bottom::BottomStack,
    /// Seitenschieber am Rand.
    scroller: scroller::ScrollerState,
    /// Schwebendes zweites Dokument (Pop-up-Fenster).
    float_doc: Option<float_doc::FloatDoc>,
    /// Beobachtet die offenen Dateien auf Änderungen von außen.
    watch: outside::FileWatch,
    /// Hatte das Fenster im letzten Frame den Fokus?
    had_focus: bool,
    /// Texturen eingefügter Bilder.
    pub(crate) images: crate::images::ImageCache,
    /// Zuschneiden des ausgewählten Bildes aktiv.
    pub(crate) crop_mode: bool,
    /// Textfeld in Bearbeitung.
    pub(crate) text_edit: Option<text::TextEditing>,
    /// Lineal (falls eingeblendet) und laufendes Verschieben/Drehen.
    ruler: Option<ruler::Ruler>,
    ruler_drag: Option<ruler::RulerDrag>,
    /// Art der Zeichenhilfe, die der Lineal-Knopf einblendet.
    aid_kind: aids::AidKind,
    /// Messwerkzeug (aktiv, wenn gesetzt).
    measure: Option<measure::Measure>,
    /// Fokusmodus: nur Werkzeugleiste und Seite.
    pub(crate) focus_mode: bool,
    /// Pipette aktiv: nächster Tipp übernimmt die Farbe.
    pub(crate) picking_color: bool,
    /// PDF, das nach dem Export zum Drucken geöffnet wird.
    pub(crate) print_pending: Option<PathBuf>,
    /// Laufende ZIP-Sicherung des Notizordners: (Dateien, Ziel) oder Fehler.
    pub(crate) folder_backup: Option<std::thread::JoinHandle<Result<(usize, String), String>>>,
    /// Eingabe „Seitenbereich“ im Export-Menü.
    pub(crate) export_range: String,
    /// Aufgedeckte Klebebänder (nicht gespeichert).
    pub(crate) revealed_tapes: std::collections::HashSet<ink_core::ItemId>,
    /// Abdeckstift und Richtig/Falsch-Abfrage.
    pub(crate) cover: cover::CoverState,
    /// Laufendes Strich-Replay (nur Ansicht).
    pub(crate) replay: Option<replay::Replay>,
    /// Zoom-Box (vergrößerte Schreibzone unten).
    pub(crate) zoom_box: Option<zoom_box::ZoomBox>,
    pub(crate) timer: Option<timer::ExamTimer>,
    pub(crate) timer_custom_min: u32,
    /// Seitenleiste zeigt nur Seiten mit dieser Markierung.
    pub(crate) page_filter: Option<ink_core::document::PageMark>,
    /// Rückfrage nach fehlgeschlagenem Speichern.
    save_problem: Option<files::SaveProblem>,
    /// Geschlossene Tabs, deren letztes Speichern noch läuft.
    closing: Vec<files::ClosingSave>,
    /// Dateien, die gerade im Hintergrund geladen werden.
    opening: Vec<loading::Opening>,
    /// Bilder für den aktiven Tab, die gerade aufbereitet werden.
    inserting: Vec<loading::Inserting>,
    /// Rückfrage beim Schließen eines Entwurfs (Journal-Schlüssel des Tabs).
    draft_close: Option<u64>,
    /// Datei ist in einem anderen Programm zum Schreiben geöffnet: Rückfrage.
    lock_prompt: Option<PathBuf>,
    /// Erste Instanz: nimmt Dateien späterer Starts entgegen.
    instance: Option<crate::instance::Instance>,
    /// Eingabepuffer für den Seitentitel im Seitenmenü (und ob er gerade bearbeitet wird).
    pub(crate) title_buf: String,
    pub(crate) title_editing: bool,
    pub(crate) palette: Option<palette::Palette>,
    /// Zuletzt an die Titelleiste gemeldetes Erscheinungsbild.
    title_theme: Option<egui::Theme>,
    /// Dialog „Einstellungen“ (falls offen).
    pub(crate) settings_dialog: Option<settings_ui::SettingsDialog>,
    /// Geladene Sticker.
    pub(crate) stickers: stickers::StickerShelf,
    pub(crate) paper_presets: paper_presets::PaperPresets,
    /// Bilder frei zuschneiden, drehen, Hintergrund entfernen.
    pub(crate) image_edit: image_edit::ImageEdit,
    /// Seitenbereich der Sticker-Ablage (auf mehrere Seiten einfügen).
    pub(crate) markup_pages: markup_pages::MarkupPages,
    /// Sticker vor dem Speichern (Vorschau-Dialog offen).
    pub(crate) sticker_draft: Option<stickers::StickerDraft>,
    /// Laserpointer-Spuren.
    laser: laser::Laser,
    /// Textauswahl im PDF (Werkzeug „PDF-Text“).
    pub(crate) pdf_text: pdf_text::PdfTextState,
    /// Annotationsliste in der Seitenleiste.
    pub(crate) annot_list: annot_list::AnnotList,
    /// Handschrift-Hilfslinie.
    guide: guide::WritingGuide,
    /// Präsentationsmodus aktiv.
    presentation: Option<laser::Presentation>,
    /// Dialog „Element einfügen“ (offen mit der gewählten Vorlage).
    pub(crate) template_dialog: Option<ink_core::templates::Template>,
    /// Einfügeort aus dem Langdruck-Menü („hier einfügen“): Seite und Punkt.
    /// Wird vom nächsten Einfügen verbraucht; sonst Mitte der Ansicht.
    pub(crate) insert_at: Option<(usize, Point)>,
    /// Radierer-Cursor: Bildschirmposition, falls sichtbar.
    pub(crate) eraser_hover: Option<Pos2>,
    mesh_counter: Counter,
    /// Vorlage/Format im Seiten-Menü auf alle Seiten anwenden.
    pub(crate) apply_to_all: bool,
    /// Eingabefelder „Eigenes Format“ (Breite, Höhe in mm).
    pub(crate) custom_size_mm: [f32; 2],
    /// Farbwähler im Seiten-Menü bearbeitet die Linienfarbe (sonst Papier).
    pub(crate) color_edit_lines: bool,
    /// Auswahlmodus der Seitenleiste (Tippen wählt statt zu springen).
    pub(crate) select_mode: bool,
    /// Eingangszeit des Stift-Events hinter `eraser_hover`.
    hover_recv: Option<Instant>,
    /// Letzte Stiftpositionen (Zeit in ms, physische Pixel) für die Vorhersage.
    pen_track: VecDeque<(u32, [f32; 2])>,
    /// Latenz-Protokoll (nur mit `SCHREIBAPP_LATENZ`).
    latency: Option<crate::latency::LatencyLog>,
    pub(crate) renderer_ok: bool,
    touch_active: bool,
    /// Finger: Gesten, Schwung, Ziel.
    touch: touch::TouchState,
    pub(crate) status: Option<(String, bool, Instant)>,
    /// Was der Knopf in der gezeigten Meldung zurücknimmt.
    take_back: Option<take_back::TakeBack>,
    /// Fläche dieses Knopfs: Dort bedient der Stift ihn, statt zu schreiben.
    pub(crate) take_back_button: Option<Rect>,
    window_title: String,
    pub(crate) debug: DebugInfo,
    /// Eingabefelder der Werkzeugleiste (Hex-Farbe, Preset-Name).
    pub(crate) hex_input: String,
    pub(crate) own_colors: crate::toolbar::OwnColors,
    pub(crate) preset_name: String,
    /// PDF-Hintergründe, Import/Export/Suche.
    pub(crate) pdf: crate::pdf_view::PdfView,
    /// Eingabefeld der PDF-Suche.
    pub(crate) search_input: String,
    /// Suchfeld in der Werkzeugleiste sichtbar.
    pub(crate) search_open: bool,
    /// Das Suchfeld soll den Tastaturfokus bekommen.
    pub(crate) search_focus: bool,
    /// Fokus/Zwischenablage für das automatische Einfügen von Ausschnitten.
    pub(crate) clip_watch: snip::ClipWatch,
}

impl SchreibApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        open_paths: Vec<PathBuf>,
        instance: Option<crate::instance::Instance>,
    ) -> Self {
        let renderer_ok = match cc.wgpu_render_state.as_ref() {
            Some(rs) => {
                CanvasRenderer::register(rs);
                tracing::info!(adapter = ?rs.adapter.get_info().name, format = ?rs.target_format, "wgpu bereit");
                true
            }
            None => {
                tracing::error!(
                    "Kein wgpu-Renderer verfügbar – Striche können nicht gezeichnet werden"
                );
                false
            }
        };

        let ctx = cc.egui_ctx.clone();
        let (pen, pen_backend) = match PenInput::attach(cc, Box::new(move || ctx.request_repaint()))
        {
            Ok(p) => (Some(p), "Windows Pointer API".to_owned()),
            Err(e) => {
                tracing::info!("Natives Stift-Backend nicht aktiv: {e}");
                (None, format!("egui-Zeiger ({e})"))
            }
        };

        let settings_path = Settings::default_path();
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        tracing::info!(path = ?settings_path, "Einstellungen geladen");

        let recovery_dir = crate::library::recovery_dir()
            .unwrap_or_else(|| std::env::temp_dir().join("schreibapp-recovery"));
        let repaint = cc.egui_ctx.clone();
        let saved = repaint.clone();
        let storage =
            crate::storage::Storage::start(recovery_dir, Box::new(move || saved.request_repaint()));

        let mut app = Self {
            tab: DocTab::placeholder(),
            tabs: Vec::new(),
            active_tab: None,
            show_library: true,
            library: crate::library::LibraryView::default(),
            storage,
            tab_drag: None,
            settings,
            settings_path,
            settings_dirty: None,
            pen,
            pen_backend,
            active: None,
            erasing: None,
            lasso: None,
            barrel: barrel::BarrelSwitch::default(),
            orientation: None,
            clipboard: Vec::new(),
            clipboard_assets: Vec::new(),
            page_clipboard: ink_core::pages::PageClipboard::default(),
            last_canvas: Rect::NOTHING,
            bottom: bottom::BottomStack::default(),
            scroller: scroller::ScrollerState::default(),
            float_doc: None,
            watch: outside::FileWatch::start(move || repaint.request_repaint()),
            had_focus: false,
            images: crate::images::ImageCache::default(),
            crop_mode: false,
            text_edit: None,
            template_dialog: None,
            insert_at: None,
            ruler: None,
            ruler_drag: None,
            aid_kind: aids::AidKind::default(),
            measure: None,
            focus_mode: false,
            picking_color: false,
            print_pending: None,
            folder_backup: None,
            export_range: String::new(),
            revealed_tapes: std::collections::HashSet::new(),
            cover: cover::CoverState::default(),
            replay: None,
            zoom_box: None,
            timer: None,
            timer_custom_min: 20,
            page_filter: None,
            save_problem: None,
            closing: Vec::new(),
            opening: Vec::new(),
            inserting: Vec::new(),
            draft_close: None,
            lock_prompt: None,
            instance: None,
            title_buf: String::new(),
            title_editing: false,
            palette: None,
            title_theme: None,
            settings_dialog: None,
            stickers: stickers::StickerShelf::default(),
            paper_presets: paper_presets::PaperPresets::default(),
            image_edit: image_edit::ImageEdit::default(),
            markup_pages: markup_pages::MarkupPages::default(),
            sticker_draft: None,
            laser: laser::Laser::default(),
            pdf_text: pdf_text::PdfTextState::default(),
            annot_list: annot_list::AnnotList::default(),
            guide: guide::WritingGuide::default(),
            presentation: None,
            eraser_hover: None,
            mesh_counter: Counter::default(),
            apply_to_all: false,
            custom_size_mm: [210.0, 297.0],
            color_edit_lines: false,
            select_mode: false,
            hover_recv: None,
            pen_track: VecDeque::new(),
            latency: crate::latency::LatencyLog::from_env(),
            renderer_ok,
            touch_active: false,
            touch: touch::TouchState::default(),
            status: None,
            take_back: None,
            take_back_button: None,
            window_title: String::new(),
            debug: DebugInfo::default(),
            hex_input: String::new(),
            own_colors: crate::toolbar::OwnColors::default(),
            preset_name: String::new(),
            pdf: crate::pdf_view::PdfView::new(&cc.egui_ctx),
            search_input: String::new(),
            search_open: false,
            search_focus: false,
            clip_watch: snip::ClipWatch::default(),
        };
        crate::theme::install_fonts(&cc.egui_ctx);
        crate::theme::apply(&cc.egui_ctx, &app.settings);
        if let Some(log) = &mut app.latency {
            log.header(&format!(
                "present={} ppp={:.2} stift={} vorschau={:?} vorhersage_ms={}",
                std::env::var("SCHREIBAPP_PRESENT").unwrap_or_else(|_| "autonovsync".into()),
                cc.egui_ctx.pixels_per_point(),
                app.pen_backend,
                app.settings.preview,
                app.settings.predict_ms
            ));
            let msg = format!("Latenz-Protokoll: {}", log.path.display());
            app.set_status(msg, false);
        }
        // Dateizuordnung eingeschaltet, aber die Exe liegt woanders (neuer Build):
        // Pfad im Explorer nachziehen.
        if cfg!(windows)
            && app.settings.file_association
            && let Ok(exe) = std::env::current_exe()
            && !crate::assoc::is_registered(&exe)
            && let Err(e) = crate::assoc::register(&exe)
        {
            tracing::warn!("Dateizuordnung nicht aktualisiert: {e}");
        }
        app.restore_session();
        // Notiz oder PDF aus dem Explorer (Doppelklick, „Öffnen mit“, aufs
        // Programmsymbol gezogen): wird an ihrem Ort bearbeitet.
        app.open_paths(&open_paths);
        if let Some(i) = &instance {
            i.set_context(&cc.egui_ctx);
        }
        app.instance = instance;
        app
    }

    // ---------------------------------------------------------------- Einstellungen

    /// Markiert die Einstellungen als geändert; gespeichert wird kurz danach gebündelt.
    pub(crate) fn settings_changed(&mut self) {
        self.settings_dirty.get_or_insert_with(Instant::now);
    }

    fn flush_settings(&mut self, force: bool) {
        let Some(since) = self.settings_dirty else {
            return;
        };
        if !force && since.elapsed() < Duration::from_millis(800) {
            return;
        }
        // Nicht mitten im Strich/Radieren auf die Platte schreiben (Dateisystem,
        // Virenscanner, OneDrive können den Frame aufhalten); danach geht es weiter.
        if !force && (self.active.is_some() || self.erasing.is_some()) {
            return;
        }
        self.settings_dirty = None;
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            self.set_status(
                format!("Einstellungen konnten nicht gespeichert werden: {e}"),
                true,
            );
        }
    }

    // ---------------------------------------------------------------- Dateien

    pub(crate) fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        let msg = msg.into();
        if error {
            tracing::error!("{msg}");
        } else {
            tracing::info!("{msg}");
        }
        self.status = Some((msg, error, Instant::now()));
        self.take_back = None;
    }

    /// Ist das Dokument leer und unverändert (eine leere Seite)?
    fn is_pristine(&self) -> bool {
        self.tab.doc.pages.len() == 1 && self.tab.doc.pages.iter().all(|p| p.item_count() == 0)
    }

    /// „PDF importieren“ in der Werkzeugleiste: in eine leere Notiz bzw. nach
    /// der aktuellen Seite (ein Undo-Schritt). Ohne offene Notiz entsteht eine neue.
    pub(crate) fn import_pdf_dialog(&mut self) {
        let Some(path) = self.file_dialog().add_filter("PDF", &["pdf"]).pick_file() else {
            return;
        };
        self.remember_dir(&path);
        self.import_pdf(&path);
    }

    pub(crate) fn import_pdf(&mut self, path: &Path) {
        if self.tab.is_placeholder() || self.show_library {
            self.open_file(path);
            return;
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("PDF konnte nicht gelesen werden: {e}"), true);
                return;
            }
        };
        let name = file_name_of(path, "Import.pdf");
        let new_pages = match crate::pdf_view::pages_for_pdf(&mut self.tab.doc, &name, bytes) {
            Ok(p) => p,
            Err(e) => {
                self.set_status(format!("PDF-Import fehlgeschlagen: {e}"), true);
                return;
            }
        };
        let n = new_pages.len();
        // Leere Notiz: die leere Seite wird durch die PDF ersetzt.
        let replace_blank = self.is_pristine();
        let at = if replace_blank {
            0
        } else {
            (self.tab.current_page + 1).min(self.tab.doc.pages.len())
        };
        let mut changes: Vec<Change> = new_pages
            .into_iter()
            .enumerate()
            .map(|(k, page)| Change::InsertPage {
                at: at + k,
                page: Box::new(page),
            })
            .collect();
        if replace_blank && let Some(blank) = self.tab.doc.pages.first() {
            changes.push(Change::RemovePage {
                at: n,
                page: Box::new((**blank).clone()),
            });
        }
        self.apply(Transaction::new(changes), "PDF importieren");
        self.scroll_to_page(at);
        self.set_status(
            format!("PDF importiert: {name} ({})", count(n, "Seite", "Seiten")),
            false,
        );
    }

    /// Export als PDF oder PNG im Hintergrund.
    pub(crate) fn export_dialog(&mut self, mut kind: ink_pdf::ExportKind) {
        export_annots_ui::apply(self, &mut kind);
        let (ext, filter) = match kind {
            ink_pdf::ExportKind::Pdf(_) => ("pdf", "PDF"),
            ink_pdf::ExportKind::Png { .. } => ("png", "PNG-Bild"),
            ink_pdf::ExportKind::Jpg { .. } => ("jpg", "JPG-Bild"),
            ink_pdf::ExportKind::Svg { .. } => ("svg", "SVG-Grafik"),
        };
        let suffix = match &kind {
            ink_pdf::ExportKind::Png { page, .. } | ink_pdf::ExportKind::Jpg { page, .. } => {
                format!(" – Seite {}", page + 1)
            }
            ink_pdf::ExportKind::Svg { page, items } => match items {
                Some(_) => format!(" – Auswahl Seite {}", page + 1),
                None => format!(" – Seite {}", page + 1),
            },
            ink_pdf::ExportKind::Pdf(_) => String::new(),
        };
        let Some(mut path) = self
            .file_dialog()
            .add_filter(filter, &[ext])
            .set_file_name(format!("{}{suffix}.{ext}", self.tab.doc.title))
            .save_file()
        else {
            return;
        };
        self.remember_dir(&path);
        if path.extension().is_none() {
            path.set_extension(ext);
        }
        self.finish_edits();
        match self.pdf.export(self.tab.doc.clone(), kind, path) {
            Ok(()) => self.set_status("Exportiere …", false),
            Err(e) => self.set_status(format!("Export nicht möglich: {e}"), true),
        }
    }

    /// Suchfeld ein- oder ausblenden; geschlossen verschwinden auch die Treffer.
    pub(crate) fn toggle_search(&mut self) {
        self.search_open = !self.search_open;
        self.search_focus = self.search_open;
        if !self.search_open {
            self.pdf.clear_search();
        } else if !self.search_input.trim().is_empty() {
            let q = self.search_input.clone();
            if let Err(e) = self.pdf.search(&self.tab.doc, &q) {
                self.set_status(e, true);
            }
        }
    }

    /// Springt zum Suchtreffer `i`.
    pub(crate) fn show_hit(&mut self, i: usize) {
        if let Some(h) = self.pdf.hits.get(i) {
            self.pdf.hit_cursor = i;
            let page = h.page_index;
            self.scroll_to_page(page);
        }
    }

    /// Neue, leere Notiz im Ordner `dir`.
    pub(crate) fn new_note(&mut self, dir: &Path) {
        let name = crate::library::new_note_name();
        self.create_note(Document::new(name.clone()), dir, &name);
    }

    /// Speichert ein neues Dokument unter einem freien Namen und öffnet es als Tab.
    fn create_note(&mut self, mut doc: Document, dir: &Path, stem: &str) -> bool {
        let path = crate::library::unique_path(dir, stem, ink_format::EXTENSION);
        if let Some(s) = path.file_stem().and_then(|s| s.to_str()) {
            s.clone_into(&mut doc.title);
        }
        let saved = std::fs::create_dir_all(dir)
            .map_err(ink_format::FormatError::from)
            .and_then(|()| ink_format::save(&doc, &path));
        if let Err(e) = saved {
            self.set_status(format!("Notiz konnte nicht angelegt werden: {e}"), true);
            return false;
        }
        self.library.refresh();
        self.add_tab(doc, path, None);
        true
    }

    pub(crate) fn request(&mut self, _ctx: &egui::Context, action: PendingAction) {
        match action {
            PendingAction::New => self.new_draft(),
            PendingAction::Open => self.open_dialog(),
        }
    }

    // ---------------------------------------------------------------- Tabs und Speichern

    /// Speicherordner der Bibliothek.
    /// Drucken: als PDF in den Temp-Ordner exportieren und mit dem System-Programm öffnen.
    pub(crate) fn print_via_pdf(&mut self) {
        let dir = std::env::temp_dir().join("schreibapp-druck");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.set_status(format!("Drucken nicht möglich: {e}"), true);
            return;
        }
        let safe: String = self
            .tab
            .doc
            .title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let mut path = dir.join(format!("{safe}.pdf"));
        // Altes Druck-PDF weg: Schlägt der Export fehl, würde sonst das alte geöffnet.
        // Ist es noch in einem Programm offen, einen freien Namen nehmen.
        if path.exists() && std::fs::remove_file(&path).is_err() {
            path = crate::library::unique_path(&dir, &safe, "pdf");
        }
        self.finish_edits();
        let kind = ink_pdf::ExportKind::Pdf(ink_pdf::ExportOptions::default());
        match self.pdf.export(self.tab.doc.clone(), kind, path.clone()) {
            Ok(()) => {
                self.print_pending = Some(path);
                self.set_status("Bereite Druck vor …", false);
            }
            Err(e) => self.set_status(format!("Drucken nicht möglich: {e}"), true),
        }
    }

    /// Ganzen Notizordner als ZIP sichern (im Hintergrund; ohne die automatischen Backups).
    pub(crate) fn backup_library_zip(&mut self) {
        if self.folder_backup.is_some() {
            self.set_status("Sicherung läuft bereits …", false);
            return;
        }
        let Some(root) = self.library_root() else {
            return;
        };
        let name = format!(
            "Schreibapp-Sicherung {}.zip",
            chrono::Local::now().format("%Y-%m-%d %H-%M")
        );
        let Some(mut dest) = rfd::FileDialog::new()
            .add_filter("ZIP-Archiv", &["zip"])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        if dest.extension().is_none() {
            dest.set_extension("zip");
        }
        // Speichern, damit der aktuelle Stand mit drin ist (Entwürfe haben noch keinen Ort).
        self.finish_edits();
        if !self.tab.draft {
            self.save_now();
        }
        let saved = self.storage.barrier();
        let backups = crate::library::backup_dir(&root);
        let shown = dest.display().to_string();
        self.folder_backup = Some(std::thread::spawn(move || {
            // Erst packen, wenn alle laufenden Speicheraufträge fertig sind.
            let _ = saved.recv();
            ink_format::archive::zip_folder(&root, &dest, &|rel| root.join(rel) == backups)
                .map(|n| (n, shown))
                .map_err(|e| e.to_string())
        }));
        self.set_status("Sichere Notizordner …", false);
    }

    /// Fertige Ordnersicherung melden.
    fn poll_folder_backup(&mut self, ctx: &egui::Context) {
        if self
            .folder_backup
            .as_ref()
            .is_some_and(|h| !h.is_finished())
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        let Some(handle) = self.folder_backup.take() else {
            return;
        };
        match handle.join() {
            Ok(Ok((n, path))) => self.set_status(
                format!("{} gesichert in {path}", count(n, "Datei", "Dateien")),
                false,
            ),
            Ok(Err(e)) => self.set_status(format!("Sicherung fehlgeschlagen: {e}"), true),
            Err(_) => self.set_status("Sicherung abgebrochen", true),
        }
    }

    pub(crate) fn library_root(&self) -> Option<PathBuf> {
        self.settings
            .library_dir
            .clone()
            .or_else(crate::library::default_library_dir)
    }

    /// Gerade angezeigter Ordner der Bibliothek.
    pub(crate) fn library_folder(&self, root: &Path) -> PathBuf {
        self.settings
            .library_folder
            .as_ref()
            .filter(|f| f.starts_with(root) && f.is_dir())
            .cloned()
            .unwrap_or_else(|| root.to_path_buf())
    }

    fn tab_ref(&self, i: usize) -> Option<&DocTab> {
        if Some(i) == self.active_tab {
            Some(&self.tab)
        } else {
            self.tabs.get(i).and_then(|t| t.as_deref())
        }
    }

    fn tab_mut(&mut self, i: usize) -> Option<&mut DocTab> {
        if Some(i) == self.active_tab {
            Some(&mut self.tab)
        } else {
            self.tabs.get_mut(i).and_then(|t| t.as_deref_mut())
        }
    }

    pub(crate) fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    /// Titel, ungespeichert?, aktiv? – für die Tab-Leiste.
    pub(crate) fn tab_info(&self, i: usize) -> Option<(String, bool, bool)> {
        let t = self.tab_ref(i)?;
        let title = if t.draft {
            format!("{} (neu)", t.title())
        } else if t.read_only {
            format!("{} (schreibgeschützt)", t.title())
        } else {
            t.title()
        };
        Some((
            title,
            t.dirty || t.saving,
            Some(i) == self.active_tab && !self.show_library,
        ))
    }

    fn tab_index_of(&self, path: &Path) -> Option<usize> {
        let paths: Vec<Option<&Path>> = (0..self.tabs.len())
            .map(|i| self.tab_ref(i).and_then(|t| t.path.as_deref()))
            .collect();
        files::find_open(&paths, path)
    }

    /// Öffnet ein Dokument als neuen Tab (hinter dem aktiven) und zeigt ihn.
    fn add_tab(&mut self, doc: Document, path: PathBuf, marker: Option<ink_format::SaveMarker>) {
        // Sperre für andere Schreiber (open_file hat sie meist schon geholt).
        if let Err(e) = crate::filelock::acquire(&path) {
            tracing::warn!(?path, "Datei nicht gesperrt: {e}");
        }
        let mut tab = DocTab::new(doc, Some(path.clone()));
        tab.marker.clone_from(&marker);
        let key = self.storage.open(&tab.doc, &path, marker);
        tab.journal = Some(JournalLink {
            key,
            seq: 0,
            known_assets: tab.doc.assets.keys().cloned().collect(),
        });
        let at = self.active_tab.map_or(self.tabs.len(), |a| a + 1);
        self.tabs.insert(at, Some(Box::new(tab)));
        if let Some(a) = self.active_tab
            && a >= at
        {
            self.active_tab = Some(a + 1);
        }
        self.activate(at);
    }

    /// Bringt den Tab `i` nach vorn.
    pub(crate) fn activate(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if Some(i) == self.active_tab {
            self.show_library = false;
            self.remember_tabs();
            return;
        }
        self.leave_tab();
        let Some(incoming) = self.tabs.get_mut(i).and_then(Option::take) else {
            return;
        };
        let outgoing = std::mem::replace(&mut self.tab, *incoming);
        if let Some(a) = self.active_tab
            && let Some(slot) = self.tabs.get_mut(a)
        {
            *slot = Some(Box::new(outgoing));
        }
        self.active_tab = Some(i);
        self.show_library = false;
        self.pdf.document_changed();
        self.remember_tabs();
    }

    /// Bibliothek anzeigen (der aktive Tab bleibt im Hintergrund offen).
    pub(crate) fn open_library(&mut self) {
        self.leave_tab();
        self.show_library = true;
        self.library.refresh();
        self.remember_tabs();
    }

    /// Notiz, zu der das Bibliothek-Symbol zurückführt, solange die Bibliothek offen ist.
    pub(crate) fn note_behind_library(&self) -> Option<usize> {
        self.active_tab.filter(|_| self.show_library)
    }

    /// Vor dem Wechsel weg vom aktiven Tab: alles abschließen und speichern.
    fn leave_tab(&mut self) {
        self.finish_edits();
        if self.tab.dirty {
            self.save_now();
        } else {
            self.pump_journal();
        }
    }

    /// Schließt laufende Bearbeitungen (Strich, Radieren, Auswahl ziehen, Textfeld) ab.
    pub(crate) fn finish_edits(&mut self) {
        self.settle_inserts();
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        self.commit_text();
        self.finish_background_preview();
    }

    /// Schließt den Tab `i` (vorher wird gespeichert, außer bei `discard`).
    fn close_tab_now(&mut self, i: usize, discard: bool) {
        if i >= self.tabs.len() {
            return;
        }
        if let Some(p) = self.tab_ref(i).and_then(|t| t.path.clone()) {
            crate::filelock::release(&p);
        }
        if Some(i) == self.active_tab {
            if discard {
                self.inserting.clear();
                self.commit_stroke();
                self.end_erase();
                self.tab.dirty = false;
            } else {
                self.finish_edits();
                self.pump_journal();
                self.save_closing(i);
            }
            let key = self.tab.journal.as_ref().map(|j| j.key);
            if let Some(k) = key {
                self.storage.close(k, discard);
            }
            self.tab = DocTab::placeholder();
            self.tabs.remove(i);
            self.active_tab = None;
            self.pdf.document_changed();
            if self.tabs.is_empty() {
                self.show_library = true;
                self.library.refresh();
            } else {
                // Ein Platzhalter ist aktiv; zum Nachbarn wechseln.
                let next = i.min(self.tabs.len() - 1);
                self.activate(next);
            }
        } else {
            if !discard {
                self.save_closing(i);
            }
            if let Some(Some(t)) = self.tabs.get(i)
                && let Some(j) = &t.journal
            {
                self.storage.close(j.key, discard);
            }
            self.tabs.remove(i);
            if let Some(a) = self.active_tab
                && a > i
            {
                self.active_tab = Some(a - 1);
            }
        }
        self.remember_tabs();
    }

    /// Verschiebt einen Tab in der Leiste.
    pub(crate) fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        if let Some(a) = self.active_tab {
            self.active_tab = Some(if a == from {
                to
            } else if from < a && a <= to {
                a - 1
            } else if to <= a && a < from {
                a + 1
            } else {
                a
            });
        }
        self.remember_tabs();
    }

    /// Schließt alle Tabs, deren Datei unter `path` liegt (Datei oder Ordner).
    pub(crate) fn close_tabs_under(&mut self, path: &Path) {
        while let Some(i) = (0..self.tabs.len()).find(|&i| {
            self.tab_ref(i)
                .and_then(|t| t.path.as_deref())
                .is_some_and(|p| p.starts_with(path))
        }) {
            self.close_tab(i);
        }
    }

    /// Eine Datei oder ein Ordner wurde umbenannt/verschoben: offene Tabs nachführen.
    pub(crate) fn path_moved(&mut self, old: &Path, new: &Path) {
        let mut retarget = Vec::new();
        for i in 0..self.tabs.len() {
            let Some(tab) = self.tab_mut(i) else { continue };
            let Some(p) = tab.path.clone() else { continue };
            let Ok(rel) = p.strip_prefix(old) else {
                continue;
            };
            let moved = if rel.as_os_str().is_empty() {
                new.to_path_buf()
            } else {
                new.join(rel)
            };
            tab.doc.title = moved
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Notiz")
                .to_owned();
            tab.path = Some(moved.clone());
            // Neuer Titel steht erst nach dem nächsten Speichern in der Datei.
            tab.dirty = !tab.read_only;
            if let Some(j) = &tab.journal {
                retarget.push((j.key, moved, tab.doc.title.clone()));
            }
        }
        for (key, file, title) in retarget {
            self.storage.retarget(key, &file, &title);
        }
        if let Some(f) = self.settings.library_folder.clone()
            && let Ok(rel) = f.strip_prefix(old)
        {
            self.settings.library_folder = Some(new.join(rel));
        }
        self.settings.path_moved(old, new);
        self.settings_changed();
        self.remember_tabs();
    }

    /// Merkt sich offene Tabs für den nächsten Start.
    fn remember_tabs(&mut self) {
        let paths: Vec<PathBuf> = (0..self.tabs.len())
            .filter_map(|i| self.tab_ref(i).and_then(|t| t.path.clone()))
            .collect();
        let active = if self.show_library {
            None
        } else {
            self.active_tab
        };
        if self.settings.open_tabs != paths || self.settings.active_tab != active {
            self.settings.open_tabs = paths;
            self.settings.active_tab = active;
            self.settings_changed();
        }
    }

    /// Schreibt neue Änderungen des aktiven Tabs ins Absturz-Journal.
    fn pump_journal(&mut self) {
        let applied = self.tab.history.take_applied();
        let Some(j) = &mut self.tab.journal else {
            return;
        };
        let new_assets: Vec<ink_core::asset::Asset> = self
            .tab
            .doc
            .assets
            .values()
            .filter(|a| !j.known_assets.contains(&a.id))
            .cloned()
            .collect();
        for a in new_assets {
            j.seq += 1;
            j.known_assets.insert(a.id.clone());
            self.storage
                .append(j.key, ink_format::journal::JournalEntry::asset(j.seq, &a));
        }
        if applied.is_empty() {
            return;
        }
        for tx in applied {
            j.seq += 1;
            self.storage.append(
                j.key,
                ink_format::journal::JournalEntry::Tx { seq: j.seq, tx },
            );
        }
        self.tab.dirty = true;
        self.tab.last_change = Instant::now();
    }

    /// Speichert den aktiven Tab im Hintergrund.
    fn save_now(&mut self) {
        if self.tab.is_placeholder() {
            return;
        }
        self.finish_background_preview();
        self.pump_journal();
        if self.tab.save_block == files::SaveBlock::Paused || self.tab.read_only {
            return;
        }
        let (Some(path), Some(j)) = (self.tab.path.clone(), &self.tab.journal) else {
            return;
        };
        let (key, seq) = (j.key, j.seq);
        self.tab.doc.title = self.tab.title();
        let job = self.save_job(path, seq);
        self.storage.save(key, job);
        self.tab.saving = true;
        self.tab.dirty = false;
        self.tab.dirty_since = None;
    }

    /// Autosave für Tabs im Hintergrund: Beim Wechseln wird gespeichert; hier
    /// geht es um Fehlversuche (Datei war gesperrt) und umbenannte Notizen.
    fn autosave_background(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        for i in 0..self.tabs.len() {
            if Some(i) == self.active_tab {
                continue;
            }
            let Some(t) = self.tab_mut(i) else { continue };
            if !t.dirty || t.saving || t.read_only || t.is_placeholder() {
                continue;
            }
            match t.save_block {
                files::SaveBlock::Paused => continue,
                files::SaveBlock::RetryAt(at) if now < at => {
                    ctx.request_repaint_after(at - now);
                    continue;
                }
                files::SaveBlock::RetryAt(_) | files::SaveBlock::None => {}
            }
            t.doc.title = t.title();
            let Some(t) = self.tab_ref(i) else { continue };
            let (Some(path), Some(j)) = (t.path.clone(), &t.journal) else {
                continue;
            };
            let key = j.key;
            let job = self.save_job_for(t, path, j.seq);
            self.storage.save(key, job);
            if let Some(t) = self.tab_mut(i) {
                t.saving = true;
                t.dirty = false;
                t.dirty_since = None;
            }
        }
    }

    /// Läuft gerade eine Bearbeitung (Strich, Radieren, Auswahl ziehen,
    /// Farbvorschau), die noch nicht im Dokument abgeschlossen ist?
    fn editing(&self) -> bool {
        self.active.is_some()
            || self.erasing.is_some()
            || self.lasso.is_some()
            || self.tab.live_bg.is_active()
    }

    /// Autosave: nach kurzer Pause ohne Eingabe, bei Dauerschreiben spätestens alle 30 s.
    fn autosave(&mut self, ctx: &egui::Context) {
        self.pump_journal();
        self.autosave_background(ctx);
        if !self.tab.dirty || self.tab.saving || self.tab.is_placeholder() || self.tab.read_only {
            return;
        }
        match self.tab.save_block {
            files::SaveBlock::Paused => return,
            files::SaveBlock::RetryAt(t) => {
                let now = Instant::now();
                if now < t {
                    ctx.request_repaint_after(t - now);
                    return;
                }
            }
            files::SaveBlock::None => {}
        }
        let editing = self.editing();
        let busy = ctx.input(|i| i.pointer.any_down());
        let idle = self.tab.last_change.elapsed();
        let unsaved_for = self
            .tab
            .dirty_since
            .get_or_insert_with(Instant::now)
            .elapsed();
        let timing = autosave_timing(self.tab.path.as_deref());
        let idle_needed = timing.0;
        if autosave_due(timing, idle, unsaved_for, busy, editing) {
            self.save_now();
        } else {
            ctx.request_repaint_after(
                idle_needed
                    .saturating_sub(idle)
                    .max(Duration::from_millis(100)),
            );
        }
    }

    fn handle_storage_events(&mut self) {
        for ev in self.storage.poll() {
            match ev {
                crate::storage::StorageEvent::Saved {
                    key,
                    seq,
                    file,
                    result,
                } => self.on_saved(key, seq, &file, result),
                crate::storage::StorageEvent::Error(e) => self.set_status(e, true),
            }
        }
    }

    /// Start: abgestürzte Sitzungen wiederherstellen, dann die Tabs vom letzten Mal öffnen.
    fn restore_session(&mut self) {
        let wanted_active = self.settings.active_tab;
        let open = self.settings.open_tabs.clone();
        let mut active_path = None;
        for (k, p) in open.iter().enumerate() {
            if !p.exists() {
                continue;
            }
            self.open_file_now(p);
            if Some(k) == wanted_active {
                active_path = Some(p.clone());
            }
        }

        let mut recovered = Vec::new();
        let leftovers =
            crate::storage::leftovers(&self.storage.recovery_dir, &self.storage.session);
        for l in leftovers {
            let title = l.contents.header.title.clone();
            let load = |p: &Path| crate::docfile::load(p, None).map(|l| (l.doc, l.marker));
            match ink_format::journal::recover_with(&l.contents, &load) {
                Ok(r) if r.pending.is_empty() => self.storage.discard(l.path),
                Ok(r) => {
                    let file = l.contents.header.file.clone();
                    let n = r.pending.len();
                    match self.tab_index_of(&file) {
                        Some(i) => {
                            self.activate(i);
                            self.tab.doc = r.doc;
                            self.tab.history.clear();
                            self.tab.meshes.clear();
                        }
                        None => {
                            self.add_tab(r.doc, file.clone(), r.marker);
                            self.tab.disk = crate::docfile::stamp(&file);
                            self.tab.seen = self.tab.disk;
                            self.tab.draft = self.is_draft_path(&file);
                            self.tab.foreign_pdf = crate::docfile::kind_of(&file)
                                == crate::docfile::FileKind::Pdf
                                && !self
                                    .settings
                                    .file_stamps
                                    .contains_key(&file.to_string_lossy().into_owned());
                        }
                    }
                    if let Some(j) = &mut self.tab.journal {
                        // Assets aus dem alten Journal stehen noch in keiner Datei.
                        j.known_assets.clear();
                    }
                    let mut applied = 0;
                    for tx in r.pending {
                        match self.tab.history.execute(&mut self.tab.doc, tx) {
                            Ok(_) => applied += 1,
                            Err(e) => {
                                tracing::error!("Wiederherstellen abgebrochen: {e}");
                                break;
                            }
                        }
                    }
                    self.tab.dirty = true;
                    self.pump_journal();
                    if applied == n {
                        self.storage.discard(l.path);
                    } else {
                        // Rest nicht anwendbar: Journal aufheben statt löschen.
                        crate::storage::set_aside(&self.storage.recovery_dir, &l.path);
                    }
                    active_path = Some(file);
                    let changes = |k: usize| {
                        if k == 1 {
                            "1 Änderung".to_owned()
                        } else {
                            format!("{k} Änderungen")
                        }
                    };
                    recovered.push(if applied == n {
                        format!("„{title}“ ({})", changes(n))
                    } else {
                        format!("„{title}“ ({applied} von {})", changes(n))
                    });
                }
                Err(e) => {
                    crate::storage::set_aside(&self.storage.recovery_dir, &l.path);
                    self.set_status(
                        format!("Wiederherstellung von „{title}“ nicht möglich: {e}"),
                        true,
                    );
                }
            }
        }

        match active_path.and_then(|p| self.tab_index_of(&p)) {
            Some(i) => self.activate(i),
            None => {
                self.show_library = true;
                self.remember_tabs();
            }
        }
        if !recovered.is_empty() {
            self.set_status(
                format!(
                    "Nach unerwartetem Beenden wiederhergestellt: {}",
                    recovered.join(", ")
                ),
                false,
            );
        }
    }

    /// Beim Beenden: alles speichern und die Journale schließen.
    fn shutdown(&mut self) {
        self.finish_edits();
        self.pump_journal();
        // Laufende Aufträge abwarten: Was schon gespeichert ist, nicht noch einmal
        // schreiben (große PDFs brauchen dafür Sekunden).
        self.storage.flush();
        self.handle_storage_events();
        self.remember_tabs();
        for i in 0..self.tabs.len() {
            let Some(t) = self.tab_mut(i) else { continue };
            t.doc.title = t.title();
            let Some(t) = self.tab_ref(i) else { continue };
            let (Some(path), Some(j)) = (t.path.clone(), &t.journal) else {
                continue;
            };
            let (key, seq) = (j.key, j.seq);
            let mut discard = false;
            if t.dirty || t.saving {
                let paused = t.save_block == files::SaveBlock::Paused || t.read_only;
                let job = self.save_job_for(t, path.clone(), seq);
                let result = if paused {
                    Err(crate::docfile::SaveError::Conflict)
                } else {
                    self.storage
                        .save_blocking(key, self.save_job_for(t, path.clone(), seq))
                };
                if let Err(e) = result {
                    tracing::error!(?path, "Speichern beim Beenden fehlgeschlagen: {e}");
                    match self.rescue_copy(job) {
                        Some(copy) => {
                            tracing::warn!(?copy, "Kopie gesichert");
                            discard = files::journal_useless_after_rescue(&e);
                        }
                        None => {
                            tracing::error!("Auch die Notfallkopie schlug fehl; das Journal bleibt")
                        }
                    }
                }
            }
            self.storage.close(key, discard);
        }
        self.storage.shutdown();
        // Neue Dateistände in die Einstellungen übernehmen: Sonst hielte der nächste
        // Start das eigene Speichern beim Beenden für eine fremde Änderung.
        self.handle_storage_events();
        self.flush_settings(true);
    }

    // ---------------------------------------------------------------- Rückgängig

    /// Führt eine Seiten- oder Dokumentaktion als Undo-Schritt aus.
    pub(crate) fn apply(&mut self, tx: Transaction, what: &str) {
        self.finish_background_preview();
        if tx.changes.is_empty() {
            return;
        }
        self.commit_stroke();
        self.end_erase();
        match self.tab.history.execute(&mut self.tab.doc, tx) {
            Ok(pages) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.tab.dirty = true;
            }
            Err(e) => self.set_status(format!("{what} fehlgeschlagen: {e}"), true),
        }
    }

    /// Indizes der ausgewählten Seiten in Dokumentreihenfolge.
    pub(crate) fn selected_indices(&self) -> Vec<usize> {
        self.tab
            .doc
            .pages
            .iter()
            .enumerate()
            .filter(|(_, p)| self.tab.page_selection.contains(&p.id))
            .map(|(i, _)| i)
            .collect()
    }

    /// Hintergrund live ändern (z. B. beim Ziehen im Farbwähler), ohne für jeden
    /// Zwischenschritt einen Undo-Eintrag anzulegen. Abschluss mit
    /// [`Self::finish_background_preview`].
    pub(crate) fn preview_background(&mut self, pages: &[usize], t: &ink_core::PaperTemplate) {
        self.tab.live_bg.set(&mut self.tab.doc, pages, t);
        self.tab.dirty = true;
    }

    /// Schließt eine Live-Vorschau ab: ein einziger Undo-Schritt für die ganze Änderung.
    pub(crate) fn finish_background_preview(&mut self) {
        if self.tab.live_bg.is_active() {
            let tx = self.tab.live_bg.finish(&self.tab.doc);
            self.tab.history.record_applied(tx);
        }
    }

    /// Nach Einfügen/Löschen/Verschieben von Seiten: Zustände bereinigen.
    fn after_structure_change(&mut self) {
        let ids: std::collections::HashSet<PageId> =
            self.tab.doc.pages.iter().map(|p| p.id).collect();
        self.tab.meshes.retain(|id, _| ids.contains(id));
        self.tab.page_selection.retain(|id| ids.contains(id));
        self.tab.current_page = self
            .tab
            .current_page
            .min(self.tab.doc.pages.len().saturating_sub(1));
    }

    /// Scrollt so, dass die Seite oben in der Ansicht steht.
    pub(crate) fn scroll_to_page(&mut self, index: usize) {
        self.tab.current_page = index.min(self.tab.doc.pages.len().saturating_sub(1));
        self.tab.scroll_target = Some(self.tab.current_page);
    }

    /// Markiert Seiten zum Abgleich; neu aufgebaut werden dabei nur geänderte Blöcke.
    fn invalidate(&mut self, pages: &BTreeSet<PageId>) {
        for id in pages {
            self.mark_dirty(*id);
        }
    }

    fn mark_dirty(&mut self, page: PageId) {
        if let Some(m) = self.tab.meshes.get_mut(&page) {
            m.dirty = true;
        }
    }

    pub(crate) fn undo(&mut self) {
        self.finish_background_preview();
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        self.commit_text();
        match self.tab.history.undo(&mut self.tab.doc) {
            Some(Ok(pages)) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.tab.dirty = true;
            }
            Some(Err(e)) => self.set_status(format!("Rückgängig fehlgeschlagen: {e}"), true),
            None => {}
        }
    }

    pub(crate) fn redo(&mut self) {
        self.finish_background_preview();
        self.commit_stroke();
        self.end_erase();
        self.lasso_up();
        self.commit_text();
        match self.tab.history.redo(&mut self.tab.doc) {
            Some(Ok(pages)) => {
                self.invalidate(&pages);
                self.after_structure_change();
                self.tab.dirty = true;
            }
            Some(Err(e)) => self.set_status(format!("Wiederholen fehlgeschlagen: {e}"), true),
            None => {}
        }
    }

    // ---------------------------------------------------------------- Striche

    /// Blöcke der Seite für den Renderer; geänderte Blöcke werden hier (einmal pro Frame) neu aufgebaut.
    pub(crate) fn page_chunks(&mut self, index: usize) -> Vec<ChunkDraw> {
        let Some(page) = self.tab.doc.pages.get(index) else {
            return Vec::new();
        };
        let entry = self.tab.meshes.entry(page.id).or_insert_with(|| PageMesh {
            dirty: true,
            ..PageMesh::default()
        });
        if entry.dirty {
            let strokes: Vec<&Stroke> = page.visible_items().filter_map(Item::as_stroke).collect();
            let started = Instant::now();
            let stats = entry.chunks.sync(&strokes, &mut self.mesh_counter);
            self.debug.last_sync = Some((stats, started.elapsed()));
            entry.dirty = false;
        }
        entry
            .chunks
            .chunks()
            .iter()
            .map(|c| ChunkDraw {
                key: c.key,
                revision: c.revision,
                mesh: Arc::clone(&c.mesh),
            })
            .collect()
    }

    fn units_per_screen_pt(&self) -> f32 {
        1.0 / (self.tab.camera.zoom * self.zoom_writing_factor()).max(f32::EPSILON)
    }

    fn begin_stroke(
        &mut self,
        page: usize,
        source: InputSource,
        pointer_id: u32,
        start_ms: u32,
        p: StrokePoint,
    ) {
        self.commit_stroke();
        self.end_erase();
        let ruler_edge = self.ruler_edge_near(page, p.pos());
        let mut p = p;
        if let Some(g) = ruler_edge {
            let q = g.project(p.pos());
            p.x = q.x;
            p.y = q.y;
        }
        // Seitentaste „Textmarker“: dieser Strich mit dem Textmarker.
        let pen = self.barrel.pen(self.settings.active_pen);
        let extra = self.settings.pen_extra(pen);
        let mut style = self.settings.style_for(pen);
        // Seitentaste „Farbe“: Farbton nur für diesen Strich, Deckkraft bleibt.
        if let Some(c) = self.barrel.color() {
            style.color = ink_core::Rgba::with_alpha(c.r, c.g, c.b, style.color.a);
        }
        let mut stabilizer = Stabilizer::new(extra.smoothing, self.units_per_screen_pt());
        let mut tip = ink_core::tip::TipBaker::new(extra.tip, &style);
        let mut stroke = Stroke::new(tip.stored_style(&style));
        if let Some(first) = stabilizer.push(p) {
            let first = tip.bake(&mut stroke.points, first);
            stroke.push(first, 0.0);
        }
        self.active = Some(ActiveStroke {
            page,
            stroke,
            raw: vec![p.pos()],
            stabilizer,
            tip,
            smoothing: extra.smoothing,
            last_raw: p,
            source,
            pointer_id,
            start_ms,
            started: Instant::now(),
            still_since: Instant::now(),
            still_at: p.pos(),
            shape: None,
            ruler_edge,
            straight: extra.straight.then_some(p),
        });
        if let Some(a) = &mut self.active
            && let Some(start) = &mut a.straight
        {
            a.stroke.points = ink_core::line_style::straight_line(start, p);
        }
    }

    fn extend_stroke(&mut self, p: StrokePoint) {
        // An einer Zeichenhilfe: Punkte auf die Führung legen, auf Kreisen den
        // Bogen auffüllen (schnelle Bewegungen ergäben sonst Sehnen).
        if let Some((g, last)) = self
            .active
            .as_ref()
            .and_then(|a| a.ruler_edge.map(|g| (g, a.last_raw.pos())))
        {
            let step = 2.0 * self.units_per_screen_pt();
            for q in g.path(last, p.pos(), step) {
                self.push_stroke_point(StrokePoint {
                    x: q.x,
                    y: q.y,
                    ..p
                });
            }
            return;
        }
        self.push_stroke_point(p);
    }

    fn push_stroke_point(&mut self, p: StrokePoint) {
        let unit = self.units_per_screen_pt();
        let min = MIN_POINT_DISTANCE_SCREEN * unit;
        if let Some(a) = &mut self.active {
            if a.shape.is_some() {
                return;
            }
            if let Some(start) = &mut a.straight {
                a.last_raw = p;
                a.raw.push(p.pos());
                a.stroke.points = ink_core::line_style::straight_line(start, p);
                return;
            }
            if a.still_at.distance(p.pos()) > SHAPE_STILL_RADIUS * unit {
                a.still_at = p.pos();
                a.still_since = Instant::now();
            }
            a.last_raw = p;
            a.raw.push(p.pos());
            if let Some(mut q) = a.stabilizer.push(p) {
                // Die Glättung mittelt Punkte – auf dem Zirkelkreis zurücklegen.
                if let Some(g @ aids::Guide::Circle { .. }) = a.ruler_edge {
                    let r = g.project(q.pos());
                    q.x = r.x;
                    q.y = r.y;
                }
                let q = a.tip.bake(&mut a.stroke.points, q);
                a.stroke.push(q, min);
            }
        }
    }

    /// Formerkennung: Steht der Stift lange genug still, wird der laufende Strich
    /// durch die erkannte Form ersetzt. Gibt zurück, wann neu gezeichnet werden soll.
    fn check_shape_hold(&mut self) -> Option<Duration> {
        if !self.settings.shape_enabled {
            return None;
        }
        let unit = self.units_per_screen_pt();
        let tolerance = self.settings.shape_tolerance;
        let a = self.active.as_mut()?;
        if a.shape.is_some() || a.ruler_edge.is_some() || a.straight.is_some() {
            return None;
        }
        let held = a.still_since.elapsed();
        if held < SHAPE_HOLD {
            return Some(SHAPE_HOLD - held);
        }
        let shape = shapes::recognize(&a.raw, tolerance)?;
        let n = a.stroke.points.len().max(1) as f32;
        let pressure = a.stroke.points.iter().map(|p| p.pressure).sum::<f32>() / n;
        let pressure = if pressure > 0.0 { pressure } else { 0.5 };
        let t_ms = a.last_raw.t_ms;
        a.stroke.points = shape
            .to_points(2.0 * unit)
            .into_iter()
            .map(|q| StrokePoint {
                x: q.x,
                y: q.y,
                pressure,
                tilt_x: 0,
                tilt_y: 0,
                t_ms,
            })
            .collect();
        let label = shape.label();
        a.shape = Some(shape);
        self.set_status(format!("{label} erkannt"), false);
        Some(Duration::ZERO)
    }

    fn commit_stroke(&mut self) {
        let Some(mut active) = self.active.take() else {
            return;
        };
        let snapped =
            active.shape.is_some() || active.ruler_edge.is_some() || active.straight.is_some();
        if !snapped {
            if let Some(end) = active.stabilizer.finish(active.last_raw) {
                let end = active.tip.bake(&mut active.stroke.points, end);
                active.stroke.push(end, 0.0);
            }
            if active.stroke.points.is_empty() {
                return;
            }
            active.stroke.points = smoothing::smooth_points(
                &active.stroke.points,
                active.smoothing,
                self.units_per_screen_pt(),
            );
            if self.settings.highlighter_straight
                && active.stroke.style.pen == ink_core::PenKind::Highlighter
            {
                active.stroke.points = ink_core::shapes::straighten(&active.stroke.points, 2.0);
            }
        }
        // Kurven-Stift: Strich wird eine anpassbare Kurve (keine Geste).
        let snapped = snapped
            || (self.settings.pen_extra(active.stroke.style.pen).curve
                && crate::pen_lines::make_curve(&mut active.stroke, self.units_per_screen_pt()));

        // Durchstreichen-Geste: überdeckte Striche löschen, die Geste selbst verwerfen.
        if !snapped
            && self.settings.scribble_enabled
            && active.stroke.style.pen != ink_core::PenKind::Highlighter
            && let Some(page) = self.tab.doc.pages.get(active.page)
            && let Some(tx) =
                edit::scribble_delete(page, &active.raw, self.settings.scribble_sensitivity)
        {
            let removed = tx.changes.len();
            match self.tab.history.execute(&mut self.tab.doc, tx) {
                Ok(pages) => {
                    self.invalidate(&pages);
                    self.tab.dirty = true;
                    // Ohne Knopf: Mitten im Schreiben soll nichts auf der Seite im Weg sein.
                    let msg = if removed == 1 {
                        "Durchstreichen: 1 Strich gelöscht".to_owned()
                    } else {
                        format!("Durchstreichen: {removed} Striche gelöscht")
                    };
                    self.set_status(msg, false);
                }
                Err(e) => self.set_status(format!("Durchstreichen fehlgeschlagen: {e}"), true),
            }
            return;
        }

        // Gesten am PDF (Unterstreichen/Einkreisen = markieren, Rechteck/L = Bereich kopieren).
        if !snapped
            && self.settings.pdf_gestures
            && active.stroke.style.pen != ink_core::PenKind::Highlighter
        {
            let pts: Vec<(f32, f32)> = active.stroke.points.iter().map(|p| (p.x, p.y)).collect();
            if self.pdf_gesture(active.page, &pts) {
                return;
            }
        }

        if let Some(shape) = &active.shape {
            let extra = self.settings.pen_extra(active.stroke.style.pen);
            active.stroke.style.fill =
                crate::pen_lines::shape_fill(&extra, shape, &active.stroke.style);
        }
        let Some(page) = self.tab.doc.pages.get_mut(active.page) else {
            return;
        };
        let page_id = page.id;
        let layer = page.active_layer_mut();
        let change = Change::InsertItems {
            page: page_id,
            layer: layer.id,
            at: layer.items.len(),
            items: vec![Item::Stroke(active.stroke.clone())],
        };
        // Endlos-Seite: wächst mit, sobald ins letzte Viertel geschrieben wird.
        let bottom = active.stroke.bounds().max.y;
        if pages::grow_endless(page, bottom, None) {
            self.tab.dirty = true;
        }
        match self
            .tab
            .history
            .execute(&mut self.tab.doc, Transaction::new(vec![change]))
        {
            Ok(_) => {
                // Beim Abgleich wird nur der neue Strich an den letzten Block angehängt.
                self.mark_dirty(page_id);
                self.tab.dirty = true;
                if !snapped {
                    self.guide_note_stroke(
                        active.page,
                        active.stroke.style.pen,
                        &active.stroke.points,
                    );
                }
                if self.settings.remember_style(&active.stroke.style) {
                    self.settings_changed();
                }
            }
            Err(e) => self.set_status(format!("Strich konnte nicht übernommen werden: {e}"), true),
        }
    }

    // ---------------------------------------------------------------- Radieren

    fn begin_erase(
        &mut self,
        page: usize,
        source: InputSource,
        pointer_id: u32,
        at: Point,
        now: Instant,
    ) {
        self.commit_stroke();
        self.end_erase();
        let Some(p) = self.tab.doc.pages.get(page) else {
            return;
        };
        let stroke = EraseStroke::begin(
            p,
            at,
            self.settings.eraser_size * 0.5,
            self.settings.eraser_mode,
        )
        .with_filter(self.settings.eraser_filter);
        self.erasing = Some(EraseSession {
            page,
            source,
            pointer_id,
            stroke,
            started: now,
            rub: Rub::default(),
            at,
        });
        self.erase_to(at, now);
    }

    /// Durchmesser des Radierers in Punkt; beim schnellen Reiben größer als eingestellt.
    fn eraser_diameter(&self) -> f32 {
        let size = self.settings.eraser_size;
        match &self.erasing {
            Some(e) if self.settings.eraser_grows => {
                size * e.rub.factor(size / self.units_per_screen_pt())
            }
            _ => size,
        }
    }

    /// Reibt der Stift gerade? Misst auf dem Bildschirm, unabhängig vom Zoom.
    fn track_rub(&mut self, at: Point, now: Instant) {
        let scale = 1.0 / self.units_per_screen_pt();
        if let Some(e) = &mut self.erasing {
            e.at = at;
            let t = now.saturating_duration_since(e.started).as_secs_f32();
            e.rub.update(t, Point::new(at.x * scale, at.y * scale));
        }
    }

    /// Radiert von der letzten Position bis `to` (Seitenkoordinaten der Startseite).
    /// Der Weg wird als Kapsel geprüft; die Netze werden erst beim Zeichnen
    /// (einmal pro Frame) und nur für geänderte Blöcke neu aufgebaut.
    fn erase_to(&mut self, to: Point, now: Instant) {
        self.track_rub(to, now);
        let radius = self.eraser_diameter() * 0.5;
        let Some(session) = &mut self.erasing else {
            return;
        };
        session.stroke.set_radius(radius);
        let Some(page) = self.tab.doc.pages.get_mut(session.page) else {
            return;
        };
        let started = Instant::now();
        let changed = session.stroke.move_to(page, to).is_some();
        self.debug.record_erase(started.elapsed());
        if changed {
            let id = page.id;
            self.mark_dirty(id);
        }
    }

    fn end_erase(&mut self) {
        let Some(session) = self.erasing.take() else {
            return;
        };
        let Some(page) = self.tab.doc.pages.get(session.page) else {
            return;
        };
        if let Some(tx) = session.stroke.finish(page) {
            self.tab.history.record_applied(tx);
            self.tab.dirty = true;
        }
    }

    /// Alle offenen Menüs schließen (Popovers, Farbwähler, Fingermenü).
    /// Ihre Änderungen wirken sofort und bleiben daher erhalten.
    fn close_all_menus(&mut self, ctx: &egui::Context) {
        egui::Popup::close_all(ctx);
        self.close_touch_menu();
        ctx.request_repaint();
    }

    /// Soll ein Kontakt radieren? Stift-Rückseite oder gewähltes Radierer-Werkzeug.
    fn wants_erase(&self, eraser_tip: bool) -> bool {
        eraser_tip || self.settings.tool == Tool::Eraser
    }

    // ---------------------------------------------------------------- Eingabe

    fn handle_native_pen(&mut self, ctx: &egui::Context, canvas_rect: Rect, slots: &[PageSlot]) {
        let Some(pen) = &self.pen else { return };
        let ppp = ctx.pixels_per_point();
        // Dialoge bekommen den Stift wie eine Maus. Offene Menüs/Popups über der
        // Fläche werden aus dem Capture ausgespart (dort bedient der Stift sie),
        // daneben schreibt er und schließt sie dabei (siehe `menus`).
        let dialog = self.template_dialog.is_some()
            || self.settings_dialog.is_some()
            || self.sticker_draft.is_some()
            || self.palette.is_some()
            || self.measure_dialog_open()
            // Rückfragen (Speicherproblem, Entwurf schließen, Datei gesperrt …).
            || ctx.memory(|m| m.top_modal_layer().is_some());
        let mut menu_open = !dialog && (ctx.any_popup_open() || self.touch.menu.is_some());
        let capture = (!dialog).then_some([
            canvas_rect.min.x * ppp,
            canvas_rect.min.y * ppp,
            canvas_rect.max.x * ppp,
            canvas_rect.max.y * ppp,
        ]);
        pen.set_capture_rect(capture);
        // Messleiste, Seitenschieber, Abdeck-/Replay-Leisten und Zoom-Box liegen ebenfalls über der Fläche.
        let mut holes = if menu_open
            || self.measure_active()
            || self.view_overlays_shown(ctx)
            || self.cover_floating()
            || self.replay_active()
            || self.zoom_box_active()
        {
            menus::capture_holes(menus::floating_layers(ctx), canvas_rect, ppp)
        } else {
            Vec::new()
        };
        // Schwebendes Dokument: dort wirkt der Stift wie eine Maus.
        holes.extend(self.float_capture_hole(canvas_rect, ppp));
        let button = self.take_back_button.map(|r| (egui::Order::Foreground, r));
        holes.extend(menus::capture_holes(button, canvas_rect, ppp));
        pen.set_capture_holes(&holes);
        let samples: Vec<PenSample> = pen.drain().collect();
        for (k, &s) in samples.iter().enumerate() {
            self.debug.record(s);
            if let Some(log) = &mut self.latency {
                log.event(&s);
            }
            match s.phase {
                PenPhase::Hover | PenPhase::Move => self.track_pen(s.time_ms, s.pos_px),
                PenPhase::Down | PenPhase::Leave | PenPhase::Up | PenPhase::Cancel => {
                    self.pen_track.clear();
                }
            }
            let screen = Pos2::new(s.pos_px[0] / ppp, s.pos_px[1] / ppp);
            let barrel_eraser = s.phase == PenPhase::Hover
                && s.barrel
                && self.settings.buttons.barrel == crate::buttons::ButtonBinding::Eraser;
            let eraser_cursor =
                s.eraser || barrel_eraser || self.barrel.tool(self.settings.tool) == Tool::Eraser;
            match s.phase {
                PenPhase::Down => {
                    self.commit_stroke();
                    self.end_erase();
                    // Aufsetzen neben einem offenen Menü schließt es.
                    match menus::pen_down_outside(menu_open, self.settings.menu_outside_draws) {
                        menus::PenDownOutside::Normal => {}
                        menus::PenDownOutside::CloseAndDraw => {
                            menu_open = false;
                            self.close_all_menus(ctx);
                        }
                        menus::PenDownOutside::CloseOnly => {
                            menu_open = false;
                            self.close_all_menus(ctx);
                            continue;
                        }
                    }
                    // Während des Replays wird nicht geschrieben.
                    if self.replay_active() {
                        continue;
                    }
                    match self.zoom_down(
                        canvas_rect,
                        slots,
                        screen,
                        InputSource::NativePen,
                        u64::from(s.pointer_id),
                    ) {
                        zoom_box::ZoomDown::Outside => {}
                        zoom_box::ZoomDown::Ignored => continue,
                        zoom_box::ZoomDown::Write(page, pt) => {
                            if self.wants_erase(s.eraser) {
                                self.begin_erase(
                                    page,
                                    InputSource::NativePen,
                                    s.pointer_id,
                                    pt,
                                    s.received,
                                );
                            } else {
                                let p = to_stroke_point(pt, &s, 0);
                                self.begin_stroke(
                                    page,
                                    InputSource::NativePen,
                                    s.pointer_id,
                                    s.time_ms,
                                    p,
                                );
                            }
                            continue;
                        }
                    }
                    // Nur das Aufsetzen entscheidet über die Seitentaste.
                    let by_barrel = self.barrel.down(
                        s.pointer_id,
                        s.eraser,
                        s.barrel,
                        self.settings.buttons.barrel,
                    );
                    if !s.eraser && self.picking_color {
                        self.pick_color_at(canvas_rect, slots, screen);
                        continue;
                    }
                    if let Some(barrel::BarrelTool::Action(action)) = by_barrel {
                        // Belegte Aktion: einmal ausführen, der Strich schreibt nicht.
                        self.run_action(ctx, action);
                        continue;
                    }
                    if let Some(tool) = by_barrel {
                        self.barrel_down(tool, canvas_rect, slots, screen, &s);
                        continue;
                    }
                    if self.floating_selection_down(
                        canvas_rect,
                        slots,
                        screen,
                        InputSource::NativePen,
                        s.pointer_id,
                        !s.eraser,
                    ) {
                        continue;
                    }
                    if !s.eraser
                        && self.settings.tool != Tool::Lasso
                        && self.tap_tape(canvas_rect, slots, screen)
                    {
                        continue;
                    }
                    if !s.eraser
                        && self.settings.tool == Tool::Cover
                        && self.cover_down(
                            canvas_rect,
                            slots,
                            screen,
                            InputSource::NativePen,
                            u64::from(s.pointer_id),
                        )
                    {
                        continue;
                    }
                    if !s.eraser && self.settings.tool == Tool::Laser {
                        self.laser_down(
                            canvas_rect,
                            screen,
                            InputSource::NativePen,
                            u64::from(s.pointer_id),
                        );
                        continue;
                    }
                    if !s.eraser
                        && self.ruler_down(
                            canvas_rect,
                            screen,
                            InputSource::NativePen,
                            u64::from(s.pointer_id),
                        )
                    {
                        continue;
                    }
                    if !s.eraser && self.settings.tool == Tool::Text {
                        self.text_down(canvas_rect, slots, screen);
                        continue;
                    }
                    if !s.eraser && self.settings.tool == Tool::PdfText {
                        self.pdf_text_down(
                            canvas_rect,
                            slots,
                            screen,
                            InputSource::NativePen,
                            s.pointer_id,
                        );
                        continue;
                    }
                    if !s.eraser && self.settings.tool == Tool::Lasso {
                        self.lasso_down(
                            canvas_rect,
                            slots,
                            screen,
                            InputSource::NativePen,
                            s.pointer_id,
                        );
                        continue;
                    }
                    let Some((page, pt)) = self.tab.camera.hit_page(canvas_rect, slots, screen)
                    else {
                        continue;
                    };
                    if self.wants_erase(s.eraser) {
                        self.begin_erase(
                            page,
                            InputSource::NativePen,
                            s.pointer_id,
                            pt,
                            s.received,
                        );
                    } else {
                        let p = to_stroke_point(pt, &s, 0);
                        self.begin_stroke(page, InputSource::NativePen, s.pointer_id, s.time_ms, p);
                    }
                }
                PenPhase::Move | PenPhase::Up | PenPhase::Cancel => {
                    if s.phase != PenPhase::Move {
                        // Zurück zum vorigen Werkzeug; die Eingabe selbst wird unten
                        // anhand der Zeiger-ID wie gewohnt abgeschlossen.
                        self.barrel.up(s.pointer_id);
                    }
                    if self.laser_active(InputSource::NativePen, u64::from(s.pointer_id)) {
                        if s.phase == PenPhase::Move {
                            self.laser_move(canvas_rect, screen);
                        } else {
                            self.laser_up();
                        }
                        continue;
                    }
                    if self.zoom_dragging(InputSource::NativePen, u64::from(s.pointer_id)) {
                        if s.phase == PenPhase::Move {
                            self.zoom_drag_move(canvas_rect, slots, screen);
                        } else {
                            self.zoom_drag_up();
                        }
                        continue;
                    }
                    if self.cover_dragging(InputSource::NativePen, u64::from(s.pointer_id)) {
                        if s.phase == PenPhase::Move {
                            self.cover_move(canvas_rect, slots, screen);
                        } else {
                            self.cover_up();
                        }
                        continue;
                    }
                    if self.ruler_dragging(InputSource::NativePen, u64::from(s.pointer_id)) {
                        if s.phase == PenPhase::Move {
                            self.ruler_move(canvas_rect, screen);
                        } else {
                            self.ruler_up();
                        }
                        continue;
                    }
                    if self.pdf_text_dragging(InputSource::NativePen, s.pointer_id) {
                        if s.phase == PenPhase::Move {
                            self.pdf_text_move(canvas_rect, slots, screen);
                        } else {
                            self.pdf_text_up();
                        }
                        continue;
                    }
                    if let Some(l) = &self.lasso
                        && l.source == InputSource::NativePen
                        && l.pointer_id == s.pointer_id
                    {
                        // Auswahl ziehen: Nur die letzte Position dieses Frames zählt. Jede
                        // Bewegung bildet alle ausgewählten Elemente neu ab, der Stift
                        // liefert aber mehrere Punkte je Frame.
                        let superseded = samples.get(k + 1).is_some_and(|n| {
                            n.phase == PenPhase::Move && n.pointer_id == s.pointer_id
                        });
                        if s.phase == PenPhase::Move
                            && !(superseded && self.selection_dragging())
                            && let Some(slot) = self.lasso_page().and_then(|p| slots.get(p))
                        {
                            let pt = self.tab.camera.page_point(canvas_rect, slot, screen);
                            self.lasso_move(pt);
                        }
                        if s.phase != PenPhase::Move {
                            self.lasso_up();
                        }
                        continue;
                    }
                    if let Some(e) = &self.erasing
                        && e.source == InputSource::NativePen
                        && e.pointer_id == s.pointer_id
                    {
                        // In der Zoom-Box über deren Rahmen umrechnen.
                        let zoomed = self.zoom_point(
                            InputSource::NativePen,
                            u64::from(s.pointer_id),
                            screen,
                        );
                        if let Some(pt) = zoomed.or_else(|| {
                            let slot = slots.get(e.page)?;
                            Some(self.tab.camera.page_point(canvas_rect, slot, screen))
                        }) && s.phase != PenPhase::Cancel
                        {
                            self.erase_to(pt, s.received);
                        }
                        if s.phase != PenPhase::Move {
                            self.end_erase();
                            self.zoom_end_writing();
                        }
                        continue;
                    }
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::NativePen || a.pointer_id != s.pointer_id {
                        continue;
                    }
                    let zoomed =
                        self.zoom_point(InputSource::NativePen, u64::from(s.pointer_id), screen);
                    if s.phase == PenPhase::Move
                        && let Some(pt) = zoomed.or_else(|| {
                            let slot = slots.get(a.page)?;
                            Some(self.tab.camera.page_point(canvas_rect, slot, screen))
                        })
                    {
                        let p = to_stroke_point(pt, &s, s.time_ms.wrapping_sub(a.start_ms));
                        self.extend_stroke(p);
                    }
                    if s.phase != PenPhase::Move {
                        self.zoom_commit_stroke();
                    }
                }
                PenPhase::Hover => {
                    // Schweben = kein Kontakt: ein Seitentasten-Werkzeug endet spätestens hier.
                    self.barrel.hover();
                    self.laser.hover = Some(screen);
                }
                PenPhase::Leave => {
                    self.barrel.up(s.pointer_id);
                    self.laser.hover = None;
                }
            }
            self.eraser_hover =
                (eraser_cursor && s.phase != PenPhase::Leave && canvas_rect.contains(screen))
                    .then_some(screen);
            self.hover_recv = self.eraser_hover.map(|_| s.received);
        }
    }

    /// Stift setzt mit gedrückter Seitentaste auf: Lasso, Radierer oder
    /// Textmarker nur für diesen Strich (siehe [`barrel`]). Bewegung und
    /// Absetzen laufen über die Zeiger-ID wie bei den normalen Werkzeugen.
    fn barrel_down(
        &mut self,
        tool: barrel::BarrelTool,
        canvas_rect: Rect,
        slots: &[PageSlot],
        screen: Pos2,
        s: &PenSample,
    ) {
        let source = InputSource::NativePen;
        self.commit_text();
        match tool {
            barrel::BarrelTool::Lasso => {
                self.lasso_down(canvas_rect, slots, screen, source, s.pointer_id);
            }
            barrel::BarrelTool::Eraser => {
                self.floating_selection_down(
                    canvas_rect,
                    slots,
                    screen,
                    source,
                    s.pointer_id,
                    false,
                );
                if let Some((page, pt)) = self.tab.camera.hit_page(canvas_rect, slots, screen) {
                    self.begin_erase(page, source, s.pointer_id, pt, s.received);
                }
            }
            barrel::BarrelTool::Action(_) => {}
            barrel::BarrelTool::Highlighter | barrel::BarrelTool::Color(_) => {
                // Lineal anfassen und verschieben wie mit dem normalen Stift.
                if self.ruler_down(canvas_rect, screen, source, u64::from(s.pointer_id)) {
                    return;
                }
                self.floating_selection_down(
                    canvas_rect,
                    slots,
                    screen,
                    source,
                    s.pointer_id,
                    false,
                );
                if let Some((page, pt)) = self.tab.camera.hit_page(canvas_rect, slots, screen) {
                    let p = to_stroke_point(pt, s, 0);
                    self.begin_stroke(page, source, s.pointer_id, s.time_ms, p);
                }
            }
        }
    }

    /// Maus, Touchpad und (auf anderen Systemen) Stift über egui.
    fn handle_pointer(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        slots: &[PageSlot],
        response: &egui::Response,
    ) {
        // Klicks, die ein Popup schließen, sollen nicht schreiben.
        let blocked = ctx.any_popup_open() || self.touch.menu.is_some();
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                egui::Event::Touch { id, phase, pos, .. } => {
                    // Finger schreiben nie: egui ahmt für den ersten Finger zusätzlich
                    // eine Maus nach, die wegen `touch_active` nichts zeichnet.
                    self.touch_active = true;
                    self.touch_event(ctx, canvas_rect, slots, response, (id.0, phase, pos));
                    self.touch_active = self.touch.any_down();
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    if pressed {
                        if blocked
                            || self.replay_active()
                            || self.touch_active
                            || self.active.is_some()
                            || self.erasing.is_some()
                            || self.lasso.is_some()
                            || !response.hovered()
                        {
                            continue;
                        }
                        if self.picking_color {
                            self.pick_color_at(canvas_rect, slots, pos);
                            continue;
                        }
                        match self.zoom_down(canvas_rect, slots, pos, InputSource::Pointer, 0) {
                            zoom_box::ZoomDown::Outside => {}
                            zoom_box::ZoomDown::Ignored => continue,
                            zoom_box::ZoomDown::Write(page, pt) => {
                                if self.wants_erase(false) {
                                    self.begin_erase(
                                        page,
                                        InputSource::Pointer,
                                        0,
                                        pt,
                                        Instant::now(),
                                    );
                                } else {
                                    let p = StrokePoint::new(pt.x, pt.y, 1.0);
                                    self.begin_stroke(page, InputSource::Pointer, 0, 0, p);
                                }
                                continue;
                            }
                        }
                        if self.floating_selection_down(
                            canvas_rect,
                            slots,
                            pos,
                            InputSource::Pointer,
                            0,
                            true,
                        ) {
                            continue;
                        }
                        if self.settings.tool != Tool::Lasso
                            && self.tap_tape(canvas_rect, slots, pos)
                        {
                            continue;
                        }
                        if self.settings.tool == Tool::Cover
                            && self.cover_down(canvas_rect, slots, pos, InputSource::Pointer, 0)
                        {
                            continue;
                        }
                        if self.settings.tool == Tool::Laser {
                            self.laser_down(canvas_rect, pos, InputSource::Pointer, 0);
                            continue;
                        }
                        if self.ruler_down(canvas_rect, pos, InputSource::Pointer, 0) {
                            continue;
                        }
                        if self.settings.tool == Tool::Lasso {
                            self.lasso_down(canvas_rect, slots, pos, InputSource::Pointer, 0);
                            continue;
                        }
                        if self.settings.tool == Tool::Text {
                            self.text_down(canvas_rect, slots, pos);
                            continue;
                        }
                        if self.settings.tool == Tool::PdfText {
                            self.pdf_text_down(canvas_rect, slots, pos, InputSource::Pointer, 0);
                            continue;
                        }
                        if let Some((page, pt)) = self.tab.camera.hit_page(canvas_rect, slots, pos)
                        {
                            if self.wants_erase(false) {
                                self.begin_erase(page, InputSource::Pointer, 0, pt, Instant::now());
                            } else {
                                self.begin_stroke(
                                    page,
                                    InputSource::Pointer,
                                    0,
                                    0,
                                    StrokePoint::new(pt.x, pt.y, 1.0),
                                );
                            }
                        }
                    } else if self
                        .active
                        .as_ref()
                        .is_some_and(|a| a.source == InputSource::Pointer)
                    {
                        self.zoom_commit_stroke();
                    } else if self
                        .erasing
                        .as_ref()
                        .is_some_and(|e| e.source == InputSource::Pointer)
                    {
                        self.end_erase();
                        self.zoom_end_writing();
                    } else if self.zoom_dragging(InputSource::Pointer, 0) {
                        self.zoom_drag_up();
                    } else if self
                        .lasso
                        .as_ref()
                        .is_some_and(|l| l.source == InputSource::Pointer)
                    {
                        self.lasso_up();
                    } else if self.cover_dragging(InputSource::Pointer, 0) {
                        self.cover_up();
                    } else if self.ruler_dragging(InputSource::Pointer, 0) {
                        self.ruler_up();
                    } else if self.laser_active(InputSource::Pointer, 0) {
                        self.laser_up();
                    } else if self.pdf_text_dragging(InputSource::Pointer, 0) {
                        self.pdf_text_up();
                    }
                }
                egui::Event::PointerButton {
                    button,
                    pressed: true,
                    ..
                } if !blocked && !self.touch_active && response.hovered() => {
                    if let Some(b) = crate::buttons::Button::from_pointer(button) {
                        self.mouse_button(ctx, b);
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if self.zoom_dragging(InputSource::Pointer, 0) {
                        self.zoom_drag_move(canvas_rect, slots, pos);
                        continue;
                    }
                    if self.cover_dragging(InputSource::Pointer, 0) {
                        self.cover_move(canvas_rect, slots, pos);
                        continue;
                    }
                    if self.laser_active(InputSource::Pointer, 0) {
                        self.laser_move(canvas_rect, pos);
                        continue;
                    }
                    if self.pdf_text_dragging(InputSource::Pointer, 0) {
                        self.pdf_text_move(canvas_rect, slots, pos);
                        continue;
                    }
                    if self.ruler_dragging(InputSource::Pointer, 0) {
                        self.ruler_move(canvas_rect, pos);
                        continue;
                    }
                    if self
                        .lasso
                        .as_ref()
                        .is_some_and(|l| l.source == InputSource::Pointer)
                    {
                        if let Some(slot) = self.lasso_page().and_then(|p| slots.get(p)) {
                            let pt = self.tab.camera.page_point(canvas_rect, slot, pos);
                            self.lasso_move(pt);
                        }
                        continue;
                    }
                    if let Some(e) = &self.erasing
                        && e.source == InputSource::Pointer
                    {
                        let zoomed = self.zoom_point(InputSource::Pointer, 0, pos);
                        if let Some(pt) = zoomed.or_else(|| {
                            let slot = slots.get(e.page)?;
                            Some(self.tab.camera.page_point(canvas_rect, slot, pos))
                        }) {
                            self.erase_to(pt, Instant::now());
                        }
                        continue;
                    }
                    let Some(a) = &self.active else { continue };
                    if a.source != InputSource::Pointer {
                        continue;
                    }
                    let zoomed = self.zoom_point(InputSource::Pointer, 0, pos);
                    if let Some(pt) = zoomed.or_else(|| {
                        let slot = slots.get(a.page)?;
                        Some(self.tab.camera.page_point(canvas_rect, slot, pos))
                    }) {
                        let mut p = StrokePoint::new(pt.x, pt.y, 1.0);
                        p.t_ms = u32::try_from(a.started.elapsed().as_millis()).unwrap_or(u32::MAX);
                        self.extend_stroke(p);
                    }
                }
                egui::Event::PointerGone => {
                    if self.cover_dragging(InputSource::Pointer, 0) {
                        self.cover_up();
                    }
                    if self.laser_active(InputSource::Pointer, 0) {
                        self.laser_up();
                    }
                    if self.pdf_text_dragging(InputSource::Pointer, 0) {
                        self.pdf_text_up();
                    }
                    if self
                        .lasso
                        .as_ref()
                        .is_some_and(|l| l.source == InputSource::Pointer)
                    {
                        self.lasso_up();
                    }
                    if self
                        .active
                        .as_ref()
                        .is_some_and(|a| a.source == InputSource::Pointer)
                    {
                        self.zoom_commit_stroke();
                    }
                    if self
                        .erasing
                        .as_ref()
                        .is_some_and(|e| e.source == InputSource::Pointer)
                    {
                        self.end_erase();
                        self.zoom_end_writing();
                    }
                }
                _ => {}
            }
        }

        // Radierer-Cursor und Laserpunkt für die Maus.
        if self.pen.is_none() || !self.pen.as_ref().is_some_and(PenInput::pen_in_range) {
            self.laser.hover = response.hover_pos();
            self.eraser_hover = if self.settings.tool == Tool::Eraser {
                response.hover_pos()
            } else {
                None
            };
        }
    }

    fn handle_navigation(
        &mut self,
        ctx: &egui::Context,
        canvas_rect: Rect,
        response: &egui::Response,
    ) {
        if !response.contains_pointer() && !self.touch_active {
            return;
        }
        let (zoom, scroll, hover, multi) = ctx.input(|i| {
            (
                i.zoom_delta(),
                i.smooth_scroll_delta(),
                i.pointer.hover_pos(),
                i.multi_touch(),
            )
        });
        // Finger zoomen und verschieben über die eigene Gestenerkennung
        // (`touch`); egui-eigenes Multi-Touch nicht zusätzlich anwenden.
        let fingers = self.touch.any_down() || multi.is_some();
        if !fingers && (zoom - 1.0).abs() > f32::EPSILON {
            let anchor = hover.unwrap_or(canvas_rect.center());
            self.tab.camera.zoom_around(canvas_rect, anchor, zoom);
        }
        self.tab.camera.offset += scroll;
    }

    // ---------------------------------------------------------------- Darstellung

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let canvas_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(canvas_rect, Sense::click_and_drag());
        self.last_canvas = canvas_rect;
        let slots = self.tab.slots();
        let doc_size = canvas::document_size(&slots);

        if self.tab.needs_fit && canvas_rect.width() > 0.0 {
            self.tab.camera.fit_width(canvas_rect, doc_size);
            self.tab.needs_fit = false;
        }
        if let Some(to) = self.tab.zoom_to.take() {
            let page = slots
                .get(self.tab.current_page)
                .map_or(Vec2::ZERO, |s| s.rect.size());
            self.tab.camera.zoom_to(canvas_rect, doc_size, page, to);
            if to == canvas::ZoomTo::Page {
                self.tab.scroll_target = Some(self.tab.current_page);
            }
        }
        self.present_fit(canvas_rect, &slots);

        self.handle_native_pen(&ctx, canvas_rect, &slots);
        self.handle_pointer(&ctx, canvas_rect, &slots, &response);
        self.replay_tick(&ctx);
        if let Some(wait) = self.check_shape_hold() {
            ctx.request_repaint_after(wait);
        }
        self.handle_navigation(&ctx, canvas_rect, &response);
        if let Some(target) = self.tab.scroll_target.take()
            && let Some(slot) = slots.get(target)
        {
            self.tab.camera.offset.y = canvas::PAGE_GAP * 0.5 * self.tab.camera.zoom
                - slot.rect.min.y * self.tab.camera.zoom;
            self.reveal_slot_x(canvas_rect, slot);
        }
        // Endlos-Seiten wachsen, wenn die Ansicht ihr Ende erreicht (unendliches Scrollen).
        let view_bottom = self
            .tab
            .camera
            .screen_to_doc(canvas_rect, canvas_rect.max)
            .y;
        let mut grown = false;
        for slot in &slots {
            if slot.rect.max.y < view_bottom - slot.rect.height() || slot.rect.min.y > view_bottom {
                continue;
            }
            // Erst lesend prüfen: ein Schreibzugriff würde eine Seite, die der
            // laufende Speichervorgang noch hält, unnötig kopieren.
            if let Some(page) = self.tab.doc.pages.get(slot.index)
                && matches!(page.size, ink_core::PageSize::Endless { .. })
                && view_bottom - slot.rect.min.y >= page.size.dimensions().1 * 0.75
                && let Some(size) = pages::endless_growth(
                    page,
                    pages::content_bottom(page),
                    Some(view_bottom - slot.rect.min.y),
                )
                && let Some(page) = self.tab.doc.pages.get_mut(slot.index)
            {
                page.size = size;
                grown = true;
            }
        }
        if grown {
            self.tab.dirty = true;
            ctx.request_repaint();
        }
        // Begrenzen; nach Fingergesten mit Schwung und Gummiband.
        self.touch_frame(&ctx, canvas_rect, &slots);
        self.page_scroller_ui(&ctx, canvas_rect, &slots);
        // Aktuelle Seite: die Seite in der Mitte der Ansicht (bzw. die nächstgelegene).
        let center = self
            .tab
            .camera
            .screen_to_doc(canvas_rect, canvas_rect.center());
        if let Some(index) = canvas::nearest_page(&slots, center) {
            self.tab.current_page = index;
        }

        let painter = ui.painter_at(canvas_rect);
        painter.rect_filled(canvas_rect, 0.0, crate::theme::palette(&ctx).desk);

        // Replay: gespeicherte Striche der Seite durch den Wiedergabestand ersetzen.
        let replay_page = self.replay_page();
        let mut replay_draw = self.replay_draw(&slots);
        let mut pages = Vec::new();
        for slot in &slots {
            let screen = Rect::from_min_max(
                self.tab.camera.doc_to_screen(canvas_rect, slot.rect.min),
                self.tab.camera.doc_to_screen(canvas_rect, slot.rect.max),
            );
            if !screen.intersects(canvas_rect) {
                continue;
            }
            let Some(page) = self.tab.doc.pages.get(slot.index) else {
                continue;
            };
            let paper = page.background.paper_color();
            painter.rect_filled(
                screen.translate(Vec2::new(2.0, 3.0)),
                2.0,
                Color32::from_black_alpha(60),
            );
            painter.rect_filled(screen, 0.0, Color32::from_rgb(paper.r, paper.g, paper.b));
            self.pdf.paint_page(
                &painter,
                &self.tab.doc,
                page,
                crate::pdf_view::OnScreen {
                    screen,
                    clip: canvas_rect,
                    zoom: self.tab.camera.zoom,
                    ppp: ctx.pixels_per_point(),
                    priority: 0,
                },
            );
            let visible = screen.intersect(canvas_rect);
            let (w, h) = page.size.dimensions();
            let to_page = |p: Pos2| {
                Point::new(
                    (p.x - screen.min.x) / self.tab.camera.zoom,
                    (p.y - screen.min.y) / self.tab.camera.zoom,
                )
            };
            crate::pages_ui::paint_paper(
                &painter,
                page.background.template(),
                (w, h),
                screen,
                ink_core::Rect::new(to_page(visible.min), to_page(visible.max)),
            );
            {
                let (origin, z) = (screen.min, self.tab.camera.zoom);
                self.images
                    .paint_page(&painter, &self.tab.doc, page, |p: Point| {
                        Pos2::new(origin.x + p.x * z, origin.y + p.y * z)
                    });
            }
            for (active, r) in self.pdf.hits_on(slot.index) {
                let z = self.tab.camera.zoom;
                let rect = Rect::from_min_max(
                    Pos2::new(screen.min.x + r[0] * z, screen.min.y + r[1] * z),
                    Pos2::new(screen.min.x + r[2] * z, screen.min.y + r[3] * z),
                )
                .expand(1.5);
                let fill = if active {
                    Color32::from_rgba_unmultiplied(255, 140, 0, 110)
                } else {
                    Color32::from_rgba_unmultiplied(255, 220, 0, 90)
                };
                painter.rect_filled(rect, 2.0, fill);
            }
            let chunks = match &mut replay_draw {
                Some((c, _)) if replay_page == Some(slot.index) => std::mem::take(c),
                _ => self.page_chunks(slot.index),
            };
            pages.push(PageDraw {
                chunks,
                view: PageView {
                    origin: self.tab.camera.page_origin_in_canvas(slot),
                    zoom: self.tab.camera.zoom,
                },
            });
        }

        let wet = self.active.as_ref().and_then(|a| {
            let slot = slots.get(a.page)?;
            let mut mesh = LayeredMesh::default();
            tessellate::tessellate_stroke(&mut mesh, &a.stroke, TessOptions::default());
            // Abstand zwischen geglättetem Punkt und Stiftspitze sichtbar überbrücken.
            if a.shape.is_none()
                && ink_core::line_style::is_plain(&a.stroke.style)
                && let Some(last) = a.stroke.points.last()
            {
                tessellate::tessellate_points(
                    &mut mesh,
                    &[*last, a.last_raw],
                    &a.stroke.style,
                    TessOptions::default(),
                );
            }
            Some((
                Arc::new(mesh),
                PageView {
                    origin: self.tab.camera.page_origin_in_canvas(slot),
                    zoom: self.tab.camera.zoom,
                },
            ))
        });
        // Replay: der entstehende Strich der Wiedergabe (kein eigener Strich aktiv).
        let wet = replay_draw.and_then(|(_, w)| w).or(wet);
        // Die Zoom-Box zeigt denselben entstehenden Strich (nicht doppelt tessellieren).
        let zoom_wet = self
            .active
            .as_ref()
            .zip(wet.as_ref())
            .map(|(a, (m, _))| (a.page, Arc::clone(m)));

        if self.renderer_ok {
            let frame = CanvasFrame {
                surface: 0,
                frame_nr: ctx.cumulative_pass_nr(),
                canvas_size: [canvas_rect.width(), canvas_rect.height()],
                pages,
                wet,
                prepared_at: self.latency.as_ref().map(|l| Arc::clone(&l.stamp)),
            };
            painter.add(frame.into_paint_callback(canvas_rect));
        } else {
            painter.text(
                canvas_rect.center(),
                egui::Align2::CENTER_CENTER,
                "GPU-Renderer nicht verfügbar",
                egui::FontId::proportional(18.0),
                ui.visuals().error_fg_color,
            );
        }
        // Text liegt über der Handschrift.
        let skip = self.editing_text_id();
        for slot in &slots {
            let z = self.tab.camera.zoom;
            let origin = self.tab.camera.doc_to_screen(canvas_rect, slot.rect.min);
            // Nur sichtbare Seiten (sonst liefe jeder Frame über alle Elemente aller Seiten).
            let screen = Rect::from_min_max(
                origin,
                self.tab.camera.doc_to_screen(canvas_rect, slot.rect.max),
            );
            if !screen.intersects(canvas_rect) {
                continue;
            }
            let Some(page) = self.tab.doc.pages.get(slot.index) else {
                continue;
            };
            text::paint_page_text(
                &painter,
                page,
                z,
                skip,
                Some(&self.revealed_tapes),
                |p: Point| Pos2::new(origin.x + p.x * z, origin.y + p.y * z),
            );
        }
        self.bottom.add(&ctx, canvas_rect.max.y);
        if self.zoom_box.is_some() {
            let panel = zoom_box::panel_rect(canvas_rect);
            self.bottom.add(&ctx, panel.min.y);
        }
        self.cover_overlay(&ctx, &painter, canvas_rect, &slots);
        self.ruler_overlay(&painter, canvas_rect);
        self.measure_ui(&ctx, &painter, canvas_rect, &slots);
        self.lasso_overlay(&painter, canvas_rect, &slots);
        self.link_badges(&painter, canvas_rect, &slots);
        self.text_overlay(&ctx, canvas_rect, &slots);
        self.pdf_text_overlay(&ctx, &painter, canvas_rect, &slots);
        self.writing_guide_overlay(&ctx, &painter, canvas_rect, &slots);
        self.laser_overlay(&ctx, &painter, canvas_rect);
        self.replay_bar(&ctx, canvas_rect);
        self.zoom_box_ui(&ctx, &painter, canvas_rect, &slots, zoom_wet);
        self.pen_hover_preview(&painter, canvas_rect);
        if self.settings.perf_overlay {
            self.perf_overlay(&ctx, &painter, canvas_rect);
        }
        self.eraser_preview(&ctx, canvas_rect);
        self.touch_hold_overlay(&ctx, &painter);
        self.touch_menu_ui(&ctx, canvas_rect);
        self.float_doc_ui(&ctx, canvas_rect);
    }

    /// Leistungsanzeige: FPS, Frame-Zeiten, Eingabe-Latenz und Speicher.
    fn perf_overlay(&mut self, ctx: &egui::Context, painter: &egui::Painter, canvas_rect: Rect) {
        let now = Instant::now();
        if let Some(start) = self.debug.frame_start {
            self.debug.last_cpu_ms = now.duration_since(start).as_secs_f32() * 1000.0;
        }
        if self
            .debug
            .memory
            .is_none_or(|(_, t)| now.duration_since(t) > Duration::from_secs(1))
            && let Some(b) = ink_input::memory::process_memory_bytes()
        {
            self.debug.memory = Some((b, now));
        }
        let frames = &self.debug.frames;
        let fps = frames.len();
        let avg = if frames.is_empty() {
            0.0
        } else {
            frames.iter().map(|(_, ms)| ms).sum::<f32>() / frames.len() as f32
        };
        let max = frames.iter().map(|(_, ms)| *ms).fold(0.0, f32::max);
        let mut text = format!("{fps} FPS · Rechenzeit/Frame Ø {avg:.1} ms, max {max:.1} ms");
        if let Some(age) = self.debug.input_age_ms {
            text.push_str(&format!(" · Eingabe→Frame {age:.1} ms"));
        }
        if let Some((b, _)) = self.debug.memory {
            text.push_str(&format!(" · Speicher {:.0} MB", b as f64 / 1_048_576.0));
        }
        let font = egui::FontId::monospace(12.0);
        let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
        let pos = canvas_rect.right_bottom() - galley.size() - egui::vec2(16.0, 16.0);
        let bg = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(10.0, 6.0));
        painter.rect_filled(bg, 10.0, Color32::from_black_alpha(170));
        painter.galley(pos, galley, Color32::WHITE);
        // Anzeige aktuell halten, auch ohne Eingabe.
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    /// Stift-Vorschau beim Schweben: Punkt in Strichbreite und Farbe an der
    /// Stiftspitze, bevor sie das Display berührt. Nur Darstellung, kein Einfluss
    /// auf den Schreibpfad.
    fn pen_hover_preview(&self, painter: &egui::Painter, canvas_rect: Rect) {
        if !self.settings.pen_hover_preview
            || self.settings.tool != Tool::Pen
            || self.active.is_some()
            || self.erasing.is_some()
        {
            return;
        }
        let Some(h) = self.laser.hover.filter(|h| canvas_rect.contains(*h)) else {
            return;
        };
        let style = self.settings.active_style();
        let c = style.color;
        let d = (style.width * self.tab.camera.zoom).clamp(2.0, 120.0);
        let color = Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a);
        painter.circle_filled(h, d * 0.5, color.gamma_multiply(0.55));
        painter.circle_stroke(
            h,
            d * 0.5 + 1.0,
            egui::Stroke::new(1.0, Color32::from_white_alpha(170)),
        );
        painter.circle_stroke(
            h,
            d * 0.5 + 2.0,
            egui::Stroke::new(1.0, Color32::from_black_alpha(60)),
        );
    }

    /// Radierer-Vorschau, je nach Einstellung:
    /// - Systemzeiger: runder Mauszeiger, vom Betriebssystem gezeichnet.
    /// - Overlay: Kreis in eigener Ebene, mit der allerneuesten Stiftposition
    ///   (unmittelbar vor dem Zeichnen abgefragt, nicht nur die des Frame-Anfangs).
    /// - Overlay + Vorhersage: zusätzlich um die Stiftgeschwindigkeit × Vorlaufzeit
    ///   verschoben, um die Darstellungslatenz auszugleichen.
    ///
    /// Während der Stift radiert (Kontakt), wird immer das Overlay genutzt,
    /// ohne Vorhersage, damit Kreis und radierte Stelle übereinstimmen.
    fn eraser_preview(&mut self, ctx: &egui::Context, canvas_rect: Rect) {
        let ppp = ctx.pixels_per_point();
        let mut pos = self.eraser_hover.filter(|p| canvas_rect.contains(*p));
        let mut used_recv = self.hover_recv;
        let pen_contact = self
            .erasing
            .as_ref()
            .is_some_and(|e| e.source == InputSource::NativePen);
        // Allerneueste Stiftposition (kann nach dem Abholen am Frame-Anfang eingetroffen sein).
        if pos.is_some()
            && let Some(pen) = &self.pen
            && let Some(latest) = pen.latest()
            && matches!(latest.phase, PenPhase::Hover | PenPhase::Move)
            && used_recv.is_none_or(|r| latest.received > r)
        {
            let p = Pos2::new(latest.pos_px[0] / ppp, latest.pos_px[1] / ppp);
            if canvas_rect.contains(p) {
                pos = Some(p);
                used_recv = Some(latest.received);
                self.track_pen(latest.time_ms, latest.pos_px);
            }
        }
        let mode = self.settings.preview;
        // Vorhersage nur beim Schweben (beim Radieren soll der Kreis zur Lücke passen).
        if mode == PreviewMode::Prognose
            && !pen_contact
            && let Some(p) = pos
            && let Some(v) = self.pen_velocity()
        {
            let lead = self.settings.predict_ms.clamp(0.0, 60.0);
            let mut d = Vec2::new(v[0], v[1]) * lead / ppp;
            // Höchstens 80 physische Pixel voraus (aus der Messung: bester Kompromiss).
            let max = 80.0 / ppp;
            if d.length() > max {
                d = d.normalized() * max;
            }
            pos = Some(p + d).filter(|q| canvas_rect.contains(*q)).or(pos);
        }
        // Ruht der Stift, kommen keine neuen Punkte: hier weiterlaufen lassen, damit
        // ein gewachsener Radierer wieder schrumpft.
        if let Some(e) = self.erasing.as_ref().filter(|e| e.rub.grown()) {
            self.track_rub(e.at, Instant::now());
            ctx.request_repaint();
        }
        let diameter_pt = (self.eraser_diameter() / self.units_per_screen_pt()).max(4.0);
        let mut overlay = pos.is_some();
        if let Some(pen) = &self.pen {
            let cursor = match pos {
                None => PenCursor::Default,
                Some(_) if pen_contact || mode != PreviewMode::System => PenCursor::Hidden,
                Some(_) => {
                    let px = (diameter_pt * ppp).round();
                    PenCursor::Circle {
                        diameter_px: px.clamp(1.0, u32::MAX as f32) as u32,
                    }
                }
            };
            if pen.set_cursor(cursor) {
                overlay = pos.is_some() && cursor == PenCursor::Hidden;
            } else {
                // Kreis zu groß für einen Systemzeiger: ausblenden und selbst zeichnen.
                pen.set_cursor(PenCursor::Hidden);
            }
        }
        self.debug.native_cursor = pos.is_some() && !overlay;
        if let Some(log) = &mut self.latency {
            let (seen, applied, state) = self
                .pen
                .as_ref()
                .map_or((0, 0, None), PenInput::cursor_diagnostics);
            let cursor = match state {
                Some((show, suppressed)) => format!(
                    "zeiger:{}{} setcursor:{seen}/{applied}",
                    if show { "sichtbar" } else { "unsichtbar" },
                    if suppressed { ",unterdrückt" } else { "" }
                ),
                None => "zeiger:- ".to_owned(),
            };
            let label = if pos.is_none() {
                "keine"
            } else if overlay {
                if mode == PreviewMode::Prognose && !pen_contact {
                    "overlay+vorhersage"
                } else {
                    "overlay"
                }
            } else {
                "systemzeiger"
            };
            log.frame(
                used_recv,
                label,
                pos.map(|p| [p.x * ppp, p.y * ppp]),
                &cursor,
            );
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let Some(pos) = pos.filter(|_| overlay) else {
            return;
        };
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique("radierer-vorschau"),
            ))
            .with_clip_rect(canvas_rect);
        let r = diameter_pt * 0.5;
        painter.circle_filled(pos, r, Color32::from_white_alpha(40));
        painter.circle_stroke(pos, r, egui::Stroke::new(1.5, Color32::from_gray(60)));
        painter.circle_stroke(
            pos,
            (r - 1.5).max(0.5),
            egui::Stroke::new(1.0, Color32::from_white_alpha(200)),
        );
    }

    /// Merkt sich die letzten Stiftpositionen (für die Geschwindigkeit).
    fn track_pen(&mut self, time_ms: u32, pos_px: [f32; 2]) {
        if self
            .pen_track
            .back()
            .is_some_and(|&(t, p)| t == time_ms && p == pos_px)
        {
            return;
        }
        self.pen_track.push_back((time_ms, pos_px));
        while self
            .pen_track
            .front()
            .is_some_and(|&(t, _)| time_ms.wrapping_sub(t) > 50)
        {
            self.pen_track.pop_front();
        }
    }

    /// Geschwindigkeit in physischen Pixeln pro ms über die letzten ~50 ms.
    fn pen_velocity(&self) -> Option<[f32; 2]> {
        let &(t0, p0) = self.pen_track.front()?;
        let &(t1, p1) = self.pen_track.back()?;
        let dt = t1.wrapping_sub(t0);
        if !(8..=200).contains(&dt) {
            return None;
        }
        let dt = dt as f32;
        Some([(p1[0] - p0[0]) / dt, (p1[1] - p0[1]) / dt])
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use crate::shortcuts::Action;
        use egui::{Key, KeyboardShortcut, Modifiers};
        // Beim Belegen eines Kürzels in den Einstellungen gehört die Tastatur dem Dialog.
        if self
            .settings_dialog
            .as_ref()
            .is_some_and(|d| d.capturing.is_some())
        {
            return;
        }
        self.selection_shortcuts(ctx);
        let typing = ctx.memory(|m| m.focused().is_some());
        // Längere Kombinationen zuerst, sonst gewinnt Strg+S vor Strg+Umschalt+S.
        let mut fired = Vec::new();
        for (action, b) in crate::shortcuts::resolved(&self.settings.shortcuts) {
            if typing && b.weight() == 0 {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&b.shortcut())) {
                fired.push(action);
            }
        }
        // Strg+Umschalt+Z bleibt zusätzlich „Wiederholen“, solange es frei ist.
        let redo_alt =
            crate::shortcuts::Binding::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
        if !crate::shortcuts::resolved(&self.settings.shortcuts)
            .iter()
            .any(|(_, b)| *b == redo_alt)
            && ctx.input_mut(|i| i.consume_shortcut(&redo_alt.shortcut()))
        {
            fired.push(Action::Redo);
        }
        for action in fired {
            self.run_action(ctx, action);
        }
        let next = ctx
            .input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)));
        let prev = ctx.input_mut(|i| {
            i.consume_shortcut(&KeyboardShortcut::new(
                Modifiers::CTRL | Modifiers::SHIFT,
                Key::Tab,
            ))
        });
        if (next || prev) && !self.tabs.is_empty() {
            let n = self.tabs.len();
            let cur = self.active_tab.unwrap_or(0);
            let i = if prev {
                (cur + n - 1) % n
            } else {
                (cur + 1) % n
            };
            self.activate(i);
        }
    }

    /// Belegte Maustaste über der Schreibfläche gedrückt (siehe [`crate::buttons`]).
    fn mouse_button(&mut self, ctx: &egui::Context, button: crate::buttons::Button) {
        use crate::buttons::MouseEffect;
        match crate::buttons::mouse_effect(self.settings.buttons.get(button)) {
            MouseEffect::None => {}
            MouseEffect::Run(action) => self.run_action(ctx, action),
            MouseEffect::Highlighter => {
                self.settings.active_pen = ink_core::PenKind::Highlighter;
                self.set_tool(Tool::Pen);
                self.settings_changed();
            }
            MouseEffect::Color(c) => {
                self.settings.set_pen_color(c);
                self.set_tool(Tool::Pen);
                self.settings_changed();
            }
        }
    }

    /// Führt eine per Tastenkürzel ausgelöste Aktion aus.
    fn run_action(&mut self, ctx: &egui::Context, action: crate::shortcuts::Action) {
        use crate::shortcuts::Action;
        let in_note = !self.show_library && !self.tab.is_placeholder();
        match action {
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Save => {
                self.save(false);
            }
            Action::SaveAs => {
                self.save(true);
            }
            Action::Open => self.request(ctx, PendingAction::Open),
            Action::New => self.request(ctx, PendingAction::New),
            Action::CloseTab => {
                if let Some(a) = self.active_tab
                    && in_note
                {
                    self.close_tab(a);
                }
            }
            Action::FitWidth => self.tab.zoom_to = Some(canvas::ZoomTo::Width),
            Action::Present => {
                if in_note || self.presenting() {
                    self.toggle_presentation(ctx);
                }
            }
            Action::Focus => {
                if in_note || self.focus_mode {
                    self.focus_mode = !self.focus_mode;
                }
            }
            Action::Sidebar => {
                self.settings.show_sidebar = !self.settings.show_sidebar;
                self.settings_changed();
            }
            Action::Pen => self.set_tool(Tool::Pen),
            Action::Eraser => self.set_tool(Tool::Eraser),
            Action::Lasso => self.set_tool(Tool::Lasso),
            Action::Text => self.set_tool(Tool::Text),
            Action::Laser => self.set_tool(Tool::Laser),
            Action::Palette => self.open_palette(),
            Action::ScreenSnip => self.open_snipping_tool(),
            Action::Ruler => {
                if in_note {
                    self.toggle_ruler();
                }
            }
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = if self.show_library || self.tab.is_placeholder() {
            "Bibliothek – Schreibapp".to_owned()
        } else {
            format!(
                "{}{} – Schreibapp",
                if self.tab.dirty { "• " } else { "" },
                self.tab.title()
            )
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    pub(crate) fn active_points(&self) -> usize {
        self.active.as_ref().map_or(0, |a| a.stroke.points.len())
    }
}

/// Anzahl mit passender Ein- oder Mehrzahl: „1 Seite“, „2 Seiten“.
fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn file_name_of(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(fallback)
        .to_owned()
}

fn to_stroke_point(pt: ink_core::Point, s: &PenSample, t_ms: u32) -> StrokePoint {
    StrokePoint {
        x: pt.x,
        y: pt.y,
        pressure: s.pressure,
        tilt_x: s.tilt_x,
        tilt_y: s.tilt_y,
        t_ms,
    }
}

impl eframe::App for SchreibApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        self.debug.frame_start = Some(now);
        if let Some(prev) = self.debug.last_frame.replace(now) {
            self.debug.frame_ms = now.duration_since(prev).as_secs_f32() * 1000.0;
            let cpu = self.debug.last_cpu_ms;
            self.debug.record_frame(now, cpu);
        }

        crate::press::begin_frame(&ctx);
        self.handle_storage_events();
        self.watch_clipboard(&ctx);
        self.file_dialogs_ui(&ctx);
        if !ctx.input(|i| i.pointer.any_down()) {
            self.finish_background_preview();
        }
        for n in self.pdf.begin_frame(&ctx, &self.tab.doc) {
            match n {
                crate::pdf_view::PdfNotice::Info(m) => self.set_status(m, false),
                crate::pdf_view::PdfNotice::Error(m) => self.set_status(m, true),
                crate::pdf_view::PdfNotice::Area(result) => self.area_ready(result),
                crate::pdf_view::PdfNotice::Thumbnail(file, result) => {
                    self.library.thumbnail_ready(&ctx, &file, result);
                }
                crate::pdf_view::PdfNotice::Exported(path) => {
                    if self.print_pending.as_ref() == Some(&path) {
                        self.print_pending = None;
                        if path.exists() {
                            match open_with_system(&path) {
                                Ok(()) => self.set_status(
                                    "Druckansicht geöffnet – dort mit Strg+P drucken",
                                    false,
                                ),
                                Err(e) => self.set_status(
                                    format!("PDF-Ansicht ließ sich nicht öffnen: {e}"),
                                    true,
                                ),
                            }
                        }
                    }
                }
            }
        }
        self.shortcuts(&ctx);
        self.images.poll(&ctx);
        // Dateien ins Fenster ziehen: PDF importieren, Notiz öffnen, Bild einfügen.
        let drop_pos = ctx.input(|i| i.pointer.hover_pos());
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        // Von einem zweiten Start übergebene Dateien (Single-Instance).
        let handed: Vec<Vec<PathBuf>> = self
            .instance
            .as_ref()
            .map(crate::instance::Instance::poll)
            .unwrap_or_default();
        for paths in handed {
            self.open_paths(&paths);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        for path in dropped {
            match path
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
            {
                Some(e) if e == "pdf" || e == ink_format::EXTENSION => self.open_paths(&[path]),
                Some(e) if crate::images::EXTENSIONS.contains(&e.as_str()) => {
                    self.insert_image_file(&path, drop_pos);
                }
                _ => self.set_status(
                    "Nur PDFs, Notizen (.snote) und Bilder können hineingezogen werden",
                    true,
                ),
            }
        }

        crate::theme::sync_title_bar(&ctx, &mut self.title_theme);
        self.poll_folder_backup(&ctx);
        self.poll_loading(&ctx);
        self.poll_outside(&ctx);
        self.save_on_leave(&ctx);
        if self.picking_color {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.picking_color = false;
                self.set_status("Pipette abgebrochen", false);
            }
        }
        self.presentation_keys(&ctx);
        if self.presenting() && (self.show_library || self.tab.is_placeholder()) {
            self.toggle_presentation(&ctx);
        }
        if self.presenting() {
            let pal = crate::theme::palette(&ctx);
            egui::Panel::top("praesentation")
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(pal.desk)
                        .inner_margin(egui::Margin::symmetric(10, 6)),
                )
                .show(ui, |ui| {
                    crate::theme::float_frame(pal)
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| crate::toolbar::presentation_bar(self, ui));
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| self.canvas(ui));
            self.pdf.end_frame();
            self.autosave(&ctx);
            self.update_title(&ctx);
            self.flush_settings(false);
            return;
        }

        let pal = crate::theme::palette(&ctx);
        let focus = self.focus_mode && !self.show_library && !self.tab.is_placeholder();
        if focus
            && ctx.memory(|m| m.focused().is_none())
            && !self.has_selection()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.focus_mode = false;
        }
        if !focus {
            egui::Panel::top("tabs")
                .show_separator_line(false)
                .frame(
                    egui::Frame::new()
                        .fill(pal.tab_bar)
                        .inner_margin(egui::Margin {
                            left: 10,
                            right: 10,
                            top: 8,
                            bottom: 4,
                        }),
                )
                .show(ui, |ui| crate::toolbar::tab_bar(self, ui));
        }
        if self.settings.show_diagnostics {
            egui::Panel::bottom("status").show(ui, |ui| crate::toolbar::status_bar(self, ui));
        }
        // Die Meldung steht über den Leisten des letzten Bilds; danach neu stapeln.
        crate::toolbar::toast(self, &ctx);
        self.bottom.clear();
        self.template_dialog_ui(&ctx);
        self.sticker_draft_ui(&ctx);
        self.settings_dialog_ui(&ctx);
        self.palette_ui(&ctx);
        if self.show_library || self.tab.is_placeholder() {
            self.show_library = true;
            // Stift wirkt in der Bibliothek wie eine Maus; nichts aufstauen.
            if let Some(pen) = &self.pen {
                pen.set_capture_rect(None);
                pen.drain().for_each(drop);
            }
            self.eraser_hover = None;
            egui::CentralPanel::default().show(ui, |ui| crate::library::library_ui(self, ui));
        } else {
            // Schwebend: Leiste als abgerundete Fläche mit Schatten über dem Tisch.
            // Sie liegt trotzdem in einem eigenen Streifen über der Schreibfläche,
            // damit der Stift-Capture sie nie verdeckt.
            self.follow_orientation(ui.ctx());
            let floating = self.settings.floating_toolbar;
            let outer = if floating {
                egui::Frame::new()
                    .fill(pal.desk)
                    .inner_margin(egui::Margin {
                        left: 10,
                        right: 10,
                        top: 4,
                        bottom: 8,
                    })
            } else {
                egui::Frame::new()
                    .fill(pal.bar)
                    .inner_margin(egui::Margin::symmetric(10, 4))
            };
            egui::Panel::top("toolbar")
                .show_separator_line(false)
                .frame(outer)
                .show(ui, |ui| {
                    if floating {
                        crate::theme::float_frame(pal)
                            .inner_margin(egui::Margin::symmetric(8, 2))
                            .show(ui, |ui| crate::toolbar::toolbar(self, ui));
                    } else {
                        crate::toolbar::toolbar(self, ui);
                    }
                });
            if self.settings.show_sidebar && !self.focus_mode {
                egui::Panel::left("seitenleiste")
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::new()
                            .fill(if floating { pal.desk } else { pal.sidebar })
                            .inner_margin(egui::Margin::symmetric(8, 6)),
                    )
                    .resizable(false)
                    .exact_size(crate::pages_ui::SIDEBAR_WIDTH)
                    .show(ui, |ui| crate::pages_ui::sidebar(self, ui));
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| self.canvas(ui));
        }

        self.pdf.end_frame();
        self.autosave(&ctx);
        self.update_title(&ctx);
        self.flush_settings(false);

        // Status-Meldung ausblenden bzw. gebündeltes Speichern der Einstellungen auslösen.
        if self.status.is_some() || self.settings_dirty.is_some() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn on_exit(&mut self) {
        self.shutdown();
    }
}

/// Datei mit dem Standardprogramm des Systems öffnen.
fn open_with_system(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(path).spawn().map(|_| ())
}

#[cfg(test)]
mod autosave_tests {
    use super::*;

    #[test]
    fn pdfs_are_autosaved_less_often_than_notes() {
        let pdf = autosave_timing(Some(std::path::Path::new("C:/Übung 1.PDF")));
        let note = autosave_timing(Some(std::path::Path::new("Notiz.snote")));
        assert!(pdf.0 > note.0 && pdf.1 > note.1);
        assert_eq!(autosave_timing(None), note);
    }

    #[test]
    fn autosave_happens_even_when_writing_without_pause() {
        let timing = (Duration::from_secs(2), Duration::from_secs(30));
        let s = Duration::from_secs;
        let short = Duration::from_millis(200);
        // Pause nach dem Schreiben.
        assert!(autosave_due(timing, s(2), s(5), false, false));
        assert!(!autosave_due(timing, short, s(5), false, false));
        // Dauerschreiben: die letzte Änderung ist immer frisch, trotzdem fällig.
        assert!(autosave_due(timing, short, s(30), true, false));
        // Mitten in Strich, Radieren oder Ziehen nie speichern.
        assert!(!autosave_due(timing, s(60), s(60), false, true));
    }
}
