//! Nur eine Schreibapp gleichzeitig (Single-Instance).
//!
//! Die erste Instanz hält eine exklusive Sperre auf `instanz.lock` im lokalen
//! Datenordner und lauscht auf einem Port nur auf `127.0.0.1`. Port und ein
//! zufälliges Token stehen in `instanz.json`. Ein zweiter Start bekommt die
//! Sperre nicht, schickt seine Dateipfade (mit Token) an die erste Instanz und
//! beendet sich. Die erste öffnet die Dateien als Tabs und holt ihr Fenster nach vorn.
//!
//! Die Sperre hängt am Datei-Handle: Stürzt die App ab, gibt das Betriebssystem
//! sie frei, und der nächste Start wird wieder die erste Instanz. Alles bleibt
//! lokal; ohne gültiges Token wird nichts angenommen.

use crossbeam_channel::{Receiver, Sender};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const MAGIC: &str = "schreibapp-instanz 1";
const LOCK_FILE: &str = "instanz.lock";
const INFO_FILE: &str = "instanz.json";
/// Höchstgröße einer Nachricht (viele lange Pfade passen hinein).
const MAX_MESSAGE: u64 = 256 * 1024;

#[derive(serde::Serialize, serde::Deserialize)]
struct Info {
    port: u16,
    token: String,
}

/// Die laufende (erste) Instanz: empfängt Dateien von späteren Starts.
pub(crate) struct Instance {
    rx: Receiver<Vec<PathBuf>>,
    ctx: Arc<OnceLock<egui::Context>>,
    _lock: File,
}

impl Instance {
    /// Damit eingehende Dateien sofort einen Frame auslösen.
    pub(crate) fn set_context(&self, ctx: &egui::Context) {
        let _ = self.ctx.set(ctx.clone());
    }

    /// Dateien, die andere Starts übergeben haben (leere Liste = nur nach vorne holen).
    pub(crate) fn poll(&self) -> Vec<Vec<PathBuf>> {
        self.rx.try_iter().collect()
    }
}

pub(crate) enum Start {
    /// Diese Instanz ist die erste.
    Primary(Instance),
    /// Die Dateien wurden an die laufende Instanz übergeben – beenden.
    Forwarded,
    /// Single-Instance nicht möglich (z. B. Datenordner nicht beschreibbar):
    /// normal starten; die Dateisperren schützen trotzdem vor Doppelbearbeitung.
    Standalone,
}

/// Pfade aus den Startparametern (Explorer: Doppelklick, „Öffnen mit“, Ziehen aufs
/// Programmsymbol). Relative Pfade werden zum aktuellen Ordner aufgelöst;
/// Optionen (`--…`) werden ignoriert.
pub(crate) fn paths_from_args(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<PathBuf> {
    args.into_iter()
        .skip(1)
        .filter(|a| !a.to_string_lossy().starts_with("--"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| std::path::absolute(&p).unwrap_or(p))
        .collect()
}

/// Startet als erste Instanz oder übergibt `paths` an die laufende.
pub(crate) fn start(dir: &Path, paths: &[PathBuf]) -> Start {
    match try_start(dir, paths) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("Single-Instance nicht verfügbar: {e}");
            Start::Standalone
        }
    }
}

fn try_start(dir: &Path, paths: &[PathBuf]) -> std::io::Result<Start> {
    std::fs::create_dir_all(dir)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(LOCK_FILE))?;
    match lock.try_lock() {
        Ok(()) => become_primary(dir, lock).map(Start::Primary),
        Err(std::fs::TryLockError::WouldBlock) => {
            // Die erste Instanz startet evtl. gerade noch: kurz auf ihre Daten warten.
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match forward(dir, paths) {
                    Ok(()) => return Ok(Start::Forwarded),
                    Err(e) if Instant::now() >= deadline => return Err(e),
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        }
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

fn new_token() -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(uuid::Uuid::now_v7().as_bytes());
    h.update(std::process::id().to_le_bytes());
    h.update(format!("{:?}", Instant::now()).as_bytes());
    h.update(format!("{:p}", &h).as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn become_primary(dir: &Path, lock: File) -> std::io::Result<Instance> {
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    let port = listener.local_addr()?.port();
    let token = new_token();
    let info = serde_json::to_vec(&Info {
        port,
        token: token.clone(),
    })
    .map_err(std::io::Error::other)?;
    let tmp = dir.join(format!("{INFO_FILE}.tmp"));
    std::fs::write(&tmp, info)?;
    std::fs::rename(&tmp, dir.join(INFO_FILE))?;
    let (tx, rx) = crossbeam_channel::unbounded();
    let ctx: Arc<OnceLock<egui::Context>> = Arc::new(OnceLock::new());
    let wake = Arc::clone(&ctx);
    std::thread::Builder::new()
        .name("einzelinstanz".into())
        .spawn(move || serve(&listener, &token, &tx, &wake))?;
    Ok(Instance {
        rx,
        ctx,
        _lock: lock,
    })
}

fn serve(
    listener: &TcpListener,
    token: &str,
    tx: &Sender<Vec<PathBuf>>,
    wake: &OnceLock<egui::Context>,
) {
    for conn in listener.incoming() {
        let Ok(mut conn) = conn else { continue };
        match read_request(&conn, token) {
            Some(paths) => {
                let _ = conn.write_all(b"ok\n");
                if tx.send(paths).is_err() {
                    return;
                }
                if let Some(ctx) = wake.get() {
                    ctx.request_repaint();
                }
            }
            None => {
                let _ = conn.write_all(b"nein\n");
            }
        }
    }
}

fn read_request(conn: &TcpStream, token: &str) -> Option<Vec<PathBuf>> {
    conn.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut text = String::new();
    BufReader::new(conn.take(MAX_MESSAGE))
        .read_to_string(&mut text)
        .ok()?;
    let mut lines = text.lines();
    if lines.next()? != MAGIC || lines.next()? != token {
        return None;
    }
    Some(lines.filter(|l| !l.is_empty()).map(PathBuf::from).collect())
}

fn forward(dir: &Path, paths: &[PathBuf]) -> std::io::Result<()> {
    let info: Info = serde_json::from_slice(&std::fs::read(dir.join(INFO_FILE))?)
        .map_err(std::io::Error::other)?;
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, info.port));
    let mut conn = TcpStream::connect_timeout(&addr, Duration::from_secs(1))?;
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut msg = format!("{MAGIC}\n{}\n", info.token);
    for p in paths {
        msg.push_str(&p.to_string_lossy());
        msg.push('\n');
    }
    // Die laufende Instanz darf ihr Fenster nach vorne holen.
    ink_input::system::allow_foreground_any();
    conn.write_all(msg.as_bytes())?;
    conn.shutdown(std::net::Shutdown::Write)?;
    let mut reply = String::new();
    BufReader::new(conn).read_line(&mut reply)?;
    if reply.trim() == "ok" {
        Ok(())
    } else {
        Err(std::io::Error::other("Laufende Instanz hat abgelehnt"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(inst: &Instance) -> Vec<Vec<PathBuf>> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let got = inst.poll();
            if !got.is_empty() || Instant::now() > deadline {
                return got;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn second_start_hands_files_to_the_first() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("daten");
        let Start::Primary(first) = start(&dir, &[]) else {
            panic!("erste Instanz erwartet");
        };
        let file = tmp.path().join("Übung 1 – Lösung.pdf");
        assert!(matches!(
            start(&dir, std::slice::from_ref(&file)),
            Start::Forwarded
        ));
        assert_eq!(wait_for(&first), vec![vec![file]]);
        // Nur „nach vorne holen“ ohne Datei.
        assert!(matches!(start(&dir, &[]), Start::Forwarded));
        assert_eq!(wait_for(&first), vec![Vec::<PathBuf>::new()]);

        // Absturz/Beenden: Sperre weg → nächster Start ist wieder die erste Instanz.
        drop(first);
        assert!(matches!(start(&dir, &[]), Start::Primary(_)));
    }

    #[test]
    fn wrong_token_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let Start::Primary(first) = start(tmp.path(), &[]) else {
            panic!("erste Instanz erwartet");
        };
        let info: Info =
            serde_json::from_slice(&std::fs::read(tmp.path().join(INFO_FILE)).unwrap()).unwrap();
        let mut c = TcpStream::connect(SocketAddr::from((Ipv4Addr::LOCALHOST, info.port))).unwrap();
        c.write_all(format!("{MAGIC}\nfalsch\nC:\\x.pdf\n").as_bytes())
            .unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let mut reply = String::new();
        BufReader::new(c).read_line(&mut reply).unwrap();
        assert_eq!(reply.trim(), "nein");
        assert!(first.poll().is_empty());
    }

    #[test]
    fn start_parameters_become_absolute_paths() {
        let args = ["schreibapp.exe", "--egal", "Blatt 1.pdf", ""].map(std::ffi::OsString::from);
        let paths = paths_from_args(args);
        assert_eq!(paths.len(), 1);
        assert!(paths[0].is_absolute());
        assert!(paths[0].ends_with("Blatt 1.pdf"));
    }
}
