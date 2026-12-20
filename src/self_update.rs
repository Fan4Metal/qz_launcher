//! The launcher's own update (the game's is `update.rs`): the latest release
//! of `Fan4Metal/qz_launcher` from the GitHub Releases API, asked only when
//! enabled (the installer's task, or Settings; at most once a day, at start)
//! or with the "Check now" button of Settings. A newer version is offered as
//! a button in the title bar whose menu installs it or opens its release page.
//! Installing downloads the release's installer into the temporary folder,
//! checks its size and SHA-256 against the release's answer, then the window
//! closes (asking about an edited config as any close does) and the installer
//! runs silently and starts the launcher again (`/relaunch=1`,
//! tools/setup.iss). Only the installed copy offers it: a portable one, or a
//! build run from `target\`, would have the installed copy updated instead.
//!
//! After the update module of the egui apps of the same author (the
//! egui-windows-app guide), on this app's channel instead of egui's repaints
//! and with serde_json for the answer.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The release files' name before `_<version>_Setup.exe`, as
/// tools/make_release.py writes it.
const FILE_STEM: &str = "QZ_Launcher";
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
/// Compared with the release tag; not `main::VERSION`, which carries the
/// commit of a `-dev` build. `X.Y.Z-dev` compares as release `X.Y.Z`.
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Automatic checks are at least this far apart, in seconds.
pub const INTERVAL: u64 = 24 * 60 * 60;
/// Resolving, connecting, sending and receiving each give up after this.
const TIMEOUT_MS: i32 = 10_000;
/// A release's JSON is a few kilobytes, its notes included.
const MAX_ANSWER: usize = 1 << 20;
/// An installer larger than this is not taken (it is about 9 MB).
const MAX_INSTALLER: u64 = 512 << 20;
/// The installer's command line: no wizard but its progress, no questions
/// (a running copy is closed by the Restart Manager), the previous choices
/// kept, the launcher started again when done.
const INSTALLER_ARGS: [&str; 5] = [
    "/SILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/CLOSEAPPLICATIONS",
    "/relaunch=1",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not checked in this run.
    Unknown,
    Checking,
    UpToDate,
    /// A newer release.
    Newer(Release),
    /// Why the check failed (technical, in English).
    Failed(String),
}

/// The latest release, as far as the update needs it.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// `v0.2.0`.
    pub tag: String,
    /// Its installer, when the release has one.
    pub installer: Option<Installer>,
}

/// The release's file `<FILE_STEM>_<version>_Setup.exe`.
#[derive(Clone, Debug, PartialEq)]
pub struct Installer {
    pub name: String,
    pub size: u64,
    /// GitHub's digest of the file; older releases have none.
    pub sha256: Option<[u8; 32]>,
}

/// What the threads of this module send back (`Msg::Launcher`).
pub enum Event {
    Checked(Result<Release, String>),
    /// Bytes of download `id` received so far (once per per cent).
    Progress(u64, u64),
    /// Download `id` ended: the checked installer, or why not.
    Downloaded(u64, Result<PathBuf, String>),
}

/// The installer's download.
enum Download {
    Idle,
    Running {
        id: u64,
        done: u64,
        total: u64,
        cancel: Arc<AtomicBool>,
    },
    /// Downloaded and checked: the file to start.
    Ready(PathBuf),
    /// Why it failed (technical, in English).
    Failed(String),
}

pub struct Updates {
    pub status: Status,
    download: Download,
    /// The installer is ready and should be started: the window closes for
    /// it when nothing holds it (`take_install_request`).
    install_requested: bool,
}

impl Updates {
    pub fn new() -> Self {
        remove_downloads();
        Self {
            status: Status::Unknown,
            download: Download::Idle,
            install_requested: false,
        }
    }

    /// Checks now on a thread of its own, unless a check is running; the
    /// answer goes to `send`.
    pub fn check(&mut self, send: impl FnOnce(Event) + Send + 'static) {
        if self.status == Status::Checking {
            return;
        }
        self.status = Status::Checking;
        std::thread::Builder::new()
            .name("launcher update check".into())
            .spawn(move || send(Event::Checked(latest_release())))
            .map(|_| ())
            .unwrap_or_else(|e| self.status = Status::Failed(e.to_string()));
    }

    /// Takes an event of this module's threads.
    pub fn take(&mut self, event: Event) {
        match event {
            Event::Checked(result) => {
                self.status = match result {
                    Ok(release) => match is_newer(&release.tag, CURRENT) {
                        Some(true) => Status::Newer(release),
                        Some(false) => Status::UpToDate,
                        None => Status::Failed(format!("unexpected release tag {:?}", release.tag)),
                    },
                    Err(e) => {
                        log::info!("launcher update check failed: {e}");
                        Status::Failed(e)
                    }
                };
                // An installer already here may be of a release older than
                // the one offered now.
                if let (Download::Ready(file), Some(release)) = (&self.download, self.release())
                    && file.file_name() != Some(installer_name(&release.tag).as_ref())
                {
                    self.download = Download::Idle;
                    self.install_requested = false;
                }
            }
            Event::Progress(of, received) => {
                if let Download::Running { id, done, .. } = &mut self.download
                    && *id == of
                {
                    *done = received;
                }
            }
            Event::Downloaded(of, result) => {
                if !matches!(self.download, Download::Running { id, .. } if id == of) {
                    return;
                }
                self.download = match result {
                    Ok(file) => {
                        self.install_requested = true;
                        Download::Ready(file)
                    }
                    Err(e) => {
                        log::warn!("launcher update download failed: {e}");
                        Download::Failed(e)
                    }
                };
            }
        }
    }

    /// Version of a newer release (`0.2.0`), if one was found.
    pub fn newer(&self) -> Option<&str> {
        self.release().map(|r| version_of(&r.tag))
    }

    fn release(&self) -> Option<&Release> {
        match &self.status {
            Status::Newer(release) => Some(release),
            _ => None,
        }
    }

    /// The newer release's page.
    pub fn release_url(&self) -> Option<String> {
        self.release().map(|r| release_url(&r.tag))
    }

    /// Whether the newer release can be installed from here: it has an
    /// installer, and this is the installed copy.
    pub fn can_install(&self) -> bool {
        self.release().is_some_and(|r| r.installer.is_some()) && installed_copy()
    }

    /// Downloads the newer release's installer on a thread of its own,
    /// telling `send` how it goes; once it is there and checked, the install
    /// is requested. With the installer already here, requests it again.
    pub fn download(&mut self, send: impl Fn(Event) + Send + 'static) {
        match self.download {
            Download::Running { .. } => return,
            Download::Ready(_) => {
                self.install_requested = true;
                return;
            }
            _ => {}
        }
        let Some((tag, installer)) = self
            .release()
            .and_then(|r| Some((r.tag.clone(), r.installer.clone()?)))
        else {
            return;
        };
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let cancel = Arc::new(AtomicBool::new(false));
        let total = installer.size;
        let stop = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("launcher update download".into())
            .spawn(move || {
                let result = download(&tag, &installer, &stop, |done| {
                    send(Event::Progress(id, done))
                });
                send(Event::Downloaded(id, result));
            });
        self.download = match spawned {
            Ok(_) => Download::Running {
                id,
                done: 0,
                total,
                cancel,
            },
            Err(e) => Download::Failed(e.to_string()),
        };
    }

    /// Stops a download; its thread drops the partial file.
    pub fn cancel_download(&mut self) {
        if let Download::Running { cancel, .. } = &self.download {
            cancel.store(true, Ordering::Relaxed);
            self.download = Download::Idle;
        }
    }

    /// The share of the installer received, while it downloads.
    pub fn progress(&self) -> Option<f32> {
        match &self.download {
            Download::Running { done, total, .. } => {
                Some((*done as f64 / (*total).max(1) as f64).min(1.0) as f32)
            }
            _ => None,
        }
    }

    /// Why the last download failed.
    pub fn download_error(&self) -> Option<&str> {
        match &self.download {
            Download::Failed(e) => Some(e),
            _ => None,
        }
    }

    /// The installer, downloaded and checked (its install was cancelled).
    pub fn ready(&self) -> Option<&Path> {
        match &self.download {
            Download::Ready(file) => Some(file),
            _ => None,
        }
    }

    /// The install was requested (the download finished, or "Install now"
    /// chosen): the installer, once.
    pub fn take_install_request(&mut self) -> Option<PathBuf> {
        if std::mem::take(&mut self.install_requested) {
            self.ready().map(Path::to_path_buf)
        } else {
            None
        }
    }
}

/// Starts the downloaded installer, which waits for this process to end
/// (`PrepareToInstall` in tools/setup.iss: it lives a second or two longer
/// than its window); called as the window closes, the settings saved.
pub fn launch_installer(file: &Path) -> Result<(), String> {
    std::process::Command::new(file)
        .args(INSTALLER_ARGS)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot start {}: {e}", file.display()))
}

/// Page of the release with `tag`, built from Cargo.toml's repository, not
/// taken from the answer.
pub fn release_url(tag: &str) -> String {
    format!("{REPOSITORY}/releases/tag/{tag}")
}

/// `v0.2.0` shown as `0.2.0`.
pub fn version_of(tag: &str) -> &str {
    tag.trim_start_matches(['v', 'V'])
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Whether an automatic check is due after one at `last`; a clock set back
/// counts as due.
pub fn due(now: u64, last: u64) -> bool {
    now < last || now - last >= INTERVAL
}

/// Whether this exe is the installed copy: Inno Setup's uninstaller lies
/// beside it (not in the portable zip, nor in `target\`), and the settings
/// are not portable.
pub fn installed_copy() -> bool {
    static INSTALLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *INSTALLED.get_or_init(|| {
        !crate::settings::location().portable
            && std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join("unins000.exe").is_file()))
                .unwrap_or(false)
    })
}

/// The folder the installer is downloaded to.
fn downloads_dir() -> PathBuf {
    std::env::temp_dir().join("qz_launcher-update")
}

/// The installers of earlier updates, removed at start off the main thread;
/// one still running (it started this copy) is left for next time.
fn remove_downloads() {
    let dir = downloads_dir();
    if dir.exists() {
        let _ = std::thread::Builder::new()
            .name("launcher update cleanup".into())
            .spawn(move || {
                let _ = std::fs::remove_dir_all(dir);
            });
    }
}

/// The installer's file name in the release with `tag`, as
/// tools/make_release.py names it.
fn installer_name(tag: &str) -> String {
    format!("{FILE_STEM}_{}_Setup.exe", version_of(tag))
}

/// The address of the release's file `name`, built from Cargo.toml's
/// repository, not taken from the answer (WinHTTP follows GitHub's redirect).
fn download_url(tag: &str, name: &str) -> String {
    format!("{REPOSITORY}/releases/download/{tag}/{name}")
}

/// Downloads `installer` of release `tag` into [`downloads_dir`] and checks
/// it: its size, its SHA-256 when the release gives one, and that it is a
/// Windows program. A partial file has a name of its own (a cancelled
/// download may still be writing one) and is removed on failure. `progress`
/// gets the bytes received, once per per cent.
fn download(
    tag: &str,
    installer: &Installer,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> Result<PathBuf, String> {
    if installer.size > MAX_INSTALLER {
        return Err(format!(
            "the installer is too large ({} bytes)",
            installer.size
        ));
    }
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    static PART: AtomicU64 = AtomicU64::new(0);
    let part = dir.join(format!(
        "{}.{}.part",
        installer.name,
        PART.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let file = std::fs::File::create(&part)
            .map_err(|e| format!("cannot create {}: {e}", part.display()))?;
        let mut out = std::io::BufWriter::new(file);
        let mut hash = crate::win::Sha256::new()?;
        let mut received = 0u64;
        let mut head = Vec::with_capacity(2);
        let mut shown = 0u64;
        let url = download_url(tag, &installer.name);
        let status = crate::win::https_stream(&url, TIMEOUT_MS, |chunk, _| {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            received += chunk.len() as u64;
            if received > installer.size {
                return Err("the installer is larger than the release says".into());
            }
            let need = 2usize.saturating_sub(head.len());
            head.extend_from_slice(&chunk[..need.min(chunk.len())]);
            out.write_all(chunk)
                .map_err(|e| format!("cannot write {}: {e}", part.display()))?;
            hash.update(chunk)?;
            let percent = received * 100 / installer.size.max(1);
            if percent != shown {
                shown = percent;
                progress(received);
            }
            Ok(())
        })?;
        if status != 200 {
            return Err(format!("GitHub answered with HTTP {status}"));
        }
        out.flush()
            .map_err(|e| format!("cannot write {}: {e}", part.display()))?;
        drop(out);
        if received != installer.size {
            return Err(format!(
                "the download ended at {received} of {} bytes",
                installer.size
            ));
        }
        if head != b"MZ" {
            return Err("the download is not a Windows program".into());
        }
        if let Some(expected) = installer.sha256
            && hash.finish()? != expected
        {
            return Err("the installer's SHA-256 does not match the release".into());
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        let file = dir.join(&installer.name);
        let _ = std::fs::remove_file(&file);
        std::fs::rename(&part, &file)
            .map_err(|e| format!("cannot rename {}: {e}", part.display()))?;
        Ok(file)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// The latest release: drafts and pre-releases are left out by the API
/// itself.
fn latest_release() -> Result<Release, String> {
    let repo = REPOSITORY
        .strip_prefix("https://github.com/")
        .ok_or("the repository is not on GitHub")?;
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let (status, body) = crate::win::https_get(&url, TIMEOUT_MS, MAX_ANSWER)?;
    match status {
        200 => {}
        404 => return Err("no release is published".into()),
        403 | 429 => return Err("GitHub refused the request (rate limit), try later".into()),
        s => return Err(format!("GitHub answered with HTTP {s}")),
    }
    parse_release(&body)
}

/// The release in a `/releases/latest` answer: its `tag_name`, and the
/// asset named as its installer with its `size` and `digest`
/// (`sha256:<64 hex digits>`, or null).
fn parse_release(json: &[u8]) -> Result<Release, String> {
    let root: serde_json::Value =
        serde_json::from_slice(json).map_err(|_| "the answer from GitHub is not JSON")?;
    let tag = root["tag_name"]
        .as_str()
        .ok_or("no tag_name in the answer")?;
    let name = installer_name(tag);
    let installer = root["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|a| a["name"].as_str() == Some(&name)))
        .and_then(|asset| {
            let size = asset["size"].as_u64().filter(|&s| s > 0)?;
            let sha256 = asset["digest"].as_str().and_then(parse_digest);
            Some(Installer {
                name: name.clone(),
                size,
                sha256,
            })
        });
    Ok(Release {
        tag: tag.to_owned(),
        installer,
    })
}

/// `sha256:` and 64 hex digits as bytes; another algorithm is not checked.
fn parse_digest(digest: &str) -> Option<[u8; 32]> {
    let hex = digest.strip_prefix("sha256:")?.as_bytes();
    if hex.len() != 64 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let mut out = [0u8; 32];
    for (byte, pair) in out.iter_mut().zip(hex.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

/// `v1.2.3` or `1.2.3` as numbers; anything else, a suffix such as
/// `-beta` included, is not understood. `-dev` is stripped first, so the
/// development version of a release compares as that release.
fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = version_of(s.trim());
    let s = s.strip_suffix("-dev").unwrap_or(s);
    let mut parts = s.split('.').map(|p| p.parse::<u32>().ok());
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

/// Whether release `tag` is newer than `current`; `None` if either is not
/// understood.
fn is_newer(tag: &str, current: &str) -> Option<bool> {
    Some(parse_version(tag)? > parse_version(current)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_release() {
        // Shortened answer of /releases/latest, nested objects included.
        let json = format!(
            r#"{{
  "url": "https://api.github.com/repos/Fan4Metal/qz_launcher/releases/1",
  "author": {{ "login": "Fan4Metal" }},
  "tag_name" : "v0.4.0",
  "body": "Notes with \"quotes\" and [links](https://example.com)",
  "assets": [
    {{ "name": "{FILE_STEM}_0.4.0_portable.zip", "size": 9000000, "digest": null }},
    {{ "name": "{FILE_STEM}_0.4.0_Setup.exe", "size": 8123456,
      "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" }}
  ]
}}"#
        );
        let release = parse_release(json.as_bytes()).unwrap();
        assert_eq!(release.tag, "v0.4.0");
        let installer = release.installer.unwrap();
        assert_eq!(installer.name, format!("{FILE_STEM}_0.4.0_Setup.exe"));
        assert_eq!(installer.size, 8_123_456);
        assert_eq!(installer.sha256.unwrap()[..4], [0xba, 0x78, 0x16, 0xbf]);
        // No digest, no installer, no assets at all.
        let json = format!(
            r#"{{"tag_name":"v1.0.0","assets":[{{"name":"{FILE_STEM}_1.0.0_Setup.exe","size":5}}]}}"#
        );
        let release = parse_release(json.as_bytes()).unwrap();
        assert_eq!(release.installer.unwrap().sha256, None);
        assert_eq!(
            parse_release(br#"{"tag_name":"v1.0.0"}"#)
                .unwrap()
                .installer,
            None
        );
        assert_eq!(
            parse_release(br#"{"tag_name":"v1.0.0","assets":[{"name":"other.exe","size":5}]}"#)
                .unwrap()
                .installer,
            None
        );
        assert!(parse_release(br#"{"name":"v1.0.0"}"#).is_err());
        assert!(parse_release(br#"{"tag_name": 5}"#).is_err());
        assert!(parse_release(b"<html>").is_err());
    }

    #[test]
    fn reads_digests() {
        let d =
            parse_digest("sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
                .unwrap();
        assert_eq!((d[0], d[31]), (0xe3, 0x55));
        assert_eq!(parse_digest("sha512:e3b0"), None);
        assert_eq!(parse_digest("sha256:e3b0"), None);
    }

    #[test]
    fn builds_the_addresses() {
        let name = format!("{FILE_STEM}_0.4.0_Setup.exe");
        assert_eq!(installer_name("v0.4.0"), name);
        assert_eq!(
            download_url("v0.4.0", &name),
            format!("https://github.com/Fan4Metal/qz_launcher/releases/download/v0.4.0/{name}")
        );
        assert_eq!(
            release_url("v0.4.0"),
            "https://github.com/Fan4Metal/qz_launcher/releases/tag/v0.4.0"
        );
    }

    #[test]
    fn compares_versions() {
        assert_eq!(parse_version("v0.4.0"), Some((0, 4, 0)));
        assert_eq!(parse_version("0.5.0-dev"), Some((0, 5, 0)));
        assert_eq!(parse_version("v1.2"), None);
        assert_eq!(parse_version("v1.2.3.4"), None);
        assert_eq!(parse_version("v1.2.3-beta"), None);
        assert_eq!(is_newer("v0.4.1", "0.4.0"), Some(true));
        assert_eq!(is_newer("v0.10.0", "0.9.9"), Some(true));
        assert_eq!(is_newer("v0.4.0", "0.4.0-dev"), Some(false));
        assert_eq!(is_newer("v0.3.9", "0.4.0"), Some(false));
        assert_eq!(is_newer("nightly", "0.4.0"), None);
        assert_eq!(version_of("v0.5.0"), "0.5.0");
    }

    #[test]
    fn checks_once_a_day() {
        assert!(due(INTERVAL, 0));
        assert!(!due(1000 + INTERVAL - 1, 1000));
        assert!(due(1000 + INTERVAL, 1000));
        assert!(due(500, 1000));
    }

    #[test]
    fn follows_one_download() {
        let mut updates = Updates {
            status: Status::Newer(Release {
                tag: "v9.0.0".into(),
                installer: None,
            }),
            download: Download::Running {
                id: 2,
                done: 0,
                total: 100,
                cancel: Arc::new(AtomicBool::new(false)),
            },
            install_requested: false,
        };
        updates.take(Event::Progress(2, 50));
        assert_eq!(updates.progress(), Some(0.5));
        // A cancelled download's events are ignored.
        updates.take(Event::Progress(1, 90));
        updates.take(Event::Downloaded(1, Err("cancelled".into())));
        assert_eq!(updates.progress(), Some(0.5));
        updates.take(Event::Downloaded(2, Ok(PathBuf::from("setup.exe"))));
        assert_eq!(
            updates.take_install_request(),
            Some(PathBuf::from("setup.exe"))
        );
        assert_eq!(updates.take_install_request(), None);
        assert_eq!(updates.newer(), Some("9.0.0"));
    }

    #[test]
    fn an_installer_of_an_older_release_is_not_started() {
        let release = |tag: &str| Release {
            tag: tag.into(),
            installer: Some(Installer {
                name: installer_name(tag),
                size: 1,
                sha256: None,
            }),
        };
        let file = PathBuf::from(installer_name("v9.0.0"));
        let mut updates = Updates {
            status: Status::Newer(release("v9.0.0")),
            download: Download::Ready(file.clone()),
            install_requested: false,
        };
        updates.take(Event::Checked(Ok(release("v9.0.0"))));
        assert_eq!(updates.ready(), Some(file.as_path()));
        updates.take(Event::Checked(Ok(release("v9.1.0"))));
        assert_eq!(updates.ready(), None, "it is to be downloaded anew");
    }

    /// Asks GitHub for real: `cargo test asks_github -- --ignored`.
    #[test]
    #[ignore = "needs the network and a published release"]
    fn asks_github() {
        let release = latest_release().unwrap();
        assert!(parse_version(&release.tag).is_some(), "{}", release.tag);
        assert!(
            release.installer.is_some(),
            "no installer in {}",
            release.tag
        );
    }
}
