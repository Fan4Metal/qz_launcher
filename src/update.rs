//! Installing a version of the game: the manifest (`files.txt`) with its
//! signature checked (`signature.rs`), the Windows build downloaded next to
//! the game with the size and SHA-256 the manifest gives, then unpacked over
//! the installation. A version without a signature is not installed, one
//! whose signature does not match only when the user says so.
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

use crate::failure::Failure;
use crate::game::Install;
use crate::game_data;
use crate::import::{self, Imported};
use crate::releases::{self, FileEntry, ZIP_NAME};
use crate::signature::{self, Fault};

/// What is done in the game's folder.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    /// Installing a version, with what a new installation needs; `anyway`
    /// when the user has been told that its signature does not match.
    /// `import`: a game without any config gets those of Quake Live.
    Install {
        version: String,
        anyway: bool,
        import: bool,
    },
    /// Connecting Quake Live's data: the file chosen, else that of Steam.
    Data { chosen: Option<PathBuf> },
    /// Taking Quake Live's configs and demos, in place of the configs there
    /// or not.
    Import { replace: bool },
}

/// What a job that did not fail as a whole has done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Finished {
    /// The version installed.
    pub version: Option<String>,
    pub data: Option<game_data::Outcome>,
    /// None inside when there is nothing of Quake Live to take.
    pub imported: Option<Result<Option<Imported>, Failure>>,
}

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
    /// Taking the configs and demos of Quake Live (`import.rs`), in files.
    Importing {
        done: usize,
        total: usize,
    },
    Done(Finished),
    Failed(Failure),
    Cancelled,
}

impl Progress {
    /// The share done, 0..1, when known.
    pub fn fraction(&self) -> Option<f32> {
        match *self {
            Progress::Downloading { done, total } | Progress::Data { done, total } if total > 0 => {
                Some((done as f64 / total as f64) as f32)
            }
            Progress::Installing { done, total } | Progress::Importing { done, total }
                if total > 0 =>
            {
                Some(done as f32 / total as f32)
            }
            _ => None,
        }
    }
}

/// Why an update ended early.
enum Stop {
    /// The user stopped it; the game is as it was.
    Cancelled,
    Failed(Failure),
}

impl From<Failure> for Stop {
    fn from(error: Failure) -> Self {
        Stop::Failed(error)
    }
}

/// Does `job` in `install`; reports to `sink` and returns when finished.
pub fn start(install: &Install, job: Job, cancel: Arc<AtomicBool>, sink: impl Fn(Progress)) {
    match job {
        Job::Install {
            version,
            anyway,
            import,
        } => self::install(install, &version, anyway, import, cancel, sink),
        Job::Data { chosen } => sink(Progress::Done(Finished {
            data: Some(data(install, chosen.as_deref(), &cancel, &sink)),
            ..Finished::default()
        })),
        Job::Import { replace } => sink(Progress::Done(Finished {
            imported: Some(import(install, replace, &cancel, &sink)),
            ..Finished::default()
        })),
    }
}

/// Installs `version` into `install`; reports to `sink` and returns when
/// finished. `cancel` stops it until the unpacking, which is quick and must
/// not leave the game half replaced. Quake Live's data is connected at the
/// end when it is missing, as in a new folder; a game without any config
/// gets the player's configs and demos of Quake Live, unless not wanted
/// (`import`).
fn install(
    install: &Install,
    version: &str,
    anyway: bool,
    import: bool,
    cancel: Arc<AtomicBool>,
    sink: impl Fn(Progress),
) {
    let new = import && crate::files::configs(&install.base()).is_empty();
    let result = run(install, version, anyway, &cancel, &sink);
    sink(match result {
        // The data last: cancelling its copying leaves the rest done.
        Ok(()) => Progress::Done(Finished {
            version: Some(version.to_owned()),
            imported: new.then(|| self::import(install, false, &cancel, &sink)),
            data: Some(data(install, None, &cancel, &sink)),
        }),
        Err(Stop::Cancelled) => Progress::Cancelled,
        Err(Stop::Failed(e)) => {
            log::warn!("update to {version}: {e}");
            Progress::Failed(e)
        }
    });
}

fn import(
    install: &Install,
    replace: bool,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> Result<Option<Imported>, Failure> {
    import::import(install, replace, cancel, &|done, total| {
        sink(Progress::Importing { done, total })
    })
}

fn data(
    install: &Install,
    chosen: Option<&Path>,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> game_data::Outcome {
    game_data::connect(install, chosen, cancel, &|done, total| {
        sink(Progress::Data { done, total })
    })
}

fn run(
    install: &Install,
    version: &str,
    anyway: bool,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> Result<(), Stop> {
    let cancelled = || cancel.load(Ordering::Relaxed);
    sink(Progress::Preparing);
    let files = manifest(version, anyway, cancel)?;
    let Some(entry) = files.iter().find(|f| f.name == ZIP_NAME) else {
        let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        return Err(Failure::new(
            crate::tr!(
                format!("Version {version} cannot be installed"),
                format!("Версию {version} нельзя установить")
            ),
            crate::tr!(
                "it has no Quake Zero build for Windows",
                "в ней нет сборки Quake Zero для Windows"
            ),
        )
        .hint(crate::tr!(
            "Choose another version.",
            "Выберите другую версию."
        ))
        .detail("url", releases::files_url(version))
        .detail("files", names.join(", "))
        .into());
    };

    std::fs::create_dir_all(&install.dir).map_err(|e| {
        let what = crate::tr!(
            "The game's folder could not be created",
            "Не удалось создать папку игры"
        );
        Failure::io(what, &install.dir, &e)
    })?;
    let part = install.dir.join(PART);
    let result = download(version, entry, &part, cancel, sink);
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
        return Err(Failure::new(
            crate::tr!(
                "The downloaded version was not installed",
                "Скачанная версия не установлена"
            ),
            crate::tr!("the game is running", "игра запущена"),
        )
        .hint(crate::tr!(
            "Close the game and try again.",
            "Закройте игру и повторите."
        ))
        .into());
    }
    let unpacked = unpack(&part, &install.dir, sink);
    let _ = std::fs::remove_file(&part);
    unpacked?;
    install.set_version(version).map_err(|e| {
        let what = crate::tr!(
            format!("Version {version} is installed, but its number was not recorded"),
            format!("Версия {version} установлена, но её номер не записан")
        );
        Failure::io(what, &install.toml_file(), &e)
    })?;
    Ok(())
}

/// The files of `version`, as its authors signed them; with `anyway` also
/// when the signature does not match.
fn manifest(version: &str, anyway: bool, cancel: &AtomicBool) -> Result<Vec<FileEntry>, Stop> {
    let get = |url: &str, limit| {
        let answer = crate::win::https_get(url, 15_000, limit);
        if cancel.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        Ok(answer)
    };
    let url = releases::files_url(version);
    let what = || {
        crate::tr!(
            format!("The list of files of version {version} was not received"),
            format!("Не удалось получить список файлов версии {version}")
        )
    };
    let (status, files) = get(&url, 1 << 20)?.map_err(|e| Failure::http(what(), &url, &e))?;
    if status != 200 {
        return Err(Failure::status(what(), &url, status).into());
    }

    let url = releases::signature_url(version);
    let what = || {
        crate::tr!(
            format!("The signature of version {version} was not received"),
            format!("Не удалось получить подпись версии {version}")
        )
    };
    let (status, signature) = get(&url, 1 << 16)?.map_err(|e| Failure::http(what(), &url, &e))?;
    match status {
        200 => {}
        404 => return Err(unsigned(version, &url).into()),
        _ => return Err(Failure::status(what(), &url, status).into()),
    }
    match signature::check(version, &files, &signature) {
        Ok(()) => {}
        Err(Fault::Wrong) if anyway => {
            log::warn!("{version}: the signature does not match, installed at the user's word");
        }
        Err(fault) => return Err(distrusted(version, &url, fault, &files).into()),
    }
    Ok(releases::parse_files(&String::from_utf8_lossy(&files)))
}

fn not_installed(version: &str) -> String {
    crate::tr!(
        format!("Version {version} was not installed"),
        format!("Версия {version} не установлена")
    )
}

/// A version whose signature the server does not have.
fn unsigned(version: &str, url: &str) -> Failure {
    Failure::new(
        not_installed(version),
        crate::tr!(
            "its authors have not signed it, so it cannot be checked",
            "авторы её не подписали, и проверить её нельзя"
        ),
    )
    .hint(crate::tr!(
        "It may still be being published: try later or choose another version.",
        "Возможно, её ещё выкладывают: попробуйте позже или выберите другую версию."
    ))
    .detail("url", url)
    .detail("error", "HTTP 404")
}

/// A version whose signature is not that of its files.
fn distrusted(version: &str, url: &str, fault: Fault, files: &[u8]) -> Failure {
    let (cause, hint, error) = match fault {
        Fault::Unreadable => (
            crate::tr!(
                "its signature cannot be read",
                "её подпись не удаётся прочитать"
            ),
            crate::tr!(
                "The game is as it was. Try later; if it repeats, a proxy, a VPN or an antivirus may be changing the download.",
                "Игра осталась как была. Попробуйте позже; если ошибка повторится, загрузку могут менять прокси, VPN или антивирус."
            ),
            "not an Ed25519 signature in hex",
        ),
        Fault::Wrong => (
            crate::tr!(
                "its signature fits none of the authors' keys known to the launcher",
                "её подпись не подходит ни к одному из известных лаунчеру ключей авторов"
            ),
            crate::tr!(
                "The game is as it was. Either the authors have changed their keys (a newer launcher will then know them), or the files were replaced, on the server or on the way. Install it anyway only if you are sure that the version is genuine: it will run on your computer.",
                "Игра осталась как была. Либо авторы сменили ключи (тогда их будет знать новая версия лаунчера), либо файлы подменили на сервере или по дороге. Ставьте её всё равно, только если уверены, что версия настоящая: она будет работать на вашем компьютере."
            ),
            "the Ed25519 signature does not verify",
        ),
    };
    let mut failure = Failure::new(not_installed(version), cause)
        .hint(hint)
        .detail("url", url)
        .detail("error", error)
        .detail("files.txt", format!("{} bytes", files.len()));
    failure.distrusted = fault == Fault::Wrong;
    failure
}

fn download(
    version: &str,
    entry: &FileEntry,
    part: &Path,
    cancel: &AtomicBool,
    sink: &dyn Fn(Progress),
) -> Result<(), Failure> {
    let what = || {
        crate::tr!(
            format!("Version {version} could not be downloaded"),
            format!("Не удалось скачать версию {version}")
        )
    };
    let url = releases::file_url(version, ZIP_NAME);
    // The folder is to blame, not the download.
    let unwritten = |e: std::io::Error| {
        let what = crate::tr!(
            "The game's folder could not be written to",
            "Не удалось записать файл в папку игры"
        );
        Failure::io(what, part, &e)
    };
    let unhashed = |e: String| Failure::new(what(), e);
    let mut file = std::io::BufWriter::new(std::fs::File::create(part).map_err(unwritten)?);
    let mut hash = crate::win::Sha256::new().map_err(unhashed)?;
    // The write that failed, which ended the transfer.
    let mut write_error = None;
    let mut done = 0u64;
    let mut reported = 0u64;
    let total = entry.size;
    sink(Progress::Downloading { done: 0, total });
    let answer = crate::win::https_stream(&url, 30_000, |chunk, _| {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        // An answer other than the file (an error page) is not longer than
        // it; its status is told below.
        if done + chunk.len() as u64 > total {
            return Err(crate::tr!(
                "the file is larger than the release says",
                "файл больше, чем указано в выпуске"
            )
            .into());
        }
        if let Err(e) = file.write_all(chunk) {
            write_error = Some(e);
            return Err("cannot write the file".into());
        }
        hash.update(chunk)?;
        done += chunk.len() as u64;
        // About every 1 % (and the end), not for each 64 KB piece.
        if done - reported >= total / 100 || done == total {
            reported = done;
            sink(Progress::Downloading { done, total });
        }
        Ok(())
    });
    let received = |f: Failure| f.detail("received", format!("{done} of {total} bytes"));
    if let Some(e) = write_error {
        return Err(received(unwritten(e)));
    }
    let status = answer.map_err(|e| received(Failure::http(what(), &url, &e)))?;
    if status != 200 {
        return Err(Failure::status(what(), &url, status));
    }
    file.flush().map_err(|e| received(unwritten(e)))?;
    drop(file);
    sink(Progress::Verifying);
    let again = crate::tr!(
        "Try again; if it repeats, a proxy, a VPN or an antivirus may be changing the download.",
        "Повторите; если ошибка останется, загрузку могут портить прокси, VPN или антивирус."
    );
    if done != total {
        let cause = crate::tr!("the file did not come whole", "файл пришёл не целиком");
        return Err(received(
            Failure::new(what(), cause).hint(again).detail("url", &url),
        ));
    }
    let digest = crate::win::hex(&hash.finish().map_err(unhashed)?);
    if digest != entry.sha256 {
        let cause = crate::tr!(
            "the file is damaged: its SHA-256 does not match the release",
            "файл повреждён: его SHA-256 не совпадает с указанным в выпуске"
        );
        return Err(Failure::new(what(), cause)
            .hint(again)
            .detail("url", &url)
            .detail("expected SHA-256", &entry.sha256)
            .detail("received SHA-256", &digest));
    }
    Ok(())
}

/// Unpacks the archive over `dir`.
fn unpack(archive: &Path, dir: &Path, sink: &dyn Fn(Progress)) -> Result<(), Failure> {
    let what = || {
        crate::tr!(
            "The game's files could not be replaced",
            "Не удалось заменить файлы игры"
        )
    };
    let unreadable = |e: zip::result::ZipError| {
        let cause = crate::tr!(
            format!("the downloaded archive cannot be read ({e})"),
            format!("скачанный архив не читается ({e})")
        );
        Failure::new(what(), cause).detail("file", archive.display())
    };
    let file = std::fs::File::open(archive).map_err(|e| Failure::io(what(), archive, &e))?;
    let mut zip = zip::ZipArchive::new(file).map_err(unreadable)?;
    let total = zip.len();
    let mut cleaned = std::collections::HashSet::new();
    for i in 0..total {
        // How far it came: some files are new already, the others old.
        let stopped = |f: Failure| {
            let f = f.detail("files done", format!("{i} of {total}"));
            if i == 0 {
                return f;
            }
            f.hint(crate::tr!(
                "Some files are replaced already: do not start the game until the installation is repeated.",
                "Часть файлов уже заменена: не запускайте игру, пока не повторите установку."
            ))
        };
        let failed = |path: &Path, e: std::io::Error| stopped(Failure::io(what(), path, &e));
        sink(Progress::Installing { done: i, total });
        let mut entry = zip.by_index(i).map_err(|e| stopped(unreadable(e)))?;
        // A name that would leave the folder (`..`, a drive) is refused.
        let Some(relative) = entry.enclosed_name() else {
            let cause = crate::tr!(
                "the archive has a file with an unsafe name",
                "в архиве есть файл с небезопасным именем"
            );
            let failure = Failure::new(what(), cause).detail("name", entry.name());
            return Err(stopped(failure));
        };
        let target = dir.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| failed(&target, e))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| failed(parent, e))?;
            if cleaned.insert(parent.to_path_buf()) {
                remove_leftovers(parent);
            }
        }
        let fresh = with_suffix(&target, FRESH);
        write_entry(&mut entry, &fresh)
            .and_then(|()| replace(&fresh, &target))
            .map_err(|e| {
                let _ = std::fs::remove_file(&fresh);
                failed(&target, e)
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

/// The archive being downloaded, in the game's folder.
pub const PART: &str = "qz_launcher-download.part";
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
    fn a_failed_unpacking_tells_the_file_and_how_far_it_came() {
        let dir = temp_dir("failure");
        let archive = dir.join("a.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
            let options = zip::write::SimpleFileOptions::default();
            for name in ["bin/a.dll", "bin/b.dll"] {
                z.start_file(name, options).unwrap();
                z.write_all(b"new").unwrap();
            }
            z.finish().unwrap();
        }
        let game = dir.join("game");
        // A folder where the second file is to be written.
        std::fs::create_dir_all(game.join("bin/b.dll.qznew/x")).unwrap();
        let failure = unpack(&archive, &game, &|_| {}).unwrap_err();
        let report = failure.report();
        assert!(report.contains("b.dll"), "{report}");
        assert!(report.contains("files done: 1 of 2"), "{report}");
        assert!(failure.hint.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_distrusted_version_is_told_with_its_signature() {
        for failure in [
            unsigned("4.2.0", "https://example.com/files.txt.sig"),
            distrusted(
                "4.2.0",
                "https://example.com/files.txt.sig",
                Fault::Wrong,
                b"x",
            ),
        ] {
            assert!(failure.what.contains("4.2.0"));
            assert!(failure.hint.is_some());
            let report = failure.report();
            assert!(report.contains("files.txt.sig"), "{report}");
        }
    }

    #[test]
    fn only_a_signature_by_other_keys_can_be_overruled() {
        let told = |fault| distrusted("4.2.0", "https://example.com", fault, b"x");
        assert!(told(Fault::Wrong).distrusted);
        assert!(!told(Fault::Unreadable).distrusted);
        assert!(!unsigned("4.2.0", "https://example.com").distrusted);
    }

    /// The signatures of all the versions offered:
    /// `cargo test the_releases_are_signed -- --ignored --nocapture` (network).
    #[test]
    #[ignore]
    fn the_releases_are_signed() {
        let list = releases::fetch_list().unwrap();
        let versions: Vec<&str> = list
            .iter()
            .filter(|r| r.installable())
            .map(|r| r.version())
            .collect();
        assert!(!versions.is_empty());
        for version in versions {
            match manifest(version, false, &AtomicBool::new(false)) {
                Ok(files) => println!("{version}: signed, {} files", files.len()),
                Err(Stop::Failed(e)) => panic!("{version}: {}", e.report()),
                Err(Stop::Cancelled) => unreachable!(),
            }
        }
    }

    /// Downloads and unpacks the newest version into a temporary folder:
    /// `cargo test installs_the_newest -- --ignored` (network, 34 MB).
    #[test]
    #[ignore]
    fn installs_the_newest_version() {
        let list = releases::fetch_list().unwrap();
        let newest = list.iter().find(|r| r.installable()).unwrap();
        let install = Install {
            dir: temp_dir("install"),
        };
        match run(
            &install,
            newest.version(),
            false,
            &AtomicBool::new(false),
            &|_| {},
        ) {
            Ok(()) => {}
            Err(Stop::Failed(e)) => panic!("{}", e.report()),
            Err(Stop::Cancelled) => unreachable!(),
        }
        assert!(install.base().join("pak01.pk3").is_file());
        let _ = std::fs::remove_dir_all(&install.dir);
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
