//! Eingebettete Dateien (Original-PDFs, Bilder), adressiert über ihren SHA-256-Hash.
//!
//! Assets ändern sich nie: Dieselbe Datei zweimal zu importieren ergibt
//! dasselbe Asset. Sie liegen außerhalb des Undo-Verlaufs; beim Speichern
//! werden nur Assets geschrieben, auf die noch eine Seite verweist.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// SHA-256 des Inhalts als Kleinbuchstaben-Hex (64 Zeichen).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AssetId(String);

impl AssetId {
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        let digest = Sha256::digest(bytes);
        let mut s = String::with_capacity(64);
        for b in digest {
            s.push_str(&format!("{b:02x}"));
        }
        Self(s)
    }

    /// Prüft eine Zeichenkette aus einer Datei (nur 64 Hex-Zeichen erlaubt,
    /// damit sie gefahrlos als Dateiname im Archiv dient).
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| Self(s.to_ascii_lowercase()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AssetId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Pdf,
    Png,
    Jpeg,
}

impl AssetKind {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

impl AssetKind {
    /// Erkennt PNG/JPEG am Dateianfang (andere Bildformate werden vor dem
    /// Einbetten nach PNG umgewandelt).
    #[must_use]
    pub fn sniff_image(data: &[u8]) -> Option<Self> {
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else {
            None
        }
    }
}

/// Eine eingebettete Datei.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub id: AssetId,
    pub kind: AssetKind,
    /// Ursprünglicher Dateiname (nur zur Anzeige).
    pub name: String,
    pub data: Arc<[u8]>,
}

impl Asset {
    #[must_use]
    pub fn new(kind: AssetKind, name: impl Into<String>, data: Vec<u8>) -> Self {
        Self {
            id: AssetId::of(&data),
            kind,
            name: name.into(),
            data: data.into(),
        }
    }
}

/// Alle Assets eines Dokuments.
pub type AssetTable = BTreeMap<AssetId, Asset>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_is_content_hash() {
        let a = Asset::new(AssetKind::Pdf, "a.pdf", b"%PDF-1.7 test".to_vec());
        let b = Asset::new(AssetKind::Pdf, "b.pdf", b"%PDF-1.7 test".to_vec());
        assert_eq!(a.id, b.id);
        assert_eq!(a.id.as_str().len(), 64);
        assert_eq!(AssetId::parse(a.id.as_str()), Some(a.id.clone()));
        assert_eq!(AssetId::parse("../evil"), None);
        // Bekannter Wert: SHA-256("abc").
        assert_eq!(
            AssetId::of(b"abc").as_str(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
