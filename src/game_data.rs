//! Quake Live's `pak00.pk3`, which Quake Zero needs in its `baseqz` and its
//! builds do not carry: found in the Steam libraries, or chosen by the user,
//! and put there.
//!
//! On one drive it is a hard link, which is made at once and takes no
//! space; elsewhere (another drive, a file system without links) a copy of
//! about 1 GB, written beside its target as `.qznew` and renamed when it is
//! complete. A `pak00.pk3` already there is never touched.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::failure::Failure;
use crate::game::Install;

pub const PAK: &str = "pak00.pk3";
/// Quake Live's own copy, in a Steam library.
const IN_LIBRARY: &str = r"steamapps\common\Quake Live\baseq3\pak00.pk3";
const GAME_IN_LIBRARY: &str = r"steamapps\common\Quake Live";
/// What tells Quake Live's archive from others, whatever its name: its game
/// types and a map. Neither Quake Zero's own archives nor Quake III's have
/// both.
const MARKS: [&str; 2] = ["scripts/factories.txt", "maps/campgrounds.bsp"];

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// It was there already.
    Present,
    Linked,
    Copied,
    /// No Steam library has Quake Live (or not all of it yet).
    NotFound,
    Cancelled,
    Failed(Failure),
}

/// Puts `pak00.pk3` into `install` when it is missing: the file `chosen` by
/// the user, else the one of the Steam libraries. `sink` gets the bytes
/// copied and their total; `cancel` stops the copying.
pub fn connect(
    install: &Install,
    chosen: Option<&Path>,
    cancel: &AtomicBool,
    sink: &dyn Fn(u64, u64),
) -> Outcome {
    if install.has_data() {
        return Outcome::Present;
    }
    let source = match chosen {
        Some(file) => match check(file) {
            Ok(()) => Some(file.to_path_buf()),
            Err(e) => {
                log::warn!("{e}");
                return Outcome::Failed(e);
            }
        },
        None => find(),
    };
    let outcome = match source {
        Some(source) => {
            log::info!("{PAK}: from {}", source.display());
            connect_from(&source, &install.base(), cancel, sink)
        }
        None => Outcome::NotFound,
    };
    log::info!("{PAK}: {outcome:?}");
    outcome
}

/// Quake Live's folder: the one with its data, else any (Steam may still be
/// downloading it).
pub fn quake_live() -> Option<PathBuf> {
    let whole = find().and_then(|pak| Some(pak.parent()?.parent()?.to_path_buf()));
    whole.or_else(|| {
        folders()
            .into_iter()
            .map(|folder| folder.join(GAME_IN_LIBRARY))
            .find(|dir| dir.is_dir())
    })
}

/// Quake Live's `pak00.pk3` in the first Steam library that has it whole.
fn find() -> Option<PathBuf> {
    folders()
        .into_iter()
        .map(|folder| folder.join(IN_LIBRARY))
        .find(|pak| pak.is_file() && is_whole(pak))
}

/// The Steam libraries.
fn folders() -> Vec<PathBuf> {
    let Some(steam) = crate::steam::steam_dir() else {
        return Vec::new();
    };
    let list = std::fs::read(steam.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut folders = libraries(&String::from_utf8_lossy(&list));
    // Steam's own folder is a library too, also when the list is unreadable.
    folders.push(steam);
    folders
}

/// The folders of `libraryfolders.vdf`: its `"path"  "D:\\SteamLibrary"`
/// lines.
fn libraries(vdf: &str) -> Vec<PathBuf> {
    vdf.lines()
        .filter_map(|line| {
            let value = line.trim().strip_prefix("\"path\"")?.trim();
            let value = value.strip_prefix('"')?.strip_suffix('"')?;
            Some(PathBuf::from(value.replace(r"\\", r"\")))
        })
        .collect()
}

/// Whether the archive's directory, which is at its end, can be read: not so
/// in a file Steam is still writing.
fn is_whole(pak: &Path) -> bool {
    let archive = open(pak);
    if let Err(e) = &archive {
        log::warn!("{}: {e}", pak.display());
    }
    archive.is_ok()
}

type Archive = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

fn open(pak: &Path) -> zip::result::ZipResult<Archive> {
    zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(pak)?))
}

/// Whether `file` is Quake Live's `pak00.pk3`, whole.
fn check(file: &Path) -> Result<(), Failure> {
    let archive = match open(file) {
        Ok(archive) => archive,
        Err(zip::result::ZipError::Io(e)) => return Err(Failure::io(not_connected(), file, &e)),
        Err(e) => return Err(other_file(file).detail("error", e)),
    };
    match MARKS
        .iter()
        .find(|name| archive.index_for_name(name).is_none())
    {
        Some(name) => Err(other_file(file).detail("error", format!("no {name} in it"))),
        None => Ok(()),
    }
}

fn not_connected() -> &'static str {
    tr!("pak00.pk3 was not connected", "pak00.pk3 не подключён")
}

/// The user chose something else, or an incomplete file.
fn other_file(file: &Path) -> Failure {
    Failure::new(
        not_connected(),
        tr!(
            "the chosen file is not pak00.pk3 of Quake Live, or it is damaged",
            "выбранный файл — не pak00.pk3 из Quake Live, или он повреждён"
        ),
    )
    .hint(tr!(
        "The right one is in the baseq3 folder of Quake Live and takes about 920 MB. Choose another file on the game's card.",
        "Нужный лежит в папке baseq3 игры Quake Live и занимает около 920 МБ. Выберите другой файл на карточке игры."
    ))
    .detail("file", file.display())
}

fn connect_from(
    source: &Path,
    base: &Path,
    cancel: &AtomicBool,
    sink: &dyn Fn(u64, u64),
) -> Outcome {
    if let Err(e) = std::fs::create_dir_all(base) {
        return Outcome::Failed(Failure::io(what(), base, &e));
    }
    let target = base.join(PAK);
    match std::fs::hard_link(source, &target) {
        Ok(()) => return Outcome::Linked,
        Err(e) => log::info!("{PAK}: no hard link ({e}), copying"),
    }
    // The suffix of the game's updates, which remove what was left of it.
    let fresh = base.join(format!("{PAK}.{}", crate::update::FRESH));
    let copied = copy(source, &fresh, cancel, sink).and_then(|whole| {
        if whole {
            std::fs::rename(&fresh, &target).map_err(|e| Failure::io(what(), &target, &e))?;
        }
        Ok(whole)
    });
    if !matches!(copied, Ok(true)) {
        let _ = std::fs::remove_file(&fresh);
    }
    match copied {
        Ok(true) => Outcome::Copied,
        Ok(false) => Outcome::Cancelled,
        Err(e) => Outcome::Failed(e.detail("from", source.display())),
    }
}

/// What failed, for a `Failure`.
fn what() -> &'static str {
    tr!(
        "pak00.pk3 of Quake Live could not be copied",
        "Не удалось скопировать pak00.pk3 из Quake Live"
    )
}

/// Copies `source` as `target`; false when it was cancelled.
fn copy(
    source: &Path,
    target: &Path,
    cancel: &AtomicBool,
    sink: &dyn Fn(u64, u64),
) -> Result<bool, Failure> {
    let unread = |e: std::io::Error| Failure::io(what(), source, &e);
    let unwritten = |e: std::io::Error| Failure::io(what(), target, &e);
    let mut from = std::fs::File::open(source).map_err(unread)?;
    let total = from.metadata().map_err(unread)?.len();
    let mut to = std::fs::File::create(target).map_err(unwritten)?;
    let mut buf = vec![0u8; 1 << 20];
    let (mut done, mut reported) = (0u64, 0u64);
    sink(0, total);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let copied = |f: Failure| f.detail("copied", format!("{done} of {total} bytes"));
        let n = from.read(&mut buf).map_err(|e| copied(unread(e)))?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n]).map_err(|e| copied(unwritten(e)))?;
        done += n as u64;
        // About every 1 % (and the end), not for each piece.
        if done - reported >= total / 100 || done == total {
            reported = done;
            sink(done, total);
        }
    }
    if done != total {
        return Err(unread(std::io::ErrorKind::UnexpectedEof.into()));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("qz_launcher_data_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_the_steam_libraries() {
        let vdf = r#""libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"label"		""
		"apps"
		{
			"282440"		"1129957635"
		}
	}
	"1"
	{
		"path"		"E:\\Игры\\SteamLibrary"
	}
}
"#;
        assert_eq!(
            libraries(vdf),
            [
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"E:\Игры\SteamLibrary")
            ]
        );
        assert!(libraries("").is_empty());
    }

    #[test]
    fn a_cut_archive_is_not_whole() {
        let dir = temp_dir("whole");
        let pak = dir.join(PAK);
        let mut z = zip::ZipWriter::new(std::fs::File::create(&pak).unwrap());
        z.start_file("a.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"text").unwrap();
        z.finish().unwrap();
        assert!(is_whole(&pak));
        let bytes = std::fs::read(&pak).unwrap();
        std::fs::write(&pak, &bytes[..bytes.len() / 2]).unwrap();
        assert!(!is_whole(&pak));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn puts_the_file_into_a_new_base() {
        let dir = temp_dir("connect");
        let source = dir.join("theirs.pk3");
        std::fs::write(&source, b"data").unwrap();
        let base = dir.join("game").join("baseqz");
        let go = AtomicBool::new(false);
        let outcome = connect_from(&source, &base, &go, &|_, _| {});
        // A copy where the temporary folder's file system has no links.
        assert!(matches!(outcome, Outcome::Linked | Outcome::Copied));
        assert_eq!(std::fs::read(base.join(PAK)).unwrap(), b"data");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_already_there_stays() {
        let dir = temp_dir("present");
        let install = Install { dir: dir.clone() };
        std::fs::create_dir_all(install.base()).unwrap();
        std::fs::write(install.base().join(PAK), b"mine").unwrap();
        let go = AtomicBool::new(false);
        let theirs = dir.join("theirs.pk3");
        for chosen in [None, Some(theirs.as_path())] {
            let outcome = connect(&install, chosen, &go, &|_, _| {});
            assert_eq!(outcome, Outcome::Present);
        }
        assert_eq!(std::fs::read(install.base().join(PAK)).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chosen_file_is_taken_when_it_is_quake_lives() {
        let dir = temp_dir("chosen");
        let install = Install {
            dir: dir.join("game"),
        };
        let go = AtomicBool::new(false);
        let choose = |file: &Path| connect(&install, Some(file), &go, &|_, _| {});
        let archive = |name: &str, entries: &[&str]| {
            let file = dir.join(name);
            let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
            for entry in entries {
                z.start_file(*entry, zip::write::SimpleFileOptions::default())
                    .unwrap();
            }
            z.finish().unwrap();
            file
        };
        let text = dir.join("text.pk3");
        std::fs::write(&text, b"no archive").unwrap();
        for (file, told) in [
            (text, "text.pk3"),
            (archive("pak01.pk3", &["maps/campgrounds.bsp"]), "factories"),
            (dir.join("missing.pk3"), "missing.pk3"),
        ] {
            let Outcome::Failed(failure) = choose(&file) else {
                panic!("{} was taken", file.display());
            };
            assert!(failure.report().contains(told), "{}", failure.report());
            assert!(!install.has_data());
        }
        // Under any name.
        let theirs = archive("copy of pak00 (1).pk3", &MARKS);
        assert!(matches!(choose(&theirs), Outcome::Linked | Outcome::Copied));
        assert!(install.has_data());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copies_with_progress_until_cancelled() {
        let dir = temp_dir("copy");
        let (source, target) = (dir.join("a"), dir.join("b"));
        let data = vec![7u8; (3 << 20) + 5];
        std::fs::write(&source, &data).unwrap();
        let total = data.len() as u64;
        let steps = std::cell::RefCell::new(Vec::new());
        let sink = |done, total| steps.borrow_mut().push((done, total));
        assert!(copy(&source, &target, &AtomicBool::new(false), &sink).unwrap());
        assert_eq!(std::fs::read(&target).unwrap(), data);
        assert_eq!(steps.borrow().first(), Some(&(0, total)));
        assert_eq!(steps.borrow().last(), Some(&(total, total)));
        assert!(!copy(&source, &target, &AtomicBool::new(true), &|_, _| {}).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Looks for the Quake Live of this machine; changes nothing.
    #[test]
    #[ignore]
    fn finds_quake_live() {
        let pak = find().expect("Quake Live in a Steam library");
        check(&pak).unwrap();
        println!("{}", pak.display());
    }
}
