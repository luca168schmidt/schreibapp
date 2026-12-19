//! B4: eigene Papiervorlagen (Ränder) im Dateiformat; alte Dateien laden weiter.

use ink_core::paper::{Background, Margins, PaperKind, PaperTemplate};
use std::io::Cursor;

#[test]
fn old_file_loads_without_margins_and_new_margins_survive_save() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("format-v3.snote");
    let mut doc = ink_format::load(&path).unwrap();
    assert!(!doc.pages.is_empty());
    for p in &doc.pages {
        assert_eq!(p.background.template().margins_mm, None);
    }
    let mut t = PaperTemplate::of_kind(PaperKind::Hexagonal);
    t.margins_mm = Some(Margins {
        left: 12.0,
        top: 20.0,
        right: 12.0,
        bottom: 8.0,
    });
    doc.pages[0].background = Background::Paper(t.clone());
    let bytes = ink_format::to_bytes(&doc, None).unwrap();
    let (back, _) = ink_format::read_marked_from(Cursor::new(&bytes)).unwrap();
    assert_eq!(back.pages[0].background.template(), &t);
}
