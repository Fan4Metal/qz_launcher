//! The player's configs, HUDs and demos of Quake Live, taken into Quake Zero's
//! `baseqz`: by itself into a new installation (one without any config), and
//! from the menu of the game's card.
//!
//! Quake Live keeps them in `<Quake Live>\<SteamID64>\baseq3`, a folder for
//! each Steam account played on this computer (the one used last is taken),
//! and runs those put by hand into its own `baseq3` too. The names are those
//! of Quake Zero (`qzconfig.cfg`, `repconfig.cfg`, `autoexec.cfg`).
//!
//! Nothing of Quake Live is changed, and nothing in `baseqz` is replaced
//! unless asked for: then only configs, their present text kept in the
//! history first. All are copies, demos too: `record` with the name of a demo
//! writes into the file that is there (`fopen` with "wb"), so through a hard
//! link it would destroy Quake Live's own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::failure::Failure;
use crate::files;
use crate::game::Install;
use crate::history::{self, Source, Store};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub configs: usize,
    /// Files of the player's HUDs, the `ui` folder (`cg_hudFiles` of a
    /// config names one).
    pub huds: usize,
    pub demos: usize,
    /// Those that are in `baseqz` already and stay as they are.
    pub kept: usize,
}

/// What Quake Live in `game` has to take.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Available {
    pub configs: usize,
    pub huds: usize,
    pub demos: usize,
    pub bytes: u64,
}

impl Available {
    pub fn count(&self) -> usize {
        self.configs + self.huds + self.demos
    }
}

pub fn available(game: &Path) -> Available {
    // The targets are not looked at.
    let nowhere = Install {
        dir: PathBuf::new(),
    };
    let mut found = Available::default();
    for item in items(&sources(game), &nowhere) {
        match item.kind {
            Kind::Config => found.configs += 1,
            Kind::Hud => found.huds += 1,
            Kind::Demo => found.demos += 1,
        }
        found.bytes += std::fs::metadata(&item.from).map_or(0, |m| m.len());
    }
    found
}

/// Takes the configs and demos into `install`; none when Quake Live or a
/// player's folder in it is not found. `sink` gets the files done and their
/// total; `cancel` stops between two files. A file that cannot be taken does
/// not stop the others: the first failure is told at the end.
pub fn import(
    install: &Install,
    replace: bool,
    cancel: &AtomicBool,
    sink: &dyn Fn(usize, usize),
) -> Result<Option<Imported>, Failure> {
    let Some(game) = crate::game_data::quake_live() else {
        return Ok(None);
    };
    let sources = sources(&game);
    log::info!("configs and demos of Quake Live: from {sources:?}");
    if sources.is_empty() {
        return Ok(None);
    }
    let store = Store::of(&install.dir);
    let imported = take(&sources, install, store.as_ref(), replace, cancel, sink)?;
    log::info!("configs and demos of Quake Live: {imported:?}");
    Ok(Some(imported))
}

/// When the newest config or demo in `base` was written; `None` without any.
fn newest(base: &Path) -> Option<std::time::SystemTime> {
    let (configs, demos) = (files::configs(base), files::demos(&base.join("demos")));
    configs.iter().chain(&demos).map(|e| e.modified).max()
}

/// The folders of the players in `game`, each named by its SteamID64, the
/// one that played last first.
pub fn players(game: &Path) -> Vec<PathBuf> {
    let mut players: Vec<_> = std::fs::read_dir(game)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.len() == 17 && name.chars().all(|c| c.is_ascii_digit())
        })
        .filter_map(|e| Some((newest(&e.path().join("baseq3"))?, e.path())))
        .collect();
    players.sort();
    players.into_iter().rev().map(|(_, dir)| dir).collect()
}

/// The folders to take from: the player's, then the game's own.
fn sources(game: &Path) -> Vec<PathBuf> {
    let player = players(game)
        .into_iter()
        .next()
        .map(|dir| dir.join("baseq3"));
    let own = Some(game.join("baseq3")).filter(|base| newest(base).is_some());
    player.into_iter().chain(own).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Config,
    Hud,
    Demo,
}

/// A file to take: from where, to where.
struct Item {
    from: PathBuf,
    to: PathBuf,
    kind: Kind,
}

/// The files of `dir` and its subfolders, as paths in it.
fn tree(dir: &Path, inner: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir.join(inner))
        .into_iter()
        .flatten()
        .flatten()
    {
        let path = inner.join(entry.file_name());
        // Links are left out: they may lead out of the folder, or back.
        match entry.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => tree(dir, &path, depth - 1, found),
            Ok(t) if t.is_file() => found.push(path),
            _ => {}
        }
    }
}

fn items(sources: &[PathBuf], install: &Install) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for base in sources {
        let configs = files::configs(base)
            .into_iter()
            // Quake Live's example for a server, not the player's.
            .filter(|e| !e.name.eq_ignore_ascii_case("server.cfg"))
            .map(|e| (install.base().join(&e.name), e.path, Kind::Config));
        let ui = base.join("ui");
        let mut huds = Vec::new();
        tree(&ui, Path::new(""), 6, &mut huds);
        let huds = huds.into_iter().map(|path| {
            let to = install.base().join("ui").join(&path);
            (to, ui.join(path), Kind::Hud)
        });
        let demos = files::demos(&base.join("demos"))
            .into_iter()
            .map(|e| (install.demos_dir().join(&e.name), e.path, Kind::Demo));
        for (to, from, kind) in configs.chain(huds).chain(demos) {
            // The player's own goes before one of the same name.
            if seen.insert(to.to_string_lossy().to_lowercase()) {
                items.push(Item { from, to, kind });
            }
        }
    }
    items
}

fn take(
    sources: &[PathBuf],
    install: &Install,
    store: Option<&Store>,
    replace: bool,
    cancel: &AtomicBool,
    sink: &dyn Fn(usize, usize),
) -> Result<Imported, Failure> {
    let items = items(sources, install);
    let mut imported = Imported::default();
    let mut first: Option<Failure> = None;
    let mut failed = 0;
    for (i, item) in items.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        sink(i, items.len());
        match take_one(item, store, replace) {
            Ok(false) => imported.kept += 1,
            Ok(true) => match item.kind {
                Kind::Config => imported.configs += 1,
                Kind::Hud => imported.huds += 1,
                Kind::Demo => imported.demos += 1,
            },
            Err(e) => {
                log::warn!("{e}");
                failed += 1;
                first.get_or_insert(e);
            }
        }
    }
    match first {
        Some(e) => Err(e
            .detail("files failed", format!("{failed} of {}", items.len()))
            .detail(
                "files taken",
                format!(
                    "{} configs, {} HUD files, {} demos",
                    imported.configs, imported.huds, imported.demos
                ),
            )),
        None => Ok(imported),
    }
}

/// Takes a file; false when the one already there stays.
fn take_one(item: &Item, store: Option<&Store>, replace: bool) -> Result<bool, Failure> {
    let (from, to) = (item.from.as_path(), item.to.as_path());
    let name = from.file_name().unwrap_or_default().to_string_lossy();
    let config = item.kind == Kind::Config;
    let failure = |e: std::io::Error| {
        let what = tr!(
            format!("{name} of Quake Live could not be taken"),
            format!("Не удалось забрать {name} из Quake Live")
        );
        Failure::io(what, to, &e).detail("from", from.display())
    };
    if to.exists() {
        // A config too large for the history could not be brought back.
        let replaceable = replace && config && {
            let size = std::fs::metadata(to).map_err(failure)?.len();
            size <= history::MAX_SIZE
        };
        let (Some(store), true) = (store, replaceable) else {
            return Ok(false);
        };
        if std::fs::read(from).map_err(failure)? == std::fs::read(to).map_err(failure)? {
            return Ok(false);
        }
        store.snapshot(to, Source::Outside).map_err(failure)?;
    }
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder).map_err(failure)?;
    }
    // Beside its target first, so that a copy cut off is not taken for it.
    let mut fresh = to.as_os_str().to_owned();
    fresh.push(format!(".{}", crate::update::FRESH));
    let fresh = PathBuf::from(fresh);
    std::fs::copy(from, &fresh)
        .and_then(|_| std::fs::rename(&fresh, to))
        .map_err(|e| {
            let _ = std::fs::remove_file(&fresh);
            failure(e)
        })?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Quake Live with a player and an empty Quake Zero, in a folder of
    /// their own.
    fn games(name: &str) -> (PathBuf, PathBuf, Install) {
        let dir =
            std::env::temp_dir().join(format!("qz_launcher_import_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let live = dir.join("Quake Live");
        let player = live.join("76561190000000001").join("baseq3");
        std::fs::create_dir_all(player.join("demos")).unwrap();
        std::fs::create_dir_all(player.join("ui").join("mine")).unwrap();
        std::fs::create_dir_all(live.join("baseq3")).unwrap();
        for (file, text) in [
            (player.join("qzconfig.cfg"), "bind w +forward"),
            (player.join("autoexec.cfg"), "exec mine"),
            (player.join("demos").join("duel.dm_91"), "demo"),
            (player.join("demos").join("notes.txt"), "no demo"),
            (player.join("ui").join("mine").join("hud.menu"), "hud"),
            (live.join("baseq3").join("server.cfg"), "example"),
            (live.join("baseq3").join("autoexec.cfg"), "older"),
            (live.join("baseq3").join("mine.cfg"), "by hand"),
        ] {
            std::fs::write(file, text).unwrap();
        }
        let install = Install {
            dir: dir.join("Quake Zero"),
        };
        (dir, live, install)
    }

    fn run(live: &Path, install: &Install, store: Option<&Store>, replace: bool) -> Imported {
        let go = AtomicBool::new(false);
        take(&sources(live), install, store, replace, &go, &|_, _| {}).unwrap()
    }

    #[test]
    fn a_new_installation_gets_the_configs_and_demos() {
        let (dir, live, install) = games("new");
        let there = Available {
            configs: 3,
            huds: 1,
            demos: 1,
            bytes: "bind w +forward".len() as u64
                + "exec mine".len() as u64
                + "by hand".len() as u64
                + "hud".len() as u64
                + "demo".len() as u64,
        };
        assert_eq!(available(&live), there);
        let imported = run(&live, &install, None, false);
        assert_eq!((imported.configs, imported.demos, imported.kept), (3, 1, 0));
        let read = |name: &str| std::fs::read_to_string(install.base().join(name)).unwrap();
        assert_eq!(read("qzconfig.cfg"), "bind w +forward");
        // The player's own, not the one of the game's folder.
        assert_eq!(read("autoexec.cfg"), "exec mine");
        assert_eq!(read("mine.cfg"), "by hand");
        assert_eq!(read("demos/duel.dm_91"), "demo");
        assert_eq!(
            (read("ui/mine/hud.menu").as_str(), imported.huds),
            ("hud", 1)
        );
        assert!(!install.base().join("server.cfg").exists());
        // Copies: a config changed or a demo recorded over here does not
        // reach Quake Live.
        for (name, text) in [("autoexec.cfg", "exec mine"), ("demos/duel.dm_91", "demo")] {
            std::fs::write(install.base().join(name), "changed").unwrap();
            let theirs = sources(&live)[0].join(name);
            assert_eq!(std::fs::read_to_string(theirs).unwrap(), text);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_is_there_stays_unless_asked_and_goes_into_the_history() {
        let (dir, live, install) = games("replace");
        let config = install.base().join("qzconfig.cfg");
        let demo = install.demos_dir().join("duel.dm_91");
        std::fs::create_dir_all(install.demos_dir()).unwrap();
        std::fs::write(&config, "mine").unwrap();
        std::fs::write(&demo, "my demo").unwrap();
        assert_eq!(run(&live, &install, None, false).kept, 2);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "mine");
        // Not without a history to keep the present text in.
        run(&live, &install, None, true);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "mine");

        let store = Store::at(&dir.join("history"), &install.dir);
        let imported = run(&live, &install, Some(&store), true);
        assert_eq!((imported.configs, imported.demos), (1, 0));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), "bind w +forward");
        assert_eq!(store.versions("qzconfig.cfg")[0].text().unwrap(), "mine");
        assert_eq!(std::fs::read_to_string(&demo).unwrap(), "my demo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_account_used_last_is_taken() {
        let (dir, live, _) = games("accounts");
        let old = live.join("76561190000000002").join("baseq3");
        std::fs::create_dir_all(&old).unwrap();
        let file = std::fs::File::create(old.join("qzconfig.cfg")).unwrap();
        let year_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(31_536_000);
        file.set_modified(year_ago).unwrap();
        let sources = sources(&live);
        assert_eq!(sources.len(), 2);
        assert!(sources[0].starts_with(live.join("76561190000000001")));
        let players = players(&live);
        assert_eq!(players.len(), 2);
        assert!(players[1].ends_with("76561190000000002"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_cannot_be_taken_does_not_stop_the_others() {
        let (dir, live, install) = games("failure");
        // A folder where a copy is to be written.
        std::fs::create_dir_all(install.base().join("autoexec.cfg.qznew")).unwrap();
        let go = AtomicBool::new(false);
        let failure = take(&sources(&live), &install, None, false, &go, &|_, _| {}).unwrap_err();
        assert!(failure.what.contains("autoexec.cfg"));
        assert!(failure.report().contains("files failed: 1 of 5"));
        assert!(install.base().join("qzconfig.cfg").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
