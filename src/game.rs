//! The game's installation: finding its folder, its version and starting
//! it.
//!
//! A Quake Zero folder holds `bin\quakezero.x86_64.exe` (and the same
//! binary as `quakezero-vulkan.x86_64.exe`, which picks Vulkan) and
//! `baseqz` with the game's data, configs and demos. The official launcher
//! keeps its settings in `baseqz\launcher.toml`, the installed version
//! among them; this launcher reads that version and writes it after an
//! update, so the two agree on what is installed.

use std::path::{Path, PathBuf};

use crate::settings::Renderer;

pub const EXE: &str = "quakezero.x86_64.exe";
pub const EXE_VULKAN: &str = "quakezero-vulkan.x86_64.exe";
pub const BASE: &str = "baseqz";
const LAUNCHER_TOML: &str = "launcher.toml";
/// Tells the game it was started by a launcher (see `Install::launch`).
const LAUNCHER_ENV: &str = "QUAKEZERO_LAUNCHER";

#[derive(Clone, Debug, PartialEq)]
pub struct Install {
    pub dir: PathBuf,
}

impl Install {
    /// `dir` when it holds the game (`bin` with the exe, or at least `baseqz`
    /// for an installation still to be completed by an update).
    pub fn at(dir: impl Into<PathBuf>) -> Option<Self> {
        let dir = dir.into();
        (dir.join(BASE).is_dir() || dir.join("bin").join(EXE).is_file()).then_some(Self { dir })
    }

    pub fn base(&self) -> PathBuf {
        self.dir.join(BASE)
    }

    pub fn demos_dir(&self) -> PathBuf {
        self.base().join("demos")
    }

    pub fn exe(&self, renderer: Renderer) -> PathBuf {
        let name = match renderer {
            Renderer::Vulkan => EXE_VULKAN,
            Renderer::OpenGl => EXE,
        };
        let exe = self.dir.join("bin").join(name);
        if exe.is_file() {
            exe
        } else {
            self.dir.join("bin").join(EXE)
        }
    }

    pub fn has_game(&self) -> bool {
        self.dir.join("bin").join(EXE).is_file()
    }

    /// Whether the game runs now (its exe is locked).
    pub fn running(&self) -> bool {
        [EXE, EXE_VULKAN]
            .iter()
            .any(|name| crate::win::exe_in_use(&self.dir.join("bin").join(name)))
    }

    /// Whether the Quake Live data the game needs is there.
    pub fn has_data(&self) -> bool {
        let base = self.base();
        base.join(crate::game_data::PAK).is_file() || base.join("pak00.pk3.link").is_file()
    }

    pub fn toml_file(&self) -> PathBuf {
        self.base().join(LAUNCHER_TOML)
    }

    /// `launcher.toml`, empty when there is none. A char a byte, so that a
    /// file that is not UTF-8 is written back as it was; what the launcher
    /// reads and writes in it is ASCII.
    fn read_toml(&self) -> std::io::Result<String> {
        match std::fs::read(self.toml_file()) {
            Ok(bytes) => Ok(bytes.into_iter().map(char::from).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e),
        }
    }

    /// The installed version, as `launcher.toml` records it.
    pub fn version(&self) -> Option<String> {
        let text = self.read_toml().ok()?;
        toml_value(&text, "version").filter(|v| !v.is_empty())
    }

    /// Records `version` as installed, keeping the file's other lines.
    pub fn set_version(&self, version: &str) -> std::io::Result<()> {
        let text = toml_set(&self.read_toml()?, "version", version);
        let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
        std::fs::create_dir_all(self.base())?;
        crate::files::replace_file(&self.toml_file(), &bytes)
    }

    /// The favourites of the official launcher (`favorites = "a,b"`).
    pub fn official_favorites(&self) -> Vec<String> {
        self.read_toml()
            .ok()
            .and_then(|t| toml_value(&t, "favorites"))
            .map(|v| {
                v.split(',')
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Starts the game with `args` (after the user's own `extra`), from the
    /// game's folder; its process, to know when it quits.
    pub fn launch(
        &self,
        renderer: Renderer,
        args: &[String],
        extra: &str,
    ) -> Result<std::process::Child, String> {
        let exe = self.exe(renderer);
        if !exe.is_file() {
            return Err(crate::tr!(
                format!("The game is not installed in {}", self.dir.display()),
                format!("Игра не установлена в {}", self.dir.display())
            ));
        }
        let mut command = std::process::Command::new(&exe);
        command.current_dir(&self.dir);
        // Without this variable the game hands its command line to the
        // official launcher (`quakezero-launcher.exe --renderer … <args>`)
        // and quits; with it, the game starts itself. The official launcher
        // sets it the same way ("return" would bring that launcher back
        // when the game quits).
        command.env(LAUNCHER_ENV, "1");
        command.args(split_args(extra));
        command.args(args);
        log::info!("launch {} {:?}", exe.display(), args);
        command.spawn().map_err(|e| e.to_string())
    }
}

/// Folders where Quake Zero is often installed, for the first start.
fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        list.push(local.join("Programs").join("quakezero"));
        list.push(local.join("Programs").join("Quake Zero"));
        list.push(local.join("quakezero"));
    }
    if let Some(home) = std::env::var_os("USERPROFILE") {
        list.push(PathBuf::from(home).join("quakezero"));
    }
    for drive in b'C'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", drive as char));
        if !root.exists() {
            continue;
        }
        for sub in [
            "Games\\quakezero",
            "Games\\Quake Zero",
            "quakezero",
            "Quake Zero",
        ] {
            list.push(root.join(sub));
        }
    }
    list
}

/// The game's folder: the one in the settings, else the first found where
/// it is usually installed.
pub fn find(saved: &str) -> Option<Install> {
    if !saved.is_empty()
        && let Some(install) = Install::at(saved)
    {
        return Some(install);
    }
    candidates()
        .into_iter()
        .filter(|d| d.join("bin").join(EXE).is_file())
        .find_map(Install::at)
}

/// The folder to offer for a new installation: the empty one chosen before
/// (`saved`), else a usual one on the drive of Quake Live (`quake_live`, a
/// path in it), where its data is linked and not copied.
pub fn new_dir(saved: &str, quake_live: Option<&Path>) -> Option<PathBuf> {
    let saved = PathBuf::from(saved);
    if saved.is_dir() && acceptable_dir(&saved) {
        return Some(saved);
    }
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    proposals(quake_live, local.as_deref())
        .into_iter()
        .find(|dir| !dir.exists() || acceptable_dir(dir))
}

/// Folders for a new installation, the best first, all of `candidates`. On
/// the user's own drive the profile goes first: it needs no rights to the
/// drive's root.
fn proposals(quake_live: Option<&Path>, local: Option<&Path>) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(drive) = quake_live.and_then(drive) {
        for name in ["quakezero", "Quake Zero"] {
            list.push(PathBuf::from(format!("{drive}:\\Games\\{name}")));
        }
    }
    if let Some(local) = local {
        let same = drive(local) == quake_live.and_then(drive);
        let at = if same { 0 } else { list.len() };
        list.insert(at, local.join("Programs").join("quakezero"));
    }
    list
}

/// The letter of the path's drive.
fn drive(path: &Path) -> Option<char> {
    use std::path::{Component, Prefix};
    match path.components().next()? {
        Component::Prefix(p) => match p.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => Some(d.to_ascii_uppercase() as char),
            _ => None,
        },
        _ => None,
    }
}

/// The value of `key = "value"` (or a bare value) in a flat TOML file.
pub fn toml_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        if k.trim() != key {
            return None;
        }
        let v = v.trim();
        Some(
            v.strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(v)
                .to_owned(),
        )
    })
}

/// `text` with `key = "value"` set: the line replaced, or added first.
pub fn toml_set(text: &str, key: &str, value: &str) -> String {
    let line = format!("{key} = \"{value}\"");
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, _)) if k.trim() == key && !found => {
                found = true;
                line.clone()
            }
            _ => l.to_owned(),
        })
        .collect();
    if !found {
        out.insert(0, line);
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// The user's extra command line, split at spaces outside quotes.
pub fn split_args(text: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    args.push(std::mem::take(&mut current));
                    any = false;
                }
            }
            c => {
                current.push(c);
                any = true;
            }
        }
    }
    if any {
        args.push(current);
    }
    args
}

/// Whether `dir` looks like a game folder the user may pick: a Quake Zero
/// folder, or an empty one to install into.
pub fn acceptable_dir(dir: &Path) -> bool {
    Install::at(dir).is_some()
        || std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML: &str = "version = \"4.0.0-preview-3\"\nby = \"4.0.0-preview-3\"\nchannel = \"beta\"\nfavorites_steam = 1\nfavorites = \"1.2.3.4:27960,5.6.7.8:27961\"\n";

    #[test]
    fn reads_and_writes_launcher_toml() {
        assert_eq!(
            toml_value(TOML, "version").as_deref(),
            Some("4.0.0-preview-3")
        );
        assert_eq!(toml_value(TOML, "favorites_steam").as_deref(), Some("1"));
        assert_eq!(toml_value(TOML, "missing"), None);
        let updated = toml_set(TOML, "version", "4.0.0");
        assert_eq!(toml_value(&updated, "version").as_deref(), Some("4.0.0"));
        assert_eq!(
            toml_value(&updated, "by").as_deref(),
            Some("4.0.0-preview-3")
        );
        assert_eq!(updated.lines().count(), TOML.lines().count());
        let fresh = toml_set("", "version", "1.0.0");
        assert_eq!(fresh, "version = \"1.0.0\"\n");
    }

    #[test]
    fn a_launcher_toml_not_in_utf8_keeps_its_lines() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_toml_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let install = Install { dir: dir.clone() };
        install.set_version("4.0.0").unwrap();
        assert_eq!(install.version().as_deref(), Some("4.0.0"));
        // A letter of an old code page.
        let theirs = b"name = \"\xCC\"\nversion = \"4.0.0\"\nfavorites = \"1.2.3.4:27960\"\n";
        std::fs::write(install.toml_file(), theirs).unwrap();
        install.set_version("4.0.1").unwrap();
        assert_eq!(install.version().as_deref(), Some("4.0.1"));
        assert_eq!(
            std::fs::read(install.toml_file()).unwrap(),
            b"name = \"\xCC\"\nversion = \"4.0.1\"\nfavorites = \"1.2.3.4:27960\"\n"
        );
        assert_eq!(install.official_favorites(), ["1.2.3.4:27960"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn offers_a_folder_on_the_drive_of_quake_live() {
        let local = Path::new(r"C:\Users\me\AppData\Local");
        let profile = PathBuf::from(r"C:\Users\me\AppData\Local\Programs\quakezero");
        let first = |quake_live: Option<&str>| {
            proposals(quake_live.map(Path::new), Some(local))
                .first()
                .cloned()
        };
        assert_eq!(
            first(Some(r"e:\SteamLibrary\steamapps\common\Quake Live")),
            Some(PathBuf::from(r"E:\Games\quakezero"))
        );
        // On the profile's drive, and without Quake Live.
        assert_eq!(
            first(Some(r"c:\Program Files (x86)\Steam\steamapps")),
            Some(profile.clone())
        );
        assert_eq!(first(None), Some(profile));
        assert_eq!(drive(Path::new(r"\\server\share\Steam")), None);
    }

    #[test]
    fn an_empty_folder_chosen_before_is_offered_again() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_new_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let saved = dir.display().to_string();
        assert_eq!(new_dir(&saved, None).as_ref(), Some(&dir));
        std::fs::write(dir.join("theirs.txt"), b"x").unwrap();
        assert_ne!(new_dir(&saved, None).as_ref(), Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn splits_the_extra_command_line() {
        assert_eq!(
            split_args("+set r_mode -1  +set name \"my name\""),
            ["+set", "r_mode", "-1", "+set", "name", "my name"]
        );
        assert!(split_args("   ").is_empty());
    }
}
