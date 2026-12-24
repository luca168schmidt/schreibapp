//! App-Einstellungen: Stifte, Favoriten-Farben, Presets, Glättung.
//!
//! Gespeichert als JSON im Konfigurationsordner des Systems
//! (Windows: `%APPDATA%\Schreibapp\config\settings.json`).

use ink_core::eraser::{EraserFilter, EraserMode};
use ink_core::tip::TipShape;
use ink_core::{PenKind, Rgba, StrokeStyle};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Stiftfarben, die jeder von Anfang an hat. Sie lassen sich nicht löschen.
pub const STANDARD_COLORS: [Rgba; 5] = [
    Rgba::rgb(0x1B, 0x2A, 0x49),
    Rgba::rgb(0x12, 0x3E, 0x9C),
    Rgba::rgb(0xC6, 0x28, 0x28),
    Rgba::rgb(0x2E, 0x7D, 0x32),
    Rgba::BLACK,
];

/// Ist das eine Standardfarbe (unabhängig von der Deckkraft)?
pub fn is_standard_color(c: Rgba) -> bool {
    STANDARD_COLORS
        .iter()
        .any(|s| (s.r, s.g, s.b) == (c.r, c.g, c.b))
}

/// Ein gespeicherter Stift (Typ, Farbe, Breite, Drucksensitivität, Glättung, Spitze).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub style: StrokeStyle,
    /// Fehlt bei Presets aus älteren Versionen.
    #[serde(default)]
    pub extra: Option<PenExtra>,
}

/// Einstellungen je Stifttyp, die nicht im Strich gespeichert werden.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PenExtra {
    pub pen: PenKind,
    /// Glättung `0..=1`.
    pub smoothing: f32,
    pub tip: TipShape,
    /// Gerade-Linie-Stift: jeder Strich wird eine gerade Linie.
    pub straight: bool,
    /// Kurven-Stift: jeder Strich wird eine anpassbare Kurve (Spline).
    pub curve: bool,
    /// Füllung erkannter geschlossener Formen.
    pub fill: ink_core::fill::FillPattern,
    /// Deckkraft der Füllung `0..=1`.
    pub fill_opacity: f32,
}

impl Default for PenExtra {
    fn default() -> Self {
        Self {
            pen: PenKind::Fountain,
            smoothing: 0.4,
            tip: TipShape::Round,
            straight: false,
            curve: false,
            fill: ink_core::fill::FillPattern::None,
            fill_opacity: 0.35,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Zuletzt benutzte Einstellung je Stifttyp.
    pub pens: Vec<StrokeStyle>,
    pub active_pen: PenKind,
    /// Glättung `0..=1` aus Versionen vor der Glättung je Stift; Vorgabe für
    /// Stifttypen ohne eigenen Eintrag in `pen_extras`.
    pub smoothing: f32,
    /// Glättung und Spitzenform je Stifttyp.
    pub pen_extras: Vec<PenExtra>,
    pub favorites: Vec<Rgba>,
    pub presets: Vec<Preset>,
    pub show_diagnostics: bool,
    /// Aktives Werkzeug (Stift, Radierer, Lasso …).
    #[serde(serialize_with = "Tool::serialize_saved")]
    pub tool: Tool,
    /// Zuletzt gewählter Radiermodus (gilt auch für die Stift-Rückseite).
    pub eraser_mode: EraserMode,
    /// Lasso als Rechteck aufziehen statt freihand.
    pub lasso_rect: bool,
    /// Lasso-Modus „Platz einfügen“: alles unterhalb verschieben.
    pub lasso_space: bool,
    /// Welche Elemente das Lasso erfasst.
    pub lasso_filter: ink_core::selection::LassoFilter,
    /// Selektiver Radierer: welche Striche erfasst werden.
    pub eraser_filter: EraserFilter,
    /// Durchmesser des Radierers in Punkt.
    pub eraser_size: f32,
    /// Radierer wächst bei schnellem Hin- und Herreiben.
    pub eraser_grows: bool,
    pub scribble_enabled: bool,
    /// Empfindlichkeit der Durchstreichen-Erkennung `0..=1`.
    pub scribble_sensitivity: f32,
    /// Formerkennung: Stift am Strichende kurz halten → saubere Form.
    pub shape_enabled: bool,
    /// Toleranz der Formerkennung `0..=1` (höher = großzügiger).
    pub shape_tolerance: f32,
    /// Schriftgröße neuer Textfelder in Punkt.
    pub text_size: f32,
    /// Farbe neuer Textfelder.
    pub text_color: Rgba,
    /// Seitenleiste mit Miniaturen anzeigen.
    pub show_sidebar: bool,
    /// Art der Radierer-Vorschau.
    pub preview: PreviewMode,
    /// Vorhersage der Stiftposition in ms (nur `PreviewMode::Prognose`).
    pub predict_ms: f32,
    /// Stand der Vorschau-Abstimmung. Ältere Dateien (0) werden einmalig auf
    /// die gemessenen Werte gehoben, danach gilt die Wahl des Nutzers.
    #[serde(default)]
    pub preview_rev: u32,
    /// Speicherordner der Bibliothek (`None` = Dokumente\Schreibapp-Notizen).
    pub library_dir: Option<PathBuf>,
    /// Beim Beenden geöffnete Notizen (Reihenfolge der Tabs).
    pub open_tabs: Vec<PathBuf>,
    /// Index des aktiven Tabs in `open_tabs` (`None` = Bibliothek).
    pub active_tab: Option<usize>,
    /// Zuletzt angezeigter Ordner der Bibliothek.
    pub library_folder: Option<PathBuf>,
    /// Rotierende Backups beim Speichern anlegen.
    pub backups: bool,
    /// Stand der Oberflächen-Voreinstellungen (siehe [`UI_REV`]); fehlt er, 0.
    #[serde(default)]
    pub ui_rev: u32,
    /// Hell, Dunkel oder wie Windows.
    pub appearance: Appearance,
    /// Akzentfarbe für aktive Elemente.
    pub accent: Rgba,
    /// Werkzeugleiste als schwebende, abgerundete Leiste statt fester Kante.
    pub floating_toolbar: bool,
    /// Profile der Werkzeugleiste für Hoch-/Querformat (siehe `toolbar_profiles`).
    /// `floating_toolbar` ist jeweils der Wert des gerade geltenden Profils.
    pub toolbar_profiles: crate::toolbar_profiles::ToolbarProfiles,
    /// Stand der Profile; fehlt er (ältere Datei), 0.
    #[serde(default)]
    pub toolbar_profiles_rev: u32,
    /// Kurze Übergänge bei Menüs, Tabs und Werkzeugwahl.
    pub animations: bool,
    /// Sortierung der Bibliothek.
    pub library_sort: LibrarySort,
    /// Zuletzt geöffnet: Pfad → Unix-Sekunden (für die Sortierung).
    pub opened_at: std::collections::BTreeMap<String, u64>,
    /// Vor dem ersten Überschreiben einer fremden PDF deren Original aufheben
    /// (im App-Ordner, siehe `library::originals_dir`).
    pub keep_pdf_original: bool,
    /// Windows: im Explorer für PDFs und `.snote` anbieten (nur auf Wunsch).
    pub file_association: bool,
    /// PDF-Export: große Bilder auf ~150 dpi verkleinern (nie die Arbeitsdatei).
    pub export_shrink_images: bool,
    /// PDF-Export: Anmerkungen als bearbeitbare PDF-Anmerkungen statt eingebrannt.
    pub export_editable_annots: bool,
    /// Zuletzt in einem Dateidialog benutzter Ordner.
    pub last_dir: Option<PathBuf>,
    /// Dateistand nach dem letzten eigenen Speichern: Pfad → Stand. Weicht die
    /// Datei beim Öffnen davon ab, hat ein anderes Programm sie geändert.
    pub file_stamps: std::collections::BTreeMap<String, crate::docfile::Stamp>,
    /// Ordnerfarben in der Bibliothek: Pfad → Farbe.
    pub folder_colors: std::collections::BTreeMap<String, Rgba>,
    /// In der Bibliothek angeheftet: Pfad → Unix-Sekunden des Anheftens.
    pub pinned: std::collections::BTreeMap<String, u64>,
    /// Schlagwörter je Notiz/Ordner: Pfad → Tags.
    pub tags: std::collections::BTreeMap<String, Vec<String>>,
    /// Leistungsanzeige (FPS, Frame-Zeit, Latenz, Speicher) über der Seite.
    pub perf_overlay: bool,
    /// Textmarker-Striche automatisch gerade ziehen.
    pub highlighter_straight: bool,
    /// Handschrift-Hilfslinie beim Schreiben anzeigen.
    pub writing_guide: bool,
    /// Beim Schweben einen Punkt in Strichbreite und Farbe zeigen.
    pub pen_hover_preview: bool,
    /// Zuletzt benutzte Farben (neueste zuerst, deckend).
    pub recent_colors: Vec<Rgba>,
    /// Zuletzt benutzte Stifte (Typ, Farbe, Breite; neueste zuerst).
    pub recent_styles: Vec<StrokeStyle>,
    /// Belegung der Seitentaste des Stifts (gedrückt halten beim Aufsetzen).
    /// Nur noch für ältere Dateien: maßgeblich ist `buttons` (siehe `buttons::migrate`).
    pub barrel_button: BarrelButton,
    /// Belegung von Seitentaste und Maustasten (siehe `buttons`).
    pub buttons: crate::buttons::ButtonBindings,
    /// Stand der Tastenbelegung; fehlt er (ältere Datei), 0.
    #[serde(default)]
    pub buttons_rev: u32,
    /// Mit Win+Umschalt+S (oder dem Stiftknopf) kopierte Ausschnitte beim
    /// Zurückkehren in die App automatisch einfügen.
    pub snip_from_clipboard: bool,
    /// Gesten am PDF: Text unterstreichen/einkreisen = markieren, Rechteck
    /// oder L = Bereich als Bild kopieren (siehe `app/pdf_gesture.rs`).
    pub pdf_gestures: bool,
    /// Finger: Zwei-Finger-Tipp = Rückgängig, Drei-Finger-Tipp = Wiederholen.
    pub touch_tap_gestures: bool,
    /// Stift setzt neben einem offenen Menü auf: Menü schließen und den Strich
    /// gleich zeichnen (`false`: nur schließen).
    pub menu_outside_draws: bool,
    /// Langdruck-Menü: Aktionen in der Symbolzeile oben.
    #[serde(deserialize_with = "crate::touch_actions::de_items")]
    pub touch_menu_quick: Vec<crate::touch_actions::MenuItem>,
    /// Langdruck-Menü: ausgeblendete Aktionen.
    #[serde(deserialize_with = "crate::touch_actions::de_items")]
    pub touch_menu_hidden: Vec<crate::touch_actions::MenuItem>,
    /// Abweichungen von den Standard-Tastenkürzeln (siehe `shortcuts`).
    #[serde(deserialize_with = "crate::shortcuts::de_overrides")]
    pub shortcuts: std::collections::BTreeMap<crate::shortcuts::Action, String>,
}

/// Was die Seitentaste (Barrel-Button) des Stifts für einen Strich bewirkt.
/// Frühere Einstellung; heute nur noch zum Übernehmen (siehe `buttons`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarrelButton {
    /// Einkreisen wählt aus, danach gilt wieder das vorige Werkzeug.
    #[default]
    Lasso,
    /// Radieren im aktuellen Radiermodus.
    Eraser,
    /// Strich mit den Einstellungen des Textmarkers.
    Highlighter,
    /// Taste wird ignoriert, der Stift schreibt normal.
    Off,
}

impl BarrelButton {
    #[cfg(test)]
    pub const ALL: [Self; 4] = [Self::Lasso, Self::Eraser, Self::Highlighter, Self::Off];
}

/// Sortierung der Bibliothek (Ordner stehen immer vorn).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySort {
    #[default]
    Name,
    Modified,
    Opened,
}

impl LibrarySort {
    pub const ALL: [Self; 3] = [Self::Name, Self::Modified, Self::Opened];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Modified => "Zuletzt geändert",
            Self::Opened => "Zuletzt geöffnet",
        }
    }
}

/// Erscheinungsbild der Oberfläche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    /// Folgt der Windows-Einstellung.
    System,
    /// Standard: so, wie Luca die schlanke Oberfläche abgenommen hat.
    #[default]
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Self; 3] = [Self::Light, Self::Dark, Self::System];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Wie Windows",
            Self::Light => "Hell",
            Self::Dark => "Dunkel",
        }
    }
}

/// 1: schlanke Oberfläche – Stift-Diagnose standardmäßig aus.
pub const UI_REV: u32 = 1;

/// Vorhersage-Vorlauf, aus Lucas Latenz-Messung abgeleitet (Anzeige-Weg ≈ 25 ms).
pub const DEFAULT_PREDICT_MS: f32 = 24.0;
/// Aktueller Stand von [`Settings::preview_rev`].
pub const PREVIEW_REV: u32 = 1;

/// Aktives Werkzeug der Werkzeugleiste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    #[default]
    Pen,
    Eraser,
    Lasso,
    Text,
    /// Laserpointer: leuchtende Spur, die verblasst (wird nicht gespeichert).
    Laser,
    /// Text im PDF auswählen (kopieren, markieren …). Wird als Stift
    /// gespeichert, damit ältere Versionen die Einstellungen lesen können.
    PdfText,
    /// Abdeckstift: Überstreichen legt ein Klebeband (Lernen). Wird wie
    /// `PdfText` als Stift gespeichert.
    Cover,
}

impl Tool {
    /// Speichern: `PdfText` und `Cover` gelten nur für die Sitzung und werden
    /// als Stift geschrieben.
    fn serialize_saved<S: serde::Serializer>(t: &Self, s: S) -> Result<S::Ok, S::Error> {
        let t = if matches!(*t, Self::PdfText | Self::Cover) {
            Self::Pen
        } else {
            *t
        };
        t.serialize(s)
    }
}

/// Wie der Radierer-Kreis angezeigt wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewMode {
    /// Runder Systemzeiger (Windows zeichnet ihn).
    System,
    /// Kreis von der App gezeichnet, neueste Position.
    Overlay,
    /// Wie Overlay, Position anhand der Stiftgeschwindigkeit vorausberechnet.
    #[default]
    Prognose,
}

impl PreviewMode {
    pub const ALL: [Self; 3] = [Self::System, Self::Overlay, Self::Prognose];

    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "Systemzeiger",
            Self::Overlay => "Overlay",
            Self::Prognose => "Overlay + Vorhersage",
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pens: PenKind::ALL
                .iter()
                .map(|&p| StrokeStyle::default_for(p))
                .collect(),
            active_pen: PenKind::Fountain,
            smoothing: 0.4,
            pen_extras: Vec::new(),
            favorites: STANDARD_COLORS.to_vec(),
            presets: Vec::new(),
            show_diagnostics: false,
            tool: Tool::Pen,
            eraser_mode: EraserMode::Partial,
            eraser_filter: EraserFilter::All,
            lasso_rect: false,
            lasso_space: false,
            lasso_filter: ink_core::selection::LassoFilter::All,
            eraser_size: 8.0,
            eraser_grows: true,
            scribble_enabled: true,
            scribble_sensitivity: 0.5,
            shape_enabled: true,
            shape_tolerance: 0.5,
            text_size: 16.0,
            text_color: Rgba::rgb(0x1F, 0x2A, 0x44),
            show_sidebar: true,
            preview: PreviewMode::default(),
            predict_ms: DEFAULT_PREDICT_MS,
            preview_rev: PREVIEW_REV,
            library_dir: None,
            open_tabs: Vec::new(),
            active_tab: None,
            library_folder: None,
            backups: true,
            ui_rev: UI_REV,
            appearance: Appearance::default(),
            accent: Rgba::rgb(0x2F, 0x6F, 0xED),
            floating_toolbar: true,
            toolbar_profiles: crate::toolbar_profiles::ToolbarProfiles::default(),
            toolbar_profiles_rev: crate::toolbar_profiles::PROFILES_REV,
            animations: true,
            library_sort: LibrarySort::default(),
            opened_at: std::collections::BTreeMap::new(),
            keep_pdf_original: true,
            file_association: false,
            export_shrink_images: false,
            export_editable_annots: false,
            last_dir: None,
            file_stamps: std::collections::BTreeMap::new(),
            folder_colors: std::collections::BTreeMap::new(),
            pinned: std::collections::BTreeMap::new(),
            tags: std::collections::BTreeMap::new(),
            perf_overlay: false,
            highlighter_straight: false,
            writing_guide: true,
            pen_hover_preview: true,
            recent_colors: Vec::new(),
            recent_styles: Vec::new(),
            barrel_button: BarrelButton::default(),
            buttons: crate::buttons::ButtonBindings::default(),
            buttons_rev: crate::buttons::BUTTONS_REV,
            snip_from_clipboard: true,
            pdf_gestures: false,
            touch_tap_gestures: true,
            menu_outside_draws: true,
            touch_menu_quick: crate::touch_actions::default_quick(),
            touch_menu_hidden: Vec::new(),
            shortcuts: std::collections::BTreeMap::new(),
        }
    }
}

impl Settings {
    /// Einstellung des Stifttyps; fehlt sie (ältere Datei), wird die Grundeinstellung angelegt.
    pub fn pen_mut(&mut self, pen: PenKind) -> &mut StrokeStyle {
        let idx = match self.pens.iter().position(|s| s.pen == pen) {
            Some(i) => i,
            None => {
                self.pens.push(StrokeStyle::default_for(pen));
                self.pens.len() - 1
            }
        };
        &mut self.pens[idx]
    }

    /// Glättung und Spitze eines Stifttyps (ältere Dateien: globale Glättung).
    #[must_use]
    pub fn pen_extra(&self, pen: PenKind) -> PenExtra {
        self.pen_extras
            .iter()
            .find(|e| e.pen == pen)
            .copied()
            .unwrap_or(PenExtra {
                pen,
                smoothing: self.smoothing,
                ..PenExtra::default()
            })
    }

    pub fn pen_extra_mut(&mut self, pen: PenKind) -> &mut PenExtra {
        let idx = match self.pen_extras.iter().position(|e| e.pen == pen) {
            Some(i) => i,
            None => {
                let e = self.pen_extra(pen);
                self.pen_extras.push(e);
                self.pen_extras.len() - 1
            }
        };
        &mut self.pen_extras[idx]
    }

    #[must_use]
    pub fn active_extra(&self) -> PenExtra {
        self.pen_extra(self.active_pen)
    }

    pub fn active_extra_mut(&mut self) -> &mut PenExtra {
        let pen = self.active_pen;
        self.pen_extra_mut(pen)
    }

    /// Neue Farbe für den aktiven Stift. Ändert nur den Farbton: Breite,
    /// Druck, Glättung, Spitze und Deckkraft bleiben, wie sie sind.
    pub fn set_pen_color(&mut self, c: Rgba) {
        let style = self.active_style_mut();
        style.color = Rgba::with_alpha(c.r, c.g, c.b, style.color.a);
    }

    /// Aktuellen Stift als neues Preset speichern.
    pub fn save_preset(&mut self, name: String) {
        let preset = self.current_as_preset(name);
        self.presets.push(preset);
    }

    /// Preset bewusst mit dem aktuellen Stift überschreiben (Name bleibt).
    pub fn overwrite_preset(&mut self, index: usize) -> bool {
        let Some(name) = self.presets.get(index).map(|p| p.name.clone()) else {
            return false;
        };
        let preset = self.current_as_preset(name);
        if let Some(p) = self.presets.get_mut(index) {
            *p = preset;
        }
        true
    }

    fn current_as_preset(&self, name: String) -> Preset {
        Preset {
            name,
            style: self.active_style(),
            extra: Some(self.active_extra()),
        }
    }

    pub fn active_style_mut(&mut self) -> &mut StrokeStyle {
        let pen = self.active_pen;
        self.pen_mut(pen)
    }

    #[must_use]
    pub fn active_style(&self) -> StrokeStyle {
        self.style_for(self.active_pen)
    }

    /// Einstellung eines beliebigen Stifttyps, ohne ihn anzulegen.
    #[must_use]
    pub fn style_for(&self, pen: PenKind) -> StrokeStyle {
        self.pens
            .iter()
            .find(|s| s.pen == pen)
            .cloned()
            .unwrap_or_else(|| StrokeStyle::default_for(pen))
    }

    /// Merkt Farbe und Stift eines gerade geschriebenen Strichs.
    /// Gibt `true` zurück, wenn sich etwas geändert hat.
    pub fn remember_style(&mut self, style: &StrokeStyle) -> bool {
        const MAX_COLORS: usize = 8;
        const MAX_STYLES: usize = 6;
        let c = Rgba::rgb(style.color.r, style.color.g, style.color.b);
        let mut changed = false;
        if self.recent_colors.first() != Some(&c) {
            self.recent_colors.retain(|x| *x != c);
            self.recent_colors.insert(0, c);
            self.recent_colors.truncate(MAX_COLORS);
            changed = true;
        }
        let same = |a: &StrokeStyle, b: &StrokeStyle| {
            a.pen == b.pen && a.color == b.color && (a.width - b.width).abs() < 0.05
        };
        if !self.recent_styles.first().is_some_and(|f| same(f, style)) {
            self.recent_styles.retain(|x| !same(x, style));
            // Füllung gehört zur Form, nicht zum Stift.
            let style = StrokeStyle {
                fill: None,
                ..style.clone()
            };
            self.recent_styles.insert(0, style);
            self.recent_styles.truncate(MAX_STYLES);
            changed = true;
        }
        changed
    }

    /// Merkt den Dateistand nach eigenem Speichern (höchstens 300 Einträge).
    pub fn remember_stamp(&mut self, path: &Path, stamp: crate::docfile::Stamp) {
        self.file_stamps
            .insert(path.to_string_lossy().into_owned(), stamp);
        if self.file_stamps.len() > 300 {
            let keep: std::collections::BTreeSet<&String> = self.opened_at.keys().collect();
            let extra: Vec<String> = self
                .file_stamps
                .keys()
                .filter(|k| !keep.contains(k))
                .cloned()
                .collect();
            for k in extra {
                self.file_stamps.remove(&k);
            }
        }
    }

    /// Merkt, dass eine Notiz gerade geöffnet wurde (höchstens 300 Einträge).
    pub fn mark_opened(&mut self, path: &Path) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.opened_at
            .insert(path.to_string_lossy().into_owned(), now);
        if self.opened_at.len() > 300 {
            let mut v: Vec<(String, u64)> = self
                .opened_at
                .iter()
                .map(|(k, t)| (k.clone(), *t))
                .collect();
            v.sort_by_key(|(_, t)| std::cmp::Reverse(*t));
            v.truncate(300);
            self.opened_at = v.into_iter().collect();
        }
    }

    /// Für den Export: ohne gerätespezifische Werte (Ordner, offene Tabs, Verlauf).
    #[must_use]
    pub fn portable(&self) -> Self {
        let mut s = self.clone();
        s.library_dir = None;
        s.library_folder = None;
        s.open_tabs.clear();
        s.active_tab = None;
        s.opened_at.clear();
        s.last_dir = None;
        s.file_stamps.clear();
        s.folder_colors.clear();
        s.tags.clear();
        s.pinned.clear();
        s
    }

    /// Pfad-Schlüssel (Farben, Tags, Verlauf) nach Umbenennen/Verschieben mitnehmen.
    pub fn path_moved(&mut self, old: &Path, new: &Path) {
        fn rekey<V>(map: &mut std::collections::BTreeMap<String, V>, old: &Path, new: &Path) {
            let keys: Vec<String> = map
                .keys()
                .filter(|k| Path::new(k.as_str()).starts_with(old))
                .cloned()
                .collect();
            for k in keys {
                let Some(v) = map.remove(&k) else { continue };
                let rel = Path::new(&k).strip_prefix(old).map(Path::to_path_buf);
                let to = match rel {
                    Ok(r) if !r.as_os_str().is_empty() => new.join(r),
                    _ => new.to_path_buf(),
                };
                map.insert(to.to_string_lossy().into_owned(), v);
            }
        }
        rekey(&mut self.opened_at, old, new);
        rekey(&mut self.file_stamps, old, new);
        rekey(&mut self.folder_colors, old, new);
        rekey(&mut self.tags, old, new);
        rekey(&mut self.pinned, old, new);
    }

    /// Alle vergebenen Tags (sortiert, ohne Doppelte).
    #[must_use]
    pub fn all_tags(&self) -> Vec<String> {
        let mut v: Vec<String> = self.tags.values().flatten().cloned().collect();
        v.sort_by_key(|t| t.to_lowercase());
        v.dedup();
        v
    }

    /// Übernimmt importierte Einstellungen; gerätespezifische Werte bleiben.
    ///
    /// # Errors
    /// Wenn der Text kein gültiges Einstellungs-JSON ist.
    pub fn import_json(&mut self, json: &[u8]) -> Result<(), serde_json::Error> {
        let mut new: Self = serde_json::from_slice(json)?;
        new.library_dir = self.library_dir.take();
        new.library_folder = self.library_folder.take();
        new.open_tabs = std::mem::take(&mut self.open_tabs);
        new.active_tab = self.active_tab;
        new.opened_at = std::mem::take(&mut self.opened_at);
        new.last_dir = self.last_dir.take();
        new.file_stamps = std::mem::take(&mut self.file_stamps);
        new.folder_colors = std::mem::take(&mut self.folder_colors);
        new.tags = std::mem::take(&mut self.tags);
        new.pinned = std::mem::take(&mut self.pinned);
        new.sanitize();
        *self = new;
        Ok(())
    }

    /// Fügt eine Favoriten-Farbe hinzu (ohne Duplikate). Gibt `true` zurück, wenn sie neu war.
    /// Die Deckkraft gehört zum Stift und zählt nicht zur Farbe.
    pub fn add_favorite(&mut self, c: Rgba) -> bool {
        let c = Rgba::rgb(c.r, c.g, c.b);
        if self
            .favorites
            .iter()
            .any(|f| (f.r, f.g, f.b) == (c.r, c.g, c.b))
        {
            return false;
        }
        self.favorites.push(c);
        true
    }

    /// Löscht eine eigene Stiftfarbe und gibt ihre Stelle zurück. Standardfarben
    /// bleiben (`None`).
    pub fn remove_favorite(&mut self, c: Rgba) -> Option<usize> {
        if is_standard_color(c) {
            return None;
        }
        let at = self
            .favorites
            .iter()
            .position(|f| (f.r, f.g, f.b) == (c.r, c.g, c.b))?;
        self.favorites.remove(at);
        Some(at)
    }

    /// Standardfarben, die (aus älteren Versionen) in der Leiste fehlen.
    pub fn missing_standard_colors(&self) -> Vec<Rgba> {
        STANDARD_COLORS
            .into_iter()
            .filter(|s| {
                !self
                    .favorites
                    .iter()
                    .any(|f| (f.r, f.g, f.b) == (s.r, s.g, s.b))
            })
            .collect()
    }

    /// Übernimmt ein Preset: Stifttyp wechseln und dessen Einstellung überschreiben.
    pub fn apply_preset(&mut self, preset: &Preset) {
        self.active_pen = preset.style.pen;
        *self.pen_mut(preset.style.pen) = preset.style.clone();
        if let Some(mut e) = preset.extra {
            e.pen = preset.style.pen;
            *self.pen_extra_mut(preset.style.pen) = e;
        }
    }

    /// Wertet Bereiche aus, die eine manipulierte Datei verletzen könnte.
    fn sanitize(&mut self) {
        if self.ui_rev < UI_REV {
            self.show_diagnostics = false;
            self.ui_rev = UI_REV;
        }
        if self.preview_rev < PREVIEW_REV {
            self.preview = PreviewMode::Prognose;
            self.predict_ms = DEFAULT_PREDICT_MS;
            self.preview_rev = PREVIEW_REV;
        }
        self.toolbar_profiles_rev = crate::toolbar_profiles::migrate(
            self.toolbar_profiles_rev,
            self.floating_toolbar,
            &mut self.toolbar_profiles,
        );
        self.buttons_rev =
            crate::buttons::migrate(self.buttons_rev, self.barrel_button, &mut self.buttons);
        self.predict_ms = if self.predict_ms.is_finite() {
            self.predict_ms.clamp(0.0, 60.0)
        } else {
            DEFAULT_PREDICT_MS
        };
        self.smoothing = if self.smoothing.is_finite() {
            self.smoothing.clamp(0.0, 1.0)
        } else {
            0.4
        };
        self.eraser_size = if self.eraser_size.is_finite() {
            self.eraser_size.clamp(1.0, 100.0)
        } else {
            8.0
        };
        self.scribble_sensitivity = if self.scribble_sensitivity.is_finite() {
            self.scribble_sensitivity.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.text_size = if self.text_size.is_finite() {
            self.text_size.clamp(6.0, 144.0)
        } else {
            16.0
        };
        self.shape_tolerance = if self.shape_tolerance.is_finite() {
            self.shape_tolerance.clamp(0.0, 1.0)
        } else {
            0.5
        };
        for e in &mut self.pen_extras {
            e.smoothing = if e.smoothing.is_finite() {
                e.smoothing.clamp(0.0, 1.0)
            } else {
                0.4
            };
        }
        for s in &mut self.pens {
            if !s.width.is_finite() || s.width <= 0.0 {
                s.width = StrokeStyle::default_for(s.pen).width;
            }
            s.pressure_sensitivity = if s.pressure_sensitivity.is_finite() {
                s.pressure_sensitivity.clamp(0.0, 1.0)
            } else {
                0.5
            };
        }
    }

    #[must_use]
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("de", "Schreibapp", "Schreibapp")
            .map(|d| d.config_dir().join("settings.json"))
    }

    /// Lädt die Einstellungen; bei fehlender oder defekter Datei die Grundeinstellung.
    #[must_use]
    pub fn load(path: &Path) -> Self {
        let mut s = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("Einstellungen unlesbar ({e}), verwende Standard");
                Self::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => {
                tracing::warn!("Einstellungen konnten nicht gelesen werden: {e}");
                Self::default()
            }
        };
        s.sanitize();
        s
    }

    /// Speichert atomar (temporäre Datei + Umbenennen).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_colors_can_be_deleted_but_standard_colors_stay() {
        let mut s = Settings::default();
        let own = Rgba::rgb(1, 2, 3);
        s.favorites.insert(2, own);
        assert_eq!(s.remove_favorite(own), Some(2));
        assert_eq!(s.remove_favorite(own), None);
        for c in STANDARD_COLORS {
            // Auch mit anderer Deckkraft (Textmarker) bleibt es dieselbe Farbe.
            assert_eq!(s.remove_favorite(Rgba { a: 90, ..c }), None);
        }
        assert_eq!(s.favorites, Settings::default().favorites);
        assert!(s.missing_standard_colors().is_empty());
        // Aus einer älteren Version, in der sie sich noch löschen ließen.
        s.favorites.remove(0);
        assert_eq!(s.missing_standard_colors(), [STANDARD_COLORS[0]]);
    }

    #[test]
    fn old_preview_settings_are_migrated_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, br#"{"preview":"overlay","predict_ms":16.0}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.preview, PreviewMode::Prognose);
        assert_eq!(s.predict_ms, DEFAULT_PREDICT_MS);
        assert_eq!(s.preview_rev, PREVIEW_REV);
        // Danach bleibt eine eigene Wahl erhalten.
        let mut own = s.clone();
        own.preview = PreviewMode::Overlay;
        own.predict_ms = 10.0;
        own.save(&path).unwrap();
        let again = Settings::load(&path);
        assert_eq!(again.preview, PreviewMode::Overlay);
        assert_eq!(again.predict_ms, 10.0);
    }

    #[test]
    fn pdf_text_tool_is_saved_as_pen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let s = Settings {
            tool: Tool::PdfText,
            ..Default::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).tool, Tool::Pen);
        let cover = Settings {
            tool: Tool::Cover,
            ..Default::default()
        };
        cover.save(&path).unwrap();
        assert_eq!(Settings::load(&path).tool, Tool::Pen);
        let lasso = Settings {
            tool: Tool::Lasso,
            ..Default::default()
        };
        lasso.save(&path).unwrap();
        assert_eq!(Settings::load(&path).tool, Tool::Lasso);
    }

    #[test]
    fn roundtrip_and_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let mut s = Settings {
            active_pen: PenKind::Pencil,
            smoothing: 0.9,
            eraser_mode: EraserMode::WholeStroke,
            eraser_size: 20.0,
            scribble_enabled: false,
            ..Default::default()
        };
        assert!(s.add_favorite(Rgba::rgb(1, 2, 3)));
        assert!(!s.add_favorite(Rgba::rgb(1, 2, 3)));
        assert!(!s.add_favorite(Rgba::with_alpha(1, 2, 3, 110)));
        for i in 0..40 {
            assert!(s.add_favorite(Rgba::rgb(i, 200, 90)), "beliebig viele");
        }
        s.presets.push(Preset {
            name: "Rot fein".into(),
            style: StrokeStyle::default_for(PenKind::Ballpoint),
            extra: None,
        });
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }

    #[test]
    fn snip_from_clipboard_defaults_on_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Dateien ohne das Feld: an.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        assert!(Settings::load(&path).snip_from_clipboard);
        let s = Settings {
            snip_from_clipboard: false,
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        assert!(!back.snip_from_clipboard);
        assert_eq!(back, s);
    }

    #[test]
    fn touch_tap_gestures_default_on_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Dateien ohne das Feld: an.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        assert!(Settings::load(&path).touch_tap_gestures);
        let s = Settings {
            touch_tap_gestures: false,
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        assert!(!back.touch_tap_gestures);
        assert_eq!(back, s);
    }

    #[test]
    fn corrupt_or_partial_files_fall_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, b"{ kaputt").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        // Fehlende Felder bekommen Standardwerte, ungültige Werte werden korrigiert.
        std::fs::write(&path, br#"{"smoothing": 7.0, "pens": []}"#).unwrap();
        let mut s = Settings::load(&path);
        assert!((s.smoothing - 1.0).abs() < 1e-6);
        assert_eq!(s.active_style().pen, PenKind::Fountain);
        s.active_style_mut().width = 3.0;
        assert!((s.active_style().width - 3.0).abs() < 1e-6);
    }

    #[test]
    fn color_change_keeps_width_and_everything_else() {
        let mut s = Settings {
            active_pen: PenKind::Pencil,
            ..Default::default()
        };
        {
            let st = s.active_style_mut();
            st.width = 5.5;
            st.pressure_sensitivity = 0.15;
            st.color.a = 140;
        }
        s.active_extra_mut().smoothing = 0.9;
        s.active_extra_mut().tip = TipShape::Chisel;
        s.set_pen_color(Rgba::rgb(200, 10, 20));
        let st = s.active_style();
        assert_eq!((st.color.r, st.color.g, st.color.b), (200, 10, 20));
        assert_eq!(st.color.a, 140, "Deckkraft bleibt");
        assert!((st.width - 5.5).abs() < 1e-6, "Dicke bleibt");
        assert!((st.pressure_sensitivity - 0.15).abs() < 1e-6);
        assert!((s.active_extra().smoothing - 0.9).abs() < 1e-6);
        assert_eq!(s.active_extra().tip, TipShape::Chisel);
        // Andere Stifte bleiben unberührt.
        assert_eq!(
            s.pen_mut(PenKind::Fountain).clone(),
            StrokeStyle::default_for(PenKind::Fountain)
        );
    }

    #[test]
    fn pen_settings_survive_switching_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = Settings::default();
        s.active_style_mut().width = 3.3;
        s.active_extra_mut().tip = TipShape::Chisel;
        s.active_pen = PenKind::Highlighter;
        s.active_style_mut().width = 20.0;
        s.active_style_mut().color.a = 60;
        s.active_extra_mut().smoothing = 0.1;
        s.set_pen_color(Rgba::rgb(0, 200, 0));
        // Hin- und zurückwechseln stellt die Werte wieder her.
        s.active_pen = PenKind::Fountain;
        assert!((s.active_style().width - 3.3).abs() < 1e-6);
        assert_eq!(s.active_extra().tip, TipShape::Chisel);
        s.save(&path).unwrap();
        let mut again = Settings::load(&path);
        assert_eq!(again, s);
        assert!((again.active_style().width - 3.3).abs() < 1e-6);
        again.active_pen = PenKind::Highlighter;
        let hl = again.active_style();
        assert!((hl.width - 20.0).abs() < 1e-6);
        assert_eq!(hl.color, Rgba::with_alpha(0, 200, 0, 60));
        assert!((again.active_extra().smoothing - 0.1).abs() < 1e-6);
        assert_eq!(again.active_extra().tip, TipShape::Round);
    }

    #[test]
    fn old_global_smoothing_becomes_the_default_per_pen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, br#"{"smoothing": 0.7}"#).unwrap();
        let s = Settings::load(&path);
        for pen in PenKind::ALL {
            assert!((s.pen_extra(pen).smoothing - 0.7).abs() < 1e-6);
        }
    }

    #[test]
    fn line_style_and_straight_pen_per_pen_and_old_files() {
        use ink_core::line_style::{LineDash, LineEnds};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Einstellungen ohne die neuen Felder.
        std::fs::write(
            &path,
            br#"{"pen_extras":[{"pen":"fountain","smoothing":0.2,"tip":"round"}]}"#,
        )
        .unwrap();
        let mut s = Settings::load(&path);
        assert!(!s.pen_extra(PenKind::Fountain).straight);
        assert_eq!(s.active_style().dash, LineDash::Solid);
        s.active_pen = PenKind::Ballpoint;
        s.active_extra_mut().straight = true;
        s.active_style_mut().dash = LineDash::Dotted;
        s.active_style_mut().ends = LineEnds::Arrow;
        s.set_pen_color(Rgba::rgb(0, 200, 0));
        s.save(&path).unwrap();
        let again = Settings::load(&path);
        assert!(again.pen_extra(PenKind::Ballpoint).straight);
        assert!(!again.pen_extra(PenKind::Fountain).straight);
        let b = again.style_for(PenKind::Ballpoint);
        assert_eq!((b.dash, b.ends), (LineDash::Dotted, LineEnds::Arrow));
        assert_eq!(again.style_for(PenKind::Fountain).dash, LineDash::Solid);
    }

    #[test]
    fn presets_change_only_when_overwritten() {
        let mut s = Settings::default();
        s.active_style_mut().width = 2.0;
        s.save_preset("Fein".into());
        let saved = s.presets[0].clone();
        // Normales Arbeiten am Stift lässt das Preset in Ruhe.
        s.active_style_mut().width = 7.0;
        s.set_pen_color(Rgba::rgb(1, 2, 3));
        s.active_extra_mut().smoothing = 0.0;
        assert_eq!(s.presets[0], saved);
        // Anwenden stellt alles wieder her, auch Glättung.
        s.apply_preset(&saved);
        assert!((s.active_style().width - 2.0).abs() < 1e-6);
        assert!((s.active_extra().smoothing - saved.extra.unwrap().smoothing).abs() < 1e-6);
        // Erst bewusstes Überschreiben ändert es.
        s.active_style_mut().width = 9.0;
        assert!(s.overwrite_preset(0));
        assert_eq!(s.presets[0].name, "Fein");
        assert!((s.presets[0].style.width - 9.0).abs() < 1e-6);
        assert!(!s.overwrite_preset(5));
    }

    #[test]
    fn preset_switches_pen() {
        let mut s = Settings::default();
        let style = StrokeStyle {
            width: 9.0,
            ..StrokeStyle::default_for(PenKind::Highlighter)
        };
        s.apply_preset(&Preset {
            name: "x".into(),
            style: style.clone(),
            extra: None,
        });
        assert_eq!(s.active_pen, PenKind::Highlighter);
        assert_eq!(s.active_style(), style);
    }

    #[test]
    fn remembers_recent_colors_and_styles() {
        let mut s = Settings::default();
        let mut a = StrokeStyle::default_for(PenKind::Ballpoint);
        a.color = Rgba::rgb(10, 20, 30);
        assert!(s.remember_style(&a));
        assert!(!s.remember_style(&a));
        let mut b = a.clone();
        b.color = Rgba::rgb(200, 0, 0);
        s.remember_style(&b);
        s.remember_style(&a);
        assert_eq!(
            s.recent_colors,
            vec![Rgba::rgb(10, 20, 30), Rgba::rgb(200, 0, 0)]
        );
        assert_eq!(s.recent_styles.len(), 2);
        for i in 0..20u8 {
            let mut c = a.clone();
            c.color = Rgba::rgb(i, i, i);
            s.remember_style(&c);
        }
        assert_eq!(s.recent_colors.len(), 8);
        assert_eq!(s.recent_styles.len(), 6);
    }

    #[test]
    fn menu_outside_draws_defaults_on_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Dateien ohne das Feld: zeichnen.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        assert!(Settings::load(&path).menu_outside_draws);
        let s = Settings {
            menu_outside_draws: false,
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        assert!(!back.menu_outside_draws);
        assert_eq!(back, s);
    }

    #[test]
    fn touch_menu_choice_roundtrips() {
        use crate::touch_actions::{MenuItem, default_quick};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Dateien ohne die Felder: Standard-Symbolzeile, nichts ausgeblendet.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        let old = Settings::load(&path);
        assert_eq!(old.touch_menu_quick, default_quick());
        assert!(old.touch_menu_hidden.is_empty());
        let s = Settings {
            touch_menu_quick: vec![MenuItem::Link, MenuItem::PageRotate],
            touch_menu_hidden: vec![MenuItem::Snip],
            ..Default::default()
        };
        s.save(&path).unwrap();
        let back = Settings::load(&path);
        assert_eq!(back, s);
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains(r#""page_rotate""#), "{json}");
    }

    #[test]
    fn barrel_button_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Ältere Dateien ohne das Feld: Lasso ist Standard.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        assert_eq!(Settings::load(&path).barrel_button, BarrelButton::Lasso);
        for b in BarrelButton::ALL {
            let s = Settings {
                barrel_button: b,
                ..Settings::default()
            };
            s.save(&path).unwrap();
            let again = Settings::load(&path);
            assert_eq!(again.barrel_button, b);
            assert_eq!(again, s);
        }
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains(r#""barrel_button": "off""#), "{json}");
    }

    #[test]
    fn old_barrel_button_is_migrated_to_buttons() {
        use crate::buttons::{BUTTONS_REV, ButtonBinding};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        // Datei aus der Zeit vor der freien Belegung: Wert wird übernommen.
        std::fs::write(&path, br#"{"barrel_button": "highlighter"}"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!(s.buttons.barrel, ButtonBinding::Highlighter);
        assert_eq!(s.buttons.mouse_right, ButtonBinding::Off);
        assert_eq!(s.buttons_rev, BUTTONS_REV);
        // Ohne alte Angabe: Lasso wie bisher.
        std::fs::write(&path, br#"{"smoothing": 0.4}"#).unwrap();
        assert_eq!(Settings::load(&path).buttons.barrel, ButtonBinding::Lasso);
        // Neue Belegung bleibt nach dem Speichern erhalten.
        let mut own = s;
        own.buttons.barrel = ButtonBinding::Color(Rgba::rgb(200, 0, 0));
        own.buttons.mouse_back = ButtonBinding::Action(crate::shortcuts::Action::Undo);
        own.save(&path).unwrap();
        let again = Settings::load(&path);
        assert_eq!(again, own);
    }

    #[test]
    fn import_keeps_device_specific_values() {
        let mut here = Settings {
            library_dir: Some(PathBuf::from("/hier")),
            open_tabs: vec![PathBuf::from("/hier/a.snote")],
            ..Settings::default()
        };
        let other = Settings {
            smoothing: 0.9,
            library_dir: Some(PathBuf::from("/woanders")),
            ..Settings::default()
        };
        let json = serde_json::to_vec(&other.portable()).unwrap_or_default();
        assert!(here.import_json(&json).is_ok());
        assert!((here.smoothing - 0.9).abs() < 1e-6);
        assert_eq!(here.library_dir, Some(PathBuf::from("/hier")));
        assert_eq!(here.open_tabs.len(), 1);
        assert!(here.import_json(b"kein json").is_err());
    }
}
