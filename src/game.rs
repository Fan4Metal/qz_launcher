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
/// The file in the game's folder a running game takes a server from (see
/// `Install::join`), and the variable that names it.
const JOIN_FILE: &str = "quakezero-join.txt";
const JOIN_ENV: &str = "QUAKEZERO_JOIN";

/// What became of a server handed to the running game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Joined {
    Taken,
    /// Another server was handed over before the game took this one.
    Replaced,
    /// The game quit without taking it.
    Quit,
    /// The game runs but did not take it in time.
    Unanswered,
}

/// What became of showing the running game (`Install::show_soon`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    Window,
    /// It runs without a window: hung as it quit, or its exe is held by
    /// another program.
    NoWindow,
    /// It has quit meanwhile.
    Quit,
}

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
        self.exes().iter().any(|exe| crate::win::exe_in_use(exe))
    }

    fn exes(&self) -> [PathBuf; 2] {
        [EXE, EXE_VULKAN].map(|name| self.dir.join("bin").join(name))
    }

    /// Brings the running game's window to the front; not on the UI thread.
    pub fn show(&self) -> bool {
        crate::win::bring_to_front(&self.exes())
    }

    /// `show`, waiting for the window of a game that is starting up; what the
    /// game does when there is none after `wait`.
    pub fn show_soon(&self, wait: std::time::Duration) -> Shown {
        let until = std::time::Instant::now() + wait;
        loop {
            if self.show() {
                return Shown::Window;
            }
            if !self.running() {
                return Shown::Quit;
            }
            if std::time::Instant::now() >= until {
                return Shown::NoWindow;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }

    /// Makes the running game connect to `server`: four times a second it
    /// looks for a file with an address (`CL_LauncherJoinFrame`), removes it
    /// and connects, whoever started the game. Returns when it has, or after
    /// `wait`: a game loading a map does not look. Not on the UI thread.
    pub fn join(
        &self,
        server: std::net::SocketAddrV4,
        wait: std::time::Duration,
    ) -> std::io::Result<Joined> {
        let (file, address) = (self.dir.join(JOIN_FILE), server.to_string());
        crate::files::replace_file(&file, address.as_bytes())?;
        let until = std::time::Instant::now() + wait;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            match std::fs::read(&file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Joined::Taken),
                Ok(text) if text != address.as_bytes() => return Ok(Joined::Replaced),
                // Also unreadable for a moment, as the game removes it.
                _ => {}
            }
            let running = self.running();
            if !running || std::time::Instant::now() >= until {
                // Not left for the next game, which would connect by itself.
                // Gone already: taken at the last moment.
                return Ok(match std::fs::remove_file(&file) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Joined::Taken,
                    _ if running => Joined::Unanswered,
                    _ => Joined::Quit,
                });
            }
        }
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
        // By name the game takes the file however old it is.
        let join = self.dir.join(JOIN_FILE);
        let _ = std::fs::remove_file(&join);
        command.env(JOIN_ENV, join);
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

/// The folder of the official launcher, wherever it is: it registers itself
/// at its start as the program that opens demos, and stays registered when
/// the folder is deleted.
fn official_dir() -> Option<PathBuf> {
    const COMMAND: &str = r"Software\Classes\quakezero.demo\shell\open\command";
    let command = windows_registry::CURRENT_USER
        .open(COMMAND)
        .and_then(|key| key.get_string(""))
        .ok()?;
    Some(command_exe(&command)?.parent()?.to_path_buf())
}

/// The program of a command line of the registry: `"<exe>" "%1"`.
fn command_exe(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let exe = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?.0,
        None => command.split(' ').next()?,
    };
    (!exe.is_empty()).then(|| PathBuf::from(exe))
}

/// The game's folder: the one in the settings, else that of the official
/// launcher, else the first found where it is usually installed.
pub fn find(saved: &str) -> Option<Install> {
    if !saved.is_empty()
        && let Some(install) = Install::at(saved)
    {
        return Some(install);
    }
    first_with_game(official_dir().into_iter().chain(candidates()))
}

fn first_with_game(dirs: impl IntoIterator<Item = PathBuf>) -> Option<Install> {
    dirs.into_iter()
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
pub fn drive(path: &Path) -> Option<char> {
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
/// folder, or an empty one to install into. What a first installation cut off
/// left of its download does not count.
pub fn acceptable_dir(dir: &Path) -> bool {
    Install::at(dir).is_some()
        || std::fs::read_dir(dir).is_ok_and(|mut entries| {
            entries.all(|e| e.is_ok_and(|e| e.file_name() == crate::update::PART))
        })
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

    /// An installation whose game "runs": its exe held as Windows holds a
    /// running program's.
    fn running_game(name: &str) -> (Install, std::fs::File) {
        use std::os::windows::fs::OpenOptionsExt;
        let dir =
            std::env::temp_dir().join(format!("qz_launcher_join_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let exe = dir.join("bin").join(EXE);
        std::fs::write(&exe, b"game").unwrap();
        const FILE_SHARE_READ: u32 = 1;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&exe)
            .unwrap();
        let install = Install { dir };
        assert!(install.running());
        (install, held)
    }

    const SOON: std::time::Duration = std::time::Duration::from_millis(400);

    #[test]
    fn a_running_game_takes_the_server() {
        let (install, _held) = running_game("taken");
        let file = install.dir.join(JOIN_FILE);
        let game = std::thread::spawn(move || {
            loop {
                if let Ok(text) = std::fs::read_to_string(&file)
                    && std::fs::remove_file(&file).is_ok()
                {
                    return text;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        });
        let server = "127.0.0.1:27960".parse().unwrap();
        let wait = std::time::Duration::from_secs(10);
        assert_eq!(install.join(server, wait).unwrap(), Joined::Taken);
        assert_eq!(game.join().unwrap(), "127.0.0.1:27960");
        let _ = std::fs::remove_dir_all(&install.dir);
    }

    #[test]
    fn a_game_without_a_window_is_told_from_one_that_quit() {
        let (install, held) = running_game("window");
        assert_eq!(install.show_soon(SOON), Shown::NoWindow);
        drop(held);
        assert_eq!(install.show_soon(SOON), Shown::Quit);
        let _ = std::fs::remove_dir_all(&install.dir);
    }

    #[test]
    fn a_server_not_taken_is_not_left_for_the_next_game() {
        let (install, held) = running_game("left");
        let server = "127.0.0.1:27960".parse().unwrap();
        assert_eq!(install.join(server, SOON).unwrap(), Joined::Unanswered);
        assert!(!install.dir.join(JOIN_FILE).exists());
        drop(held);
        assert_eq!(install.join(server, SOON).unwrap(), Joined::Quit);
        assert!(!install.dir.join(JOIN_FILE).exists());
        let _ = std::fs::remove_dir_all(&install.dir);
    }

    #[test]
    fn a_later_server_goes_before_an_earlier_one() {
        let (install, _held) = running_game("later");
        let first = install.clone();
        let wait = std::time::Duration::from_secs(10);
        let waiting =
            std::thread::spawn(move || first.join("127.0.0.1:1".parse().unwrap(), wait).unwrap());
        std::thread::sleep(std::time::Duration::from_millis(250));
        let second = install.join("127.0.0.1:2".parse().unwrap(), SOON).unwrap();
        assert_eq!(second, Joined::Unanswered);
        assert_eq!(waiting.join().unwrap(), Joined::Replaced);
        let _ = std::fs::remove_dir_all(&install.dir);
    }

    /// The real game of the folder in `QZ_TEST_GAME` (a copy, not the one
    /// played: it writes its configs), started in a small window and sent to
    /// a socket of this test, which gets its request for a connection.
    #[test]
    #[ignore]
    fn the_real_game_switches_its_server() {
        let dir = std::env::var_os("QZ_TEST_GAME").expect("QZ_TEST_GAME");
        let install = Install::at(PathBuf::from(dir)).unwrap();
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let std::net::SocketAddr::V4(server) = socket.local_addr().unwrap() else {
            unreachable!()
        };
        let wait = std::time::Duration::from_secs(25);
        socket.set_read_timeout(Some(wait)).unwrap();
        // Left by a game that was killed, as this one is: the next asks about
        // the safe mode.
        let _ = std::fs::remove_file(install.base().join("profile.pid"));
        let extra = "+set r_fullscreen 0 +set r_mode 3 +set s_volume 0 +set s_musicvolume 0";
        let mut game = install.launch(Renderer::Vulkan, &[], extra).unwrap();
        let shown = (0..150).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(100));
            install.show()
        });
        let joined = install.join(server, wait);
        let mut packet = [0u8; 4096];
        let received = socket.recv(&mut packet);
        let _ = game.kill();
        let _ = game.wait();
        assert!(shown, "no window");
        assert_eq!(joined.unwrap(), Joined::Taken);
        let text = String::from_utf8_lossy(&packet[..received.unwrap()]).into_owned();
        println!("{:?}", text.chars().take(40).collect::<String>());
        assert!(text.contains("getchallenge"), "{text:?}");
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
        // The launcher was closed or killed during the download.
        std::fs::write(dir.join(crate::update::PART), b"x").unwrap();
        assert_eq!(new_dir(&saved, None).as_ref(), Some(&dir));
        std::fs::write(dir.join("theirs.txt"), b"x").unwrap();
        assert_ne!(new_dir(&saved, None).as_ref(), Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_folder_of_the_official_launcher() {
        let exe = |command| command_exe(command);
        let theirs = PathBuf::from(r"D:\My Games\qz\quakezero-launcher.exe");
        assert_eq!(
            exe(r#""D:\My Games\qz\quakezero-launcher.exe" "%1""#),
            Some(theirs)
        );
        assert_eq!(exe(r"D:\qz\l.exe %1"), Some(PathBuf::from(r"D:\qz\l.exe")));
        assert_eq!(exe(""), None);
        assert_eq!(exe(r#""D:\cut off"#), None);

        // A folder deleted since is passed over.
        let dir = std::env::temp_dir().join(format!("qz_launcher_official_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        std::fs::write(dir.join("bin").join(EXE), b"x").unwrap();
        let found = first_with_game([dir.join("gone"), dir.clone()]);
        assert_eq!(found.map(|i| i.dir), Some(dir.clone()));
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
