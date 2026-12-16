//! Stabile IDs (UUID v7, zeitlich sortierbar).

use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            #[must_use]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }

            /// Feste ID aus einem Startwert (gleicher Wert → gleiche ID), z. B.
            /// damit eine frisch geöffnete PDF bei jedem Öffnen dieselben IDs hat.
            #[must_use]
            pub fn derived(seed: &str) -> Self {
                use sha2::{Digest, Sha256};
                let d = Sha256::digest(seed.as_bytes());
                let mut b = [0u8; 16];
                b.copy_from_slice(&d[..16]);
                Self(uuid::Builder::from_random_bytes(b).into_uuid())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

id_type!(DocumentId);
id_type!(PageId);
id_type!(LayerId);
id_type!(ItemId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_ids_are_stable_and_distinct() {
        assert_eq!(PageId::derived("a/1"), PageId::derived("a/1"));
        assert_ne!(PageId::derived("a/1"), PageId::derived("a/2"));
    }
}
