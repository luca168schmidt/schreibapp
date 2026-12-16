//! Werkzeugleisten-Profile für Hoch- und Querformat.
//!
//! Ein Profil legt fest, ob die Leiste schwebt oder fest am Rand sitzt und
//! welche Elemente ausgeblendet sind. Dreht Luca das Surface, ändert sich
//! das Seitenverhältnis des Fensters; daraus folgt die Ausrichtung und mit
//! dem automatischen Wechsel das passende Profil.
//!
//! Standard: beide Profile zeigen alles und schweben – wie bisher. Ältere
//! Einstellungen übernehmen ihre Wahl „schwebend“ in beide Profile.

use ink_core::PenKind;
use serde::{Deserialize, Serialize};

/// Stand der Profile; 0 = Datei von vorher (siehe [`migrate`]).
pub const PROFILES_REV: u32 = 1;

/// Ausrichtung des Fensters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Orientation {
    Landscape,
    Portrait,
}

impl Orientation {
    /// Hochformat, sobald das Fenster höher als breit ist. Leere Größen
    /// (minimiert) ergeben `None` – dann bleibt das bisherige Profil.
    #[must_use]
    pub fn of(width: f32, height: f32) -> Option<Self> {
        if !(width > 1.0 && height > 1.0) {
            return None;
        }
        Some(if height > width {
            Self::Portrait
        } else {
            Self::Landscape
        })
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Landscape => "Querformat",
            Self::Portrait => "Hochformat",
        }
    }
}

/// Ausblendbare Elemente der Werkzeugleiste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolbarItem {
    Sidebar,
    UndoRedo,
    Pen(PenKind),
    Text,
    Ruler,
    Laser,
    Sticker,
    Snip,
    Present,
    Zoom,
}

impl ToolbarItem {
    #[must_use]
    pub fn all() -> Vec<Self> {
        let mut v = vec![Self::Sidebar, Self::UndoRedo];
        v.extend(PenKind::ALL.iter().map(|&p| Self::Pen(p)));
        v.extend([
            Self::Text,
            Self::Ruler,
            Self::Laser,
            Self::Sticker,
            Self::Snip,
            Self::Present,
            Self::Zoom,
        ]);
        v
    }

    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Sidebar => "Seitenleiste".to_owned(),
            Self::UndoRedo => "Rückgängig/Wiederholen".to_owned(),
            Self::Pen(p) => p.label().to_owned(),
            Self::Text => "Text".to_owned(),
            Self::Ruler => "Lineal".to_owned(),
            Self::Laser => "Laserpointer".to_owned(),
            Self::Sticker => "Sticker".to_owned(),
            Self::Snip => "Bildschirmausschnitt".to_owned(),
            Self::Present => "Präsentieren".to_owned(),
            Self::Zoom => "Zoomanzeige".to_owned(),
        }
    }
}

/// Aussehen der Leiste in einer Ausrichtung.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarProfile {
    /// Schwebende, abgerundete Leiste statt fester Kante.
    pub floating: bool,
    /// Ausgeblendete Elemente. Unbekannte Namen (neuere Version) werden
    /// übersprungen statt die Einstellungen zu verwerfen.
    #[serde(deserialize_with = "de_items")]
    pub hidden: Vec<ToolbarItem>,
}

impl Default for ToolbarProfile {
    fn default() -> Self {
        Self {
            floating: true,
            hidden: Vec::new(),
        }
    }
}

impl ToolbarProfile {
    #[must_use]
    pub fn shows(&self, item: ToolbarItem) -> bool {
        !self.hidden.contains(&item)
    }

    pub fn set_shown(&mut self, item: ToolbarItem, shown: bool) {
        self.hidden.retain(|i| *i != item);
        if !shown {
            self.hidden.push(item);
        }
    }
}

/// Beide Profile und der automatische Wechsel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarProfiles {
    /// Beim Drehen des Geräts das Profil der Ausrichtung nehmen; aus = immer
    /// das Querformat-Profil.
    pub auto_rotate: bool,
    pub landscape: ToolbarProfile,
    pub portrait: ToolbarProfile,
}

impl Default for ToolbarProfiles {
    fn default() -> Self {
        Self {
            auto_rotate: true,
            landscape: ToolbarProfile::default(),
            portrait: ToolbarProfile::default(),
        }
    }
}

impl ToolbarProfiles {
    /// Profil, das in dieser Ausrichtung gilt.
    #[must_use]
    pub fn active(&self, o: Orientation) -> &ToolbarProfile {
        match (self.auto_rotate, o) {
            (true, Orientation::Portrait) => &self.portrait,
            _ => &self.landscape,
        }
    }

    pub fn active_mut(&mut self, o: Orientation) -> &mut ToolbarProfile {
        match (self.auto_rotate, o) {
            (true, Orientation::Portrait) => &mut self.portrait,
            _ => &mut self.landscape,
        }
    }

    pub fn get_mut(&mut self, o: Orientation) -> &mut ToolbarProfile {
        match o {
            Orientation::Landscape => &mut self.landscape,
            Orientation::Portrait => &mut self.portrait,
        }
    }
}

/// Ältere Einstellungen: bisherige Wahl „schwebend“ in beide Profile.
pub fn migrate(rev: u32, floating: bool, p: &mut ToolbarProfiles) -> u32 {
    if rev < 1 {
        p.landscape.floating = floating;
        p.portrait.floating = floating;
    }
    rev.max(PROFILES_REV)
}

fn de_items<'de, D>(d: D) -> Result<Vec<ToolbarItem>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw: Vec<serde_json::Value> = Vec::deserialize(d)?;
    let mut out = Vec::new();
    for v in raw {
        if let Ok(item) = serde_json::from_value::<ToolbarItem>(v)
            && !out.contains(&item)
        {
            out.push(item);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_from_window_size() {
        assert_eq!(
            Orientation::of(1920.0, 1280.0),
            Some(Orientation::Landscape)
        );
        assert_eq!(Orientation::of(1280.0, 1920.0), Some(Orientation::Portrait));
        // Quadratisch zählt als Querformat; minimiert: keine Aussage.
        assert_eq!(Orientation::of(800.0, 800.0), Some(Orientation::Landscape));
        assert_eq!(Orientation::of(0.0, 0.0), None);
        assert_eq!(Orientation::of(f32::NAN, 10.0), None);
    }

    #[test]
    fn default_changes_nothing() {
        let p = ToolbarProfiles::default();
        for o in [Orientation::Landscape, Orientation::Portrait] {
            assert!(p.active(o).floating);
            for item in ToolbarItem::all() {
                assert!(p.active(o).shows(item));
            }
        }
    }

    #[test]
    fn active_profile_follows_rotation() {
        let mut p = ToolbarProfiles::default();
        p.portrait.floating = false;
        p.portrait.set_shown(ToolbarItem::Laser, false);
        assert!(p.active(Orientation::Landscape).shows(ToolbarItem::Laser));
        assert!(!p.active(Orientation::Portrait).shows(ToolbarItem::Laser));
        assert!(!p.active(Orientation::Portrait).floating);
        // Ohne automatischen Wechsel gilt immer das Querformat-Profil.
        p.auto_rotate = false;
        assert!(p.active(Orientation::Portrait).floating);
        p.active_mut(Orientation::Portrait).floating = false;
        assert!(!p.landscape.floating);
        assert!(!p.portrait.shows(ToolbarItem::Laser));
        p.portrait.set_shown(ToolbarItem::Laser, true);
        assert!(p.portrait.hidden.is_empty());
    }

    #[test]
    fn migration_and_unknown_items() {
        let mut p = ToolbarProfiles::default();
        assert_eq!(migrate(0, false, &mut p), PROFILES_REV);
        assert!(!p.landscape.floating && !p.portrait.floating);
        // Danach bleibt die eigene Wahl.
        p.portrait.floating = true;
        migrate(PROFILES_REV, false, &mut p);
        assert!(p.portrait.floating);
        let json = r#"{"portrait":{"hidden":["laser",{"pen":"pencil"},"zukunft","laser"]}}"#;
        let back: ToolbarProfiles = serde_json::from_str(json).unwrap();
        assert_eq!(
            back.portrait.hidden,
            vec![ToolbarItem::Laser, ToolbarItem::Pen(PenKind::Pencil)]
        );
        assert!(back.auto_rotate);
        let again: ToolbarProfiles =
            serde_json::from_str(&serde_json::to_string(&back).unwrap()).unwrap();
        assert_eq!(again, back);
    }
}
