//! Netze einer Seite in Blöcken („Chunks“), damit Änderungen nur den
//! betroffenen Teil neu tessellieren und auf die GPU laden.
//!
//! Ein Block fasst bis zu [`CHUNK_SIZE`] aufeinanderfolgende Striche in
//! Zeichenreihenfolge zusammen. Weil die Blöcke zusammenhängende Abschnitte
//! der Elementliste sind, bleibt die Überdeckung (später gezeichnet = oben)
//! exakt erhalten. Beim Abgleich mit der aktuellen Elementliste
//! ([`ChunkedMesh::sync`]) werden nur Blöcke neu aufgebaut, deren Inhalt sich
//! geändert hat; reines Anhängen (neuer Strich) erweitert den Block, ohne die
//! vorhandenen Striche neu zu tessellieren.
//!
//! Striche gelten als unveränderlich: Jede Bearbeitung erzeugt neue IDs
//! (Teilen) oder entfernt/fügt Elemente ein (Undo). Eine Änderung in place
//! müsste die ID wechseln oder [`ChunkedMesh::clear`] aufrufen.

use crate::id::ItemId;
use crate::stroke::Stroke;
use crate::tessellate::{self, LayeredMesh, TessOptions};
use std::collections::HashMap;
use std::sync::Arc;

/// Zielgröße eines Blocks in Strichen.
pub const CHUNK_SIZE: usize = 32;
/// Ab dieser Größe wird ein Block geteilt.
const CHUNK_MAX: usize = CHUNK_SIZE * 2;

/// Ein Block: Netz einer zusammenhängenden Folge von Strichen.
#[derive(Debug, Clone)]
pub struct MeshChunk {
    /// Global eindeutiger Schlüssel (für den GPU-Cache).
    pub key: u64,
    /// Ändert sich bei jeder Neuerzeugung des Netzes.
    pub revision: u64,
    pub mesh: Arc<LayeredMesh>,
    ids: Vec<ItemId>,
}

/// Was ein Abgleich getan hat (für Tests, Benchmarks und Diagnose).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncStats {
    /// Neu tessellierte Striche.
    pub tessellated: usize,
    /// Neu erzeugte Blöcke (müssen auf die GPU).
    pub rebuilt_chunks: usize,
    /// Dreiecke in den neu erzeugten Blöcken.
    pub rebuilt_triangles: usize,
    /// Vertices in den neu erzeugten Blöcken (Upload-Menge).
    pub rebuilt_vertices: usize,
}

/// Zähler für Schlüssel und Revisionen (eine Instanz pro App, über alle Seiten).
#[derive(Debug, Default)]
pub struct Counter(u64);

impl Counter {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Alle Blöcke einer Seite in Zeichenreihenfolge.
#[derive(Debug, Default, Clone)]
pub struct ChunkedMesh {
    chunks: Vec<MeshChunk>,
}

impl ChunkedMesh {
    #[must_use]
    pub fn chunks(&self) -> &[MeshChunk] {
        &self.chunks
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
    }

    /// Gleicht die Blöcke mit der aktuellen Strichliste (Zeichenreihenfolge) ab.
    pub fn sync(&mut self, strokes: &[&Stroke], counter: &mut Counter) -> SyncStats {
        let mut stats = SyncStats::default();
        let Some(groups) = self.assign(strokes) else {
            // Neuaufbau (erster Aufruf oder Reihenfolge nicht mehr blockweise zusammenhängend).
            self.chunks = strokes
                .chunks(CHUNK_SIZE)
                .map(|group| build_chunk(None, group, counter, &mut stats))
                .collect();
            return stats;
        };

        let old = std::mem::take(&mut self.chunks);
        for (chunk, group) in old.into_iter().zip(groups) {
            if group.is_empty() {
                continue;
            }
            let unchanged = chunk.ids.len() == group.len()
                && chunk.ids.iter().zip(&group).all(|(id, s)| *id == s.id);
            if unchanged {
                self.chunks.push(chunk);
                continue;
            }
            if group.len() > CHUNK_MAX {
                for part in group.chunks(CHUNK_SIZE) {
                    self.chunks
                        .push(build_chunk(None, part, counter, &mut stats));
                }
                continue;
            }
            let appended = group.len() > chunk.ids.len()
                && chunk.ids.iter().zip(&group).all(|(id, s)| *id == s.id);
            if appended {
                let mut chunk = chunk;
                let tail = &group[chunk.ids.len()..];
                let mesh = Arc::make_mut(&mut chunk.mesh);
                for s in tail {
                    tessellate::tessellate_stroke(mesh, s, TessOptions::default());
                    chunk.ids.push(s.id);
                }
                stats.tessellated += tail.len();
                count(&mut stats, &chunk.mesh);
                chunk.revision = counter.next();
                self.chunks.push(chunk);
                continue;
            }
            self.chunks
                .push(build_chunk(Some(chunk.key), &group, counter, &mut stats));
        }
        stats
    }

    /// Ordnet jeden Strich einem bestehenden Block zu. Neue Striche kommen in
    /// den Block ihres Vorgängers. `None`, wenn ein Neuaufbau nötig ist.
    fn assign<'a>(&self, strokes: &[&'a Stroke]) -> Option<Vec<Vec<&'a Stroke>>> {
        if self.chunks.is_empty() {
            return None;
        }
        let mut index: HashMap<ItemId, usize> = HashMap::with_capacity(strokes.len());
        for (c, chunk) in self.chunks.iter().enumerate() {
            for id in &chunk.ids {
                index.insert(*id, c);
            }
        }
        let mut groups: Vec<Vec<&Stroke>> = vec![Vec::new(); self.chunks.len()];
        let mut current = 0usize;
        for s in strokes {
            if let Some(&c) = index.get(&s.id) {
                if c < current {
                    return None;
                }
                current = c;
            }
            groups.get_mut(current)?.push(s);
        }
        Some(groups)
    }
}

fn count(stats: &mut SyncStats, mesh: &LayeredMesh) {
    stats.rebuilt_chunks += 1;
    stats.rebuilt_triangles += mesh.ink.triangle_count() + mesh.highlight.triangle_count();
    stats.rebuilt_vertices += mesh.ink.positions.len() + mesh.highlight.positions.len();
}

fn build_chunk(
    key: Option<u64>,
    strokes: &[&Stroke],
    counter: &mut Counter,
    stats: &mut SyncStats,
) -> MeshChunk {
    let mut mesh = LayeredMesh::default();
    for s in strokes {
        tessellate::tessellate_stroke(&mut mesh, s, TessOptions::default());
    }
    stats.tessellated += strokes.len();
    count(stats, &mesh);
    MeshChunk {
        key: key.unwrap_or_else(|| counter.next()),
        revision: counter.next(),
        mesh: Arc::new(mesh),
        ids: strokes.iter().map(|s| s.id).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::{StrokePoint, StrokeStyle};

    fn stroke(i: usize) -> Stroke {
        let mut s = Stroke::new(StrokeStyle::default());
        s.push(StrokePoint::new(i as f32, 0.0, 0.5), 0.0);
        s.push(StrokePoint::new(i as f32 + 5.0, 3.0, 0.5), 0.0);
        s
    }

    /// Gesamtnetz in Blockreihenfolge muss dem Netz der ganzen Liste entsprechen.
    fn assert_matches(cm: &ChunkedMesh, strokes: &[Stroke]) {
        let mut whole = LayeredMesh::default();
        for s in strokes {
            tessellate::tessellate_stroke(&mut whole, s, TessOptions::default());
        }
        let mut joined = LayeredMesh::default();
        for c in cm.chunks() {
            joined.ink.append(&c.mesh.ink);
            joined.highlight.append(&c.mesh.highlight);
        }
        assert_eq!(joined, whole);
    }

    fn refs(v: &[Stroke]) -> Vec<&Stroke> {
        v.iter().collect()
    }

    #[test]
    fn only_changed_chunks_are_rebuilt() {
        let mut counter = Counter::default();
        let mut strokes: Vec<Stroke> = (0..200).map(stroke).collect();
        let mut cm = ChunkedMesh::default();
        let st = cm.sync(&refs(&strokes), &mut counter);
        assert_eq!(st.tessellated, 200);
        assert_eq!(cm.chunks().len(), 200usize.div_ceil(CHUNK_SIZE));
        assert_matches(&cm, &strokes);

        // Unverändert: nichts zu tun.
        assert_eq!(cm.sync(&refs(&strokes), &mut counter), SyncStats::default());

        // Strich 70 wird in zwei Teile geteilt → nur sein Block wird neu gebaut.
        let keys: Vec<u64> = cm.chunks().iter().map(|c| c.key).collect();
        strokes.splice(70..71, [stroke(1000), stroke(1001)]);
        let st = cm.sync(&refs(&strokes), &mut counter);
        assert_eq!(st.rebuilt_chunks, 1);
        assert_eq!(st.tessellated, CHUNK_SIZE + 1);
        assert_eq!(cm.chunks().iter().map(|c| c.key).collect::<Vec<_>>(), keys);
        assert_matches(&cm, &strokes);

        // Entfernen am Blockanfang und Löschen eines ganzen Blocks.
        strokes.drain(0..CHUNK_SIZE);
        let st = cm.sync(&refs(&strokes), &mut counter);
        assert!(st.rebuilt_chunks <= 1);
        assert_matches(&cm, &strokes);
    }

    #[test]
    fn appending_tessellates_only_the_new_stroke() {
        let mut counter = Counter::default();
        let mut strokes: Vec<Stroke> = (0..40).map(stroke).collect();
        let mut cm = ChunkedMesh::default();
        cm.sync(&refs(&strokes), &mut counter);
        strokes.push(stroke(41));
        let st = cm.sync(&refs(&strokes), &mut counter);
        assert_eq!(st.tessellated, 1);
        assert_matches(&cm, &strokes);
        // Wächst ein Block zu stark, wird er geteilt.
        for i in 0..80 {
            strokes.push(stroke(100 + i));
            cm.sync(&refs(&strokes), &mut counter);
        }
        assert!(cm.chunks().iter().all(|c| c.ids.len() <= CHUNK_MAX));
        assert_matches(&cm, &strokes);
    }

    #[test]
    fn undo_restoring_items_keeps_order() {
        let mut counter = Counter::default();
        let strokes: Vec<Stroke> = (0..100).map(stroke).collect();
        let mut cm = ChunkedMesh::default();
        cm.sync(&refs(&strokes), &mut counter);
        let mut fewer = strokes.clone();
        fewer.drain(10..60);
        cm.sync(&refs(&fewer), &mut counter);
        assert_matches(&cm, &fewer);
        cm.sync(&refs(&strokes), &mut counter);
        assert_matches(&cm, &strokes);
        // Umsortierung erzwingt Neuaufbau, bleibt aber korrekt.
        let mut reversed = strokes.clone();
        reversed.reverse();
        cm.sync(&refs(&reversed), &mut counter);
        assert_matches(&cm, &reversed);
    }
}
