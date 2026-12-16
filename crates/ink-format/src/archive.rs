//! Ganzen Notizordner als ZIP sichern.

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// Packt alle Dateien unter `src` (rekursiv) nach `dest`. Ordner, für die
/// `skip_dir` (relativer Pfad) `true` liefert, werden ausgelassen. Liefert die Dateizahl.
/// Geschrieben wird zuerst in `dest.tmp`, danach umbenannt.
///
/// # Errors
/// Bei Lese- oder Schreibfehlern.
pub fn zip_folder(src: &Path, dest: &Path, skip_dir: &dyn Fn(&Path) -> bool) -> io::Result<usize> {
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    let result = (|| -> io::Result<usize> {
        let mut zip = ZipWriter::new(File::create(&tmp)?);
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .large_file(true);
        let mut count = 0;
        let mut stack = vec![src.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let mut entries: Vec<_> = std::fs::read_dir(&dir)?.filter_map(Result::ok).collect();
            entries.sort_by_key(std::fs::DirEntry::file_name);
            for e in entries {
                let path = e.path();
                // Das Ziel selbst nicht mitpacken, falls es im Ordner liegt.
                if path == tmp || path == dest {
                    continue;
                }
                let Ok(rel) = path.strip_prefix(src) else {
                    continue;
                };
                let ty = e.file_type()?;
                if ty.is_dir() {
                    if !skip_dir(rel) {
                        stack.push(path);
                    }
                } else if ty.is_file() {
                    let name = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy())
                        .collect::<Vec<_>>()
                        .join("/");
                    zip.start_file(name, opts).map_err(io::Error::other)?;
                    let mut f = File::open(&path)?;
                    io::copy(&mut f, &mut zip)?;
                    count += 1;
                }
            }
        }
        let mut file = zip.finish().map_err(io::Error::other)?;
        file.flush()?;
        file.sync_all()?;
        Ok(count)
    })();
    match result {
        Ok(n) => {
            std::fs::rename(&tmp, dest)?;
            Ok(n)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn zips_tree_and_skips_dirs() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path().join("notizen");
        std::fs::create_dir_all(root.join("Mathe")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::create_dir_all(root.join(".schreibapp/backups")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("a.snote"), b"A").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join("Mathe/b.snote"), b"BB").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join(".schreibapp/backups/x"), b"X").unwrap_or_else(|e| panic!("{e}"));
        let dest = dir.path().join("sicherung.zip");
        let n = zip_folder(&root, &dest, &|rel| rel.ends_with("backups"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(n, 2);
        let mut z = zip::ZipArchive::new(File::open(&dest).unwrap_or_else(|e| panic!("{e}")))
            .unwrap_or_else(|e| panic!("{e}"));
        let mut s = String::new();
        z.by_name("Mathe/b.snote")
            .unwrap_or_else(|e| panic!("{e}"))
            .read_to_string(&mut s)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(s, "BB");
        assert!(z.by_name(".schreibapp/backups/x").is_err());
        assert!(!dir.path().join("sicherung.zip.tmp").exists());
    }
}
