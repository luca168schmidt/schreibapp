//! Farbpaletten im GIMP-Format (`.gpl`) lesen und schreiben.
//!
//! Aufbau (GIMP, Inkscape, Krita, Aseprite verstehen es):
//!
//! ```text
//! GIMP Palette
//! Name: Schreibapp
//! Columns: 5
//! #
//!  27  42  73 Nachtblau
//! ```
//!
//! Nach der Kopfzeile folgen optionale `Name:`/`Columns:`-Zeilen, Kommentare
//! (`#`) und je Farbe eine Zeile mit Rot, Grün, Blau (0–255) und optional
//! einem Namen. Deckkraft kennt das Format nicht: importierte Farben sind
//! deckend, beim Export zählt nur der Farbton.

use ink_core::Rgba;

/// Höchstens so viele Farben werden aus einer Datei übernommen.
pub const MAX_COLORS: usize = 256;

/// Eine gelesene Palette.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Palette {
    pub name: Option<String>,
    pub colors: Vec<(Rgba, Option<String>)>,
}

/// Warum eine Datei keine gültige Palette ist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GplError {
    /// Erste Zeile ist nicht „GIMP Palette“.
    NoHeader,
    /// Zeile (ab 1 gezählt) ist weder Kommentar noch Farbe.
    BadLine(usize),
    /// Datei enthält keine einzige Farbe.
    Empty,
}

impl std::fmt::Display for GplError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoHeader => write!(f, "keine GIMP-Palette (Kopfzeile fehlt)"),
            Self::BadLine(n) => write!(f, "Zeile {n} ist keine gültige Farbe"),
            Self::Empty => write!(f, "die Palette enthält keine Farben"),
        }
    }
}

impl std::error::Error for GplError {}

/// Liest eine Palette. Mehr als [`MAX_COLORS`] Farben werden abgeschnitten.
pub fn parse(text: &str) -> Result<Palette, GplError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines().enumerate();
    let header = lines
        .by_ref()
        .find(|(_, l)| !l.trim().is_empty())
        .map(|(_, l)| l.trim());
    if header != Some("GIMP Palette") {
        return Err(GplError::NoHeader);
    }
    let mut pal = Palette::default();
    for (i, raw) in lines {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix("Name:") {
            let name = name.trim();
            if !name.is_empty() {
                pal.name = Some(name.to_owned());
            }
            continue;
        }
        if line.starts_with("Columns:") {
            continue;
        }
        let entry = parse_color(line).ok_or(GplError::BadLine(i + 1))?;
        if pal.colors.len() < MAX_COLORS {
            pal.colors.push(entry);
        }
    }
    if pal.colors.is_empty() {
        return Err(GplError::Empty);
    }
    Ok(pal)
}

fn parse_color(line: &str) -> Option<(Rgba, Option<String>)> {
    let mut rest = line;
    let mut rgb = [0u8; 3];
    for v in &mut rgb {
        rest = rest.trim_start();
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        *v = rest.get(..end)?.parse().ok()?;
        rest = rest.get(end..)?;
        // Zahl muss mit Leerraum oder Zeilenende enden („12a“ ist ungültig).
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
    }
    let name = rest.trim();
    let name = (!name.is_empty() && name != "Untitled").then(|| name.to_owned());
    Some((Rgba::rgb(rgb[0], rgb[1], rgb[2]), name))
}

/// Schreibt Farben als Palette (Deckkraft fällt weg, ohne Namen).
#[must_use]
pub fn write(name: &str, colors: &[Rgba]) -> String {
    // Zeilenumbrüche im Namen würden die Datei zerbrechen.
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let mut out = format!(
        "GIMP Palette\nName: {name}\nColumns: {}\n#\n",
        colors.len().clamp(1, 16)
    );
    for c in colors {
        out.push_str(&format!(
            "{:3} {:3} {:3}\t#{:02X}{:02X}{:02X}\n",
            c.r, c.g, c.b, c.r, c.g, c.b
        ));
    }
    out
}

/// Fügt Farben an die Favoriten an (ohne Duplikate, deckend). Gibt die
/// Anzahl neuer Farben zurück.
pub fn merge_into(favorites: &mut Vec<Rgba>, palette: &Palette) -> usize {
    let mut added = 0;
    for (c, _) in &palette.colors {
        let c = Rgba::rgb(c.r, c.g, c.b);
        if !favorites.contains(&c) {
            favorites.push(c);
            added += 1;
        }
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gimp_file_with_comments_and_names() {
        let text = "\u{feff}GIMP Palette\r\nName: Test\r\nColumns: 4\r\n# Kommentar\r\n\r\n\
                    255   0   0\tRot\r\n  0 128 255 Himmel blau\r\n 10 20 30\r\n1 2 3 Untitled\r\n";
        let p = parse(text).unwrap();
        assert_eq!(p.name.as_deref(), Some("Test"));
        assert_eq!(
            p.colors,
            vec![
                (Rgba::rgb(255, 0, 0), Some("Rot".to_owned())),
                (Rgba::rgb(0, 128, 255), Some("Himmel blau".to_owned())),
                (Rgba::rgb(10, 20, 30), None),
                (Rgba::rgb(1, 2, 3), None),
            ]
        );
    }

    #[test]
    fn errors() {
        assert_eq!(parse(""), Err(GplError::NoHeader));
        assert_eq!(parse("Paint Palette\n1 2 3\n"), Err(GplError::NoHeader));
        assert_eq!(
            parse("GIMP Palette\nName: x\n# nur Kommentar\n"),
            Err(GplError::Empty)
        );
        // Wert zu groß, zu wenige Werte, Buchstaben in der Zahl.
        assert_eq!(
            parse("GIMP Palette\n1 2 3\n256 0 0\n"),
            Err(GplError::BadLine(3))
        );
        assert_eq!(parse("GIMP Palette\n1 2\n"), Err(GplError::BadLine(2)));
        assert_eq!(parse("GIMP Palette\n1 2a 3\n"), Err(GplError::BadLine(2)));
        assert_eq!(parse("GIMP Palette\n-1 2 3\n"), Err(GplError::BadLine(2)));
        assert!(GplError::BadLine(3).to_string().contains("Zeile 3"));
    }

    #[test]
    fn roundtrip_drops_alpha() {
        let colors = [
            Rgba::rgb(0x1B, 0x2A, 0x49),
            Rgba::with_alpha(200, 100, 50, 80),
            Rgba::BLACK,
        ];
        let text = write("Meine\nFarben", &colors);
        assert!(
            text.starts_with("GIMP Palette\nName: MeineFarben\n"),
            "{text}"
        );
        let p = parse(&text).unwrap();
        let back: Vec<Rgba> = p.colors.iter().map(|(c, _)| *c).collect();
        assert_eq!(
            back,
            vec![
                Rgba::rgb(0x1B, 0x2A, 0x49),
                Rgba::rgb(200, 100, 50),
                Rgba::BLACK
            ]
        );
        // Leere Liste bleibt eine gültige Datei (aber ohne Farben).
        assert_eq!(parse(&write("x", &[])), Err(GplError::Empty));
    }

    #[test]
    fn too_many_colors_are_cut() {
        let mut text = String::from("GIMP Palette\n");
        for i in 0..300 {
            text.push_str(&format!("{} 0 0\n", i % 256));
        }
        assert_eq!(parse(&text).unwrap().colors.len(), MAX_COLORS);
    }

    #[test]
    fn merge_skips_duplicates() {
        let mut fav = vec![Rgba::BLACK];
        let p = Palette {
            name: None,
            colors: vec![
                (Rgba::BLACK, None),
                (Rgba::rgb(1, 2, 3), None),
                (Rgba::rgb(1, 2, 3), None),
            ],
        };
        assert_eq!(merge_into(&mut fav, &p), 1);
        assert_eq!(fav, vec![Rgba::BLACK, Rgba::rgb(1, 2, 3)]);
    }
}
