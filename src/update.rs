//! Installing a version of the game: the manifest (`files.txt`), the
//! Windows build downloaded next to the game with its size and SHA-256
//! checked, then unpacked over the installation.
//!
//! The manifest's Ed25519 signature (`files.txt.sig`) is not checked: the
//! public key is not published. The manifest comes over HTTPS from the
//! project's bucket, and the archive must match its size and hash.
//!
//! Files are replaced one by one: each is written beside its target as
//! `.qznew`, then renamed over it. A target that cannot be replaced (a
//! running program, such as the official launcher) is first renamed to
//! `.qzold`, which Windows allows for a running exe; `.qzold` files are
//! removed by the next update. The suffixes are the launcher's own: a `.old`
//! file is the user's.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::game::Install;
use crate::game_data;
use crate::releases::{self, ZIP_NAME};

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Reading the manifest.
    Preparing,
    Downloading {
        done: u64,
        total: u64,
    },
    Verifying,
    Installing {
        done: usize,
        total: usize,
    },
    /// Copying Quake Live's data (`game_data.rs`); no total while it is
    /// looked for.
    Data {
        done: u64,
        total: u64,
    },
    /// The version installed, if this was more than connecting the data,
    /// and what became of the data.
    Done {
        version: Option<String>,
        data: game_data::Outcome,
    },
    Failed(String),
    Cancelled,
}

impl Progress {
    /// The share done, 0..1, when known.
    pub fn fraction(&self) -> Option<f32> {
        match *self {
            Progress::Downloading { done, total } | Progress::Data { done, total } if total > 0 => {
                Some((done as f64 / total as f64) as f32)
            }
            Progress::Installing { done, total } if total > 0 => Some(done as f32 / total as f32),
            _ => None,
        }
    }
}

/// Why an update ended early.
enum Stop {
    /// The user stopped it; the game is as it was.
    Cancelled,
    Failed(String),
}

impl From<String> for Stop {
    fn from(error: String) -> Self {
        Stop::Failed(error)
    }
}

/// Installs `version` into `install`; reports to `sink` and returns when
/// finished. `cancel` stops it until the unpacking, which is quick and must
/// not leave the game half replaced. Quake Live's data is connected at the
/// end when it is missing, as in a new folder.
pub fn install(install: &Install, version: &str, cancel: Arc<AtomicBool>, sink: impl Fn(Progress)) {
    let result = run(install, version, &cancel, &sink);
    sink(match result {
        Ok(()) => Progress::Done {
            version: Some(version.to_owned()),
            data: data(install, &cancel, &sink),
        },
        Err(Stop::Cancelled) => Progress::Cancelled,
        Err(Stop::Failed(e)) => {
            log::warn!("update to {version}: {e}");
            Progress::Failed(e)
        }
    });
}

/// Only connects Quake Live's data to `install`; reports as `install` does.
pub fn connect_data(install: &Install, cancel: Arc<AtomicBool>, sink: impl Fn(Progress)) {
    sink(Progress::Done {
        version: None,
        data: data(install, &cancel, &sink),
    });
}

fn data(install: &Install, cancel: &AtomicBool, sink: &dyn Fn(Progress)) -> game_data::Outcome {
    game_data::connect(install, cancel, &|done, total| {
        sink(Progress::Data { done, total })
    })
}

fn run(
    install: &Install,
    version: &str,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> Result<(), Stop> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    sink(Progress::Preparing);
    let manifest = crate::win::https_get(&releases::files_url(version), 15_000, 1 << 20);
    if cancelled() {
        return Err(Stop::Cancelled);
    }
    let (status, body) = manifest?;
    if status != 200 {
        return Err(Stop::Failed(crate::tr!(
            format!("The files of version {version} are not available (HTTP {status})"),
            format!("Файлы версии {version} недоступны (HTTP {status})")
        )));
    }
    let entry = releases::parse_files(&String::from_utf8_lossy(&body))
        .into_iter()
        .find(|f| f.name == ZIP_NAME)
        .ok_or_else(|| {
            crate::tr!(
                format!("Version {version} has no Quake Zero build for Windows"),
                format!("У версии {version} нет сборки Quake Zero для Windows")
            )
        })?;

    std::fs::create_dir_all(&install.dir).map_err(|e| e.to_string())?;
    let part = install.dir.join("qz_launcher-download.part");
    let result = download(version, &entry, &part, cancel, sink);
    // Also when it was cancelled as the last piece came, or while the file
    // was checked: nothing is replaced yet.
    if cancelled() {
        let _ = std::fs::remove_file(&part);
        return Err(Stop::Cancelled);
    }
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e.into());
    }

    if install.running() {
        let _ = std::fs::remove_file(&part);
        return Err(Stop::Failed(
            crate::tr!(
                "Close the game before updating it",
                "Закройте игру перед обновлением"
            )
            .into(),
        ));
    }
    let unpacked = unpack(&part, &install.dir, sink);
    let _ = std::fs::remove_file(&part);
    unpacked?;
    install.set_version(version).map_err(|e| e.to_string())?;
    Ok(())
}

fn download(
    version: &str,
    entry: &releases::FileEntry,
    part: &Path,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> Result<(), String> {
    let mut file = std::io::BufWriter::new(std::fs::File::create(part).map_err(|e| e.to_string())?);
    let mut hash = crate::win::Sha256::new()?;
    let mut done = 0u64;
    let mut reported = 0u64;
    let total = entry.size;
    sink(Progress::Downloading { done: 0, total });
    let status = crate::win::https_stream(
        &releases::file_url(version, ZIP_NAME),
        30_000,
        |chunk, _| {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            file.write_all(chunk).map_err(|e| e.to_string())?;
            hash.update(chunk)?;
            done += chunk.len() as u64;
            if done > total {
                return Err("the file is larger than the manifest says".into());
            }
            // About every 1 % (and the end), not for each 64 KB piece.
            if done - reported >= total / 100 || done == total {
                reported = done;
                sink(Progress::Downloading { done, total });
            }
            Ok(())
        },
    )?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    sink(Progress::Verifying);
    if done != total {
        return Err(crate::tr!(
            format!("The download is incomplete ({done} of {total} bytes)"),
            format!("Файл скачан не полностью ({done} из {total} байт)")
        ));
    }
    let digest = crate::win::hex(&hash.finish()?);
    if digest != entry.sha256 {
        return Err(crate::tr!(
            "The downloaded file is damaged (SHA-256 does not match)",
            "Скачанный файл повреждён (SHA-256 не совпадает)"
        )
        .into());
    }
    Ok(())
}

/// Unpacks the archive over `dir`.
fn unpack(archive: &Path, dir: &Path, sink: &dyn Fn(Progress)) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("unreadable archive: {e}"))?;
    let total = zip.len();
    let mut cleaned = std::collections::HashSet::new();
    for i in 0..total {
        sink(Progress::Installing { done: i, total });
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        // A name that would leave the folder (`..`, a drive) is refused.
        let Some(relative) = entry.enclosed_name() else {
            return Err(format!("unsafe name in the archive: {}", entry.name()));
        };
        let target = dir.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            if cleaned.insert(parent.to_path_buf()) {
                remove_leftovers(parent);
            }
        }
        let fresh = with_suffix(&target, FRESH);
        write_entry(&mut entry, &fresh)
            .and_then(|()| replace(&fresh, &target))
            .map_err(|e| {
                let _ = std::fs::remove_file(&fresh);
                format!("{}: {e}", target.display())
            })?;
    }
    sink(Progress::Installing { done: total, total });
    Ok(())
}

/// Writes a file of the archive as `path`.
fn write_entry(entry: &mut impl Read, path: &Path) -> std::io::Result<()> {
    let mut out = std::fs::File::create(path)?;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = entry.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buf[..n])?;
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

/// The suffix of a file being written, and of one moved aside.
pub const FRESH: &str = "qznew";
const ASIDE: &str = "qzold";

/// Puts `fresh` in place of `target`; a target in use is moved aside first,
/// and back when `fresh` cannot take its place.
fn replace(fresh: &Path, target: &Path) -> std::io::Result<()> {
    match std::fs::rename(fresh, target) {
        Err(_) if target.exists() => {
            let aside = with_suffix(target, ASIDE);
            let _ = std::fs::remove_file(&aside);
            std::fs::rename(target, &aside)?;
            std::fs::rename(fresh, target).inspect_err(|_| {
                if let Err(e) = std::fs::rename(&aside, target) {
                    log::error!("cannot put {} back: {e}", target.display());
                }
            })
        }
        done => done,
    }
}

/// Removes what an earlier update left in `dir`: files moved aside, and
/// those it did not finish.
fn remove_leftovers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == ASIDE || e == FRESH) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qz_launcher_test_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unpacks_over_the_installation() {
        let dir = temp_dir("unpack");
        let archive = dir.join("a.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            z.start_file("bin/game.exe", options).unwrap();
            z.write_all(b"new exe").unwrap();
            z.start_file("baseqz/pak01.pk3", options).unwrap();
            z.write_all(b"new pak").unwrap();
            z.finish().unwrap();
        }
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("bin")).unwrap();
        std::fs::write(game.join("bin/game.exe"), b"old exe").unwrap();
        std::fs::write(game.join("bin/keep.txt"), b"mine").unwrap();
        let steps = std::cell::RefCell::new(Vec::new());
        unpack(&archive, &game, &|p| steps.borrow_mut().push(p)).unwrap();
        assert_eq!(
            std::fs::read(game.join("bin/game.exe")).unwrap(),
            b"new exe"
        );
        assert_eq!(
            std::fs::read(game.join("baseqz/pak01.pk3")).unwrap(),
            b"new pak"
        );
        assert_eq!(std::fs::read(game.join("bin/keep.txt")).unwrap(), b"mine");
        assert!(!game.join("bin/game.exe.qznew").exists());
        assert_eq!(
            steps.borrow().last(),
            Some(&Progress::Installing { done: 2, total: 2 })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removes_only_its_own_leftovers() {
        let dir = temp_dir("leftovers");
        let archive = dir.join("a.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            z.start_file("baseqz/pak01.pk3", options).unwrap();
            z.write_all(b"new pak").unwrap();
            z.finish().unwrap();
        }
        let game = dir.join("game");
        std::fs::create_dir_all(game.join("baseqz")).unwrap();
        let file = |name: &str| game.join("baseqz").join(name);
        for name in [
            "autoexec.cfg.old",
            "pak01.pk3.old",
            "pak00.pk3.qzold",
            "pak00.pk3.qznew",
        ] {
            std::fs::write(file(name), b"x").unwrap();
        }
        unpack(&archive, &game, &|_| {}).unwrap();
        assert!(file("autoexec.cfg.old").exists(), "the user's own");
        assert!(file("pak01.pk3.old").exists(), "the user's own");
        assert!(!file("pak00.pk3.qzold").exists());
        assert!(!file("pak00.pk3.qznew").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_replaced_stays() {
        let dir = temp_dir("replace");
        let target = dir.join("game.exe");
        std::fs::write(&target, b"old exe").unwrap();
        // Nothing to put in its place: both renames fail.
        assert!(replace(&dir.join("game.exe.qznew"), &target).is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"old exe");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_names_leaving_the_folder() {
        let dir = temp_dir("unsafe");
        let archive = dir.join("a.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            z.start_file("../evil.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"x").unwrap();
            z.finish().unwrap();
        }
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        assert!(unpack(&archive, &game, &|_| {}).is_err());
        assert!(!dir.join("evil.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn progress_fractions() {
        assert_eq!(
            Progress::Downloading {
                done: 50,
                total: 200
            }
            .fraction(),
            Some(0.25)
        );
        assert_eq!(Progress::Verifying.fraction(), None);
    }
}
