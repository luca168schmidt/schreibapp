//! Schreibt ein Beispiel-PDF (zum Ausprobieren des Imports):
//! `cargo run -p ink-pdf --example beispiel_pdf -- beispiel.pdf`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "beispiel.pdf".to_owned());
    let texts = [
        "Seite 1: Hallo Schreibapp",
        "Seite 2: Analysis Uebungsblatt",
        "Seite 3: Schreibapp Export",
        "Seite 4: Quer gedreht",
    ];
    let bytes = ink_pdf::sample_pdf(&texts, true)?;
    std::fs::write(&path, bytes)?;
    println!("geschrieben: {path}");
    Ok(())
}
