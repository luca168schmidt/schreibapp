//! Dateizuordnung unter Windows (nur auf Wunsch, Einstellung): Die Schreibapp
//! wird für `.snote` als Standard eingetragen und für PDFs unter „Öffnen mit“
//! angeboten. Alles steht nur beim Benutzer (`HKCU\Software\Classes`), es
//! braucht keine Administratorrechte und lässt sich vollständig entfernen.
//!
//! Als Standard-App für PDFs kann sich ein Programm unter Windows 10/11 nicht
//! selbst setzen; das bestätigt der Benutzer in den Windows-Einstellungen
//! (Knopf in den Einstellungen der App).

use ink_input::system::{self, RegValue};
use std::path::Path;

const CLASSES: &str = r"Software\Classes";
const PROGID_NOTE: &str = "Schreibapp.Notiz";
const PROGID_PDF: &str = "Schreibapp.PDF";
const CAPABILITIES: &str = r"Software\Schreibapp\Capabilities";
const APP_NAME: &str = "Schreibapp";

fn reg(key: String, name: Option<&str>, data: impl Into<String>) -> RegValue {
    RegValue {
        key,
        name: name.map(str::to_owned),
        data: data.into(),
    }
}

/// Startbefehl für den Explorer: `"…\schreibapp.exe" "%1"`.
pub(crate) fn open_command(exe: &Path) -> String {
    format!("\"{}\" \"%1\"", exe.display())
}

fn exe_name(exe: &Path) -> String {
    exe.file_name().map_or_else(
        || "schreibapp.exe".into(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Alle Registry-Einträge der Zuordnung.
pub(crate) fn entries(exe: &Path) -> Vec<RegValue> {
    let cmd = open_command(exe);
    let icon = format!("\"{}\",0", exe.display());
    let mut v = Vec::new();
    for (progid, label) in [
        (PROGID_NOTE, "Schreibapp-Notiz"),
        (PROGID_PDF, "PDF (Schreibapp)"),
    ] {
        let base = format!(r"{CLASSES}\{progid}");
        v.push(reg(base.clone(), None, label));
        v.push(reg(format!(r"{base}\DefaultIcon"), None, icon.clone()));
        v.push(reg(
            format!(r"{base}\shell\open\command"),
            None,
            cmd.clone(),
        ));
    }
    // Eigenes Format: Schreibapp ist Standard.
    v.push(reg(format!(r"{CLASSES}\.snote"), None, PROGID_NOTE));
    v.push(reg(
        format!(r"{CLASSES}\.snote\OpenWithProgids"),
        Some(PROGID_NOTE),
        "",
    ));
    // PDF: nur unter „Öffnen mit“ anbieten, Standard bleibt Sache des Benutzers.
    v.push(reg(
        format!(r"{CLASSES}\.pdf\OpenWithProgids"),
        Some(PROGID_PDF),
        "",
    ));
    let app = format!(r"{CLASSES}\Applications\{}", exe_name(exe));
    v.push(reg(app.clone(), Some("FriendlyAppName"), APP_NAME));
    v.push(reg(format!(r"{app}\shell\open\command"), None, cmd));
    v.push(reg(format!(r"{app}\SupportedTypes"), Some(".pdf"), ""));
    v.push(reg(format!(r"{app}\SupportedTypes"), Some(".snote"), ""));
    // Für „Standard-Apps“ in den Windows-Einstellungen.
    v.push(reg(CAPABILITIES.into(), Some("ApplicationName"), APP_NAME));
    v.push(reg(
        CAPABILITIES.into(),
        Some("ApplicationDescription"),
        "Handschrift-Notizen und PDFs mit dem Stift bearbeiten",
    ));
    v.push(reg(
        format!(r"{CAPABILITIES}\FileAssociations"),
        Some(".pdf"),
        PROGID_PDF,
    ));
    v.push(reg(
        format!(r"{CAPABILITIES}\FileAssociations"),
        Some(".snote"),
        PROGID_NOTE,
    ));
    v.push(reg(
        r"Software\RegisteredApplications".into(),
        Some(APP_NAME),
        CAPABILITIES,
    ));
    v
}

/// Ist die Zuordnung für genau diese Exe eingetragen?
pub(crate) fn is_registered(exe: &Path) -> bool {
    system::read_registry(
        &format!(r"{CLASSES}\{PROGID_NOTE}\shell\open\command"),
        None,
    )
    .is_some_and(|c| c == open_command(exe))
}

/// Trägt die Zuordnung ein (oder aktualisiert den Pfad der Exe).
pub(crate) fn register(exe: &Path) -> Result<(), String> {
    system::write_registry(&entries(exe))?;
    system::notify_associations_changed();
    Ok(())
}

/// Entfernt alles, was [`register`] eingetragen hat.
pub(crate) fn unregister(exe: &Path) -> Result<(), String> {
    let keys = [
        format!(r"{CLASSES}\{PROGID_NOTE}"),
        format!(r"{CLASSES}\{PROGID_PDF}"),
        format!(r"{CLASSES}\Applications\{}", exe_name(exe)),
        CAPABILITIES.to_owned(),
    ];
    let values = [
        (
            format!(r"{CLASSES}\.snote\OpenWithProgids"),
            PROGID_NOTE.to_owned(),
        ),
        (
            format!(r"{CLASSES}\.pdf\OpenWithProgids"),
            PROGID_PDF.to_owned(),
        ),
        (
            r"Software\RegisteredApplications".to_owned(),
            APP_NAME.to_owned(),
        ),
    ];
    system::delete_registry(&keys, &values)?;
    // Standardwert von .snote nur entfernen, wenn er noch auf uns zeigt.
    if system::read_registry(&format!(r"{CLASSES}\.snote"), None).as_deref() == Some(PROGID_NOTE) {
        system::delete_registry(&[format!(r"{CLASSES}\.snote")], &[])?;
    }
    system::notify_associations_changed();
    Ok(())
}

/// Öffnet „Standard-Apps“ in den Windows-Einstellungen (dort wird die
/// Schreibapp als PDF-Standard bestätigt).
pub(crate) fn open_default_apps_settings() {
    let r = std::process::Command::new("explorer.exe")
        .arg("ms-settings:defaultapps?registeredAppUser=Schreibapp")
        .spawn();
    if let Err(e) = r {
        tracing::warn!("Windows-Einstellungen nicht geöffnet: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_point_at_the_exe_and_pass_the_file() {
        let exe = Path::new(r"C:\Users\luca1\Documents\Schreibapp\target\release\schreibapp.exe");
        let e = entries(exe);
        let cmd = format!("\"{}\" \"%1\"", exe.display());
        assert!(e.iter().any(
            |v| v.key == r"Software\Classes\Schreibapp.Notiz\shell\open\command" && v.data == cmd
        ));
        assert!(e.iter().any(|v| v.key == r"Software\Classes\.snote"
            && v.name.is_none()
            && v.data == PROGID_NOTE));
        // PDF wird nicht ungefragt zum Standard gemacht.
        assert!(
            !e.iter()
                .any(|v| v.key == r"Software\Classes\.pdf" && v.name.is_none())
        );
        assert!(e.iter().all(|v| v.key.starts_with("Software\\")));
    }

    /// Echte Registry (nur Windows, nur HKCU): eintragen, prüfen, wieder entfernen.
    /// War vorher eine echte Zuordnung eingetragen, wird sie wiederhergestellt.
    #[cfg(windows)]
    #[test]
    fn register_and_unregister_roundtrip() {
        let was = system::read_registry(
            &format!(r"{CLASSES}\{PROGID_NOTE}\shell\open\command"),
            None,
        );
        let exe = Path::new(r"C:\Test Ö\schreibapp-test.exe");
        register(exe).unwrap();
        assert!(is_registered(exe));
        unregister(exe).unwrap();
        assert!(!is_registered(exe));
        if let Some(cmd) = was {
            let exe = cmd.trim_end_matches(" \"%1\"").trim_matches('"').to_owned();
            register(Path::new(&exe)).unwrap();
        }
    }
}
