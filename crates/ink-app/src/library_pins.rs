//! Angeheftete Notizen und Ordner in der Bibliothek.
//!
//! Angeheftete Einträge stehen im jeweiligen Ordner ganz oben (vor den
//! übrigen Ordnern) und tragen eine kleine Stecknadel. Gespeichert wird der
//! Pfad mit dem Zeitpunkt des Anheftens (`Settings::pinned`); Umbenennen und
//! Verschieben nehmen die Markierung mit (`Settings::path_moved`).

use crate::library::Entry;
use egui::{Color32, Pos2, Stroke, Vec2};
use std::collections::BTreeMap;
use std::path::Path;

fn key(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[must_use]
pub(crate) fn is_pinned(pinned: &BTreeMap<String, u64>, p: &Path) -> bool {
    pinned.contains_key(&key(p))
}

/// Heftet an bzw. löst. Gibt zurück, ob der Eintrag jetzt angeheftet ist.
pub(crate) fn toggle(pinned: &mut BTreeMap<String, u64>, p: &Path, now: u64) -> bool {
    let k = key(p);
    if pinned.remove(&k).is_some() {
        false
    } else {
        pinned.insert(k, now);
        true
    }
}

/// Angeheftete Einträge nach vorn; sonst bleibt die Reihenfolge (stabil,
/// d. h. die gewählte Sortierung gilt innerhalb beider Gruppen).
pub(crate) fn pinned_first(entries: &mut [Entry], pinned: &BTreeMap<String, u64>) {
    if pinned.is_empty() {
        return;
    }
    entries.sort_by_key(|e| !is_pinned(pinned, &e.path));
}

/// Stecknadel (oben rechts auf der Kachel), gezeichnet wie die übrigen Symbole.
pub(crate) fn draw_pin(painter: &egui::Painter, top_right: Pos2, color: Color32) {
    let head = top_right + Vec2::new(-12.0, 12.0);
    let tip = head + Vec2::new(-7.0, 7.0);
    painter.circle_filled(head, 8.5, Color32::WHITE);
    painter.line_segment([head, tip], Stroke::new(2.0, color));
    painter.circle_filled(head, 5.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::LibrarySort;
    use std::path::PathBuf;

    fn entry(name: &str, is_dir: bool) -> Entry {
        Entry {
            path: PathBuf::from(format!("/n/{name}")),
            name: name.to_owned(),
            is_dir,
            modified: None,
        }
    }

    #[test]
    fn pinned_entries_come_first_in_sort_order() {
        let mut v = vec![
            entry("b", false),
            entry("Ordner", true),
            entry("a", false),
            entry("c", false),
            entry("Archiv", true),
        ];
        let mut pinned = BTreeMap::new();
        assert!(toggle(&mut pinned, Path::new("/n/c"), 1));
        assert!(toggle(&mut pinned, Path::new("/n/a"), 2));
        assert!(toggle(&mut pinned, Path::new("/n/Ordner"), 3));
        crate::library::sort_entries(&mut v, LibrarySort::Name, &BTreeMap::new());
        pinned_first(&mut v, &pinned);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        // Angeheftet: Ordner zuerst, dann Notizen nach Name; danach der Rest.
        assert_eq!(names, ["Ordner", "a", "c", "Archiv", "b"]);
        // Lösen stellt die normale Reihenfolge wieder her.
        assert!(!toggle(&mut pinned, Path::new("/n/a"), 4));
        assert!(!toggle(&mut pinned, Path::new("/n/c"), 4));
        assert!(!toggle(&mut pinned, Path::new("/n/Ordner"), 4));
        crate::library::sort_entries(&mut v, LibrarySort::Name, &BTreeMap::new());
        pinned_first(&mut v, &pinned);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Archiv", "Ordner", "a", "b", "c"]);
    }

    #[test]
    fn pins_follow_renames_and_stay_off_export() {
        let mut s = crate::settings::Settings::default();
        toggle(&mut s.pinned, Path::new("/n/Uni/a.snote"), 7);
        toggle(&mut s.pinned, Path::new("/n/Uni"), 7);
        s.path_moved(Path::new("/n/Uni"), Path::new("/n/Studium"));
        // Unter Windows hängt `Path::join` mit `\` an – daher den Erwartungswert
        // genauso bilden statt einen festen `/`-Pfad zu vergleichen.
        let moved = Path::new("/n/Studium").join("a.snote");
        assert!(is_pinned(&s.pinned, &moved));
        assert!(is_pinned(&s.pinned, Path::new("/n/Studium")));
        assert!(!is_pinned(&s.pinned, Path::new("/n/Uni")));
        assert!(s.portable().pinned.is_empty());
        // Ältere Einstellungen ohne das Feld laden ohne Anheftungen.
        let old: crate::settings::Settings = serde_json::from_str(r#"{"smoothing":0.4}"#).unwrap();
        assert!(old.pinned.is_empty());
    }
}
