//! The history of the configs: a copy of a config each time it changes,
//! kept beside the settings (`history\<game>\<config>\<time>-<source>.cfg`),
//! so that its changes can be followed and an earlier version put back.
//!
//! A copy is taken when the launcher saves a config, when a scan of the
//! folder finds one changed (edited outside, or new to the history), before
//! the game starts and after it quits (what the game wrote itself, as
//! `qzconfig.cfg`), and when a version is restored. A copy equal to the
//! newest one is not taken. At most [`KEEP`] copies of a config are kept.
//! The copies are the file's bytes as they were, its line breaks and byte
//! order mark included.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The copies kept of each config; older ones are removed.
pub const KEEP: usize = 100;
/// A config larger than this is not copied (the editor takes 1 MB).
pub const MAX_SIZE: u64 = 1024 * 1024;

/// Held while a copy is taken: scans, saves and games do it on threads of
/// their own, and two at once would each find the other's copy missing.
static TAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What made a version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The file as the history first saw it.
    First,
    /// Saved in the launcher's editor.
    Saved,
    /// Changed by another program (found by a scan, or before the game).
    Outside,
    /// Written while the game ran (found as it quit).
    Game,
    /// An earlier version put back.
    Restored,
}

impl Source {
    fn code(self) -> char {
        match self {
            Source::First => 'f',
            Source::Saved => 's',
            Source::Outside => 'o',
            Source::Game => 'g',
            Source::Restored => 'r',
        }
    }

    fn from_code(c: &str) -> Option<Self> {
        Some(match c {
            "f" => Source::First,
            "s" => Source::Saved,
            "o" => Source::Outside,
            "g" => Source::Game,
            "r" => Source::Restored,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Source::First => crate::tr!("First seen", "Первая версия"),
            Source::Saved => crate::tr!("Saved in the launcher", "Сохранено в лаунчере"),
            Source::Outside => crate::tr!("Changed outside", "Изменено снаружи"),
            Source::Game => crate::tr!("Written by the game", "Записано игрой"),
            Source::Restored => crate::tr!("Earlier version restored", "Возвращена версия"),
        }
    }
}

/// A copy of a config.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// Milliseconds since 1970, also its name.
    pub millis: u64,
    pub source: Source,
    pub file: PathBuf,
}

impl Version {
    pub fn time(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.millis)
    }

    /// Its text as the editor has it: no byte order mark, `\n` line breaks.
    pub fn text(&self) -> std::io::Result<String> {
        std::fs::read(&self.file).map(|bytes| text_of(&bytes))
    }
}

/// A config's bytes as text, as `files::read_config` gives it.
pub fn text_of(bytes: &[u8]) -> String {
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    String::from_utf8_lossy(body).replace("\r\n", "\n")
}

/// The history of the configs of one game folder.
#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The history of the game in `game_dir`, beside the settings; none
    /// without a settings folder.
    pub fn of(game_dir: &Path) -> Option<Self> {
        let root = crate::settings::location().dir()?.join("history");
        Some(Self::at(&root, game_dir))
    }

    /// The history of `game_dir` under `root`.
    pub fn at(root: &Path, game_dir: &Path) -> Self {
        let key = game_dir.to_string_lossy().to_lowercase();
        let dir = root.join(format!("{:016x}", fnv1a(key.as_bytes())));
        Self { dir }
    }

    /// The folder of the copies of config `name`.
    fn folder(&self, name: &str) -> PathBuf {
        self.dir.join(name.to_lowercase())
    }

    /// The copies of config `name`, newest first.
    pub fn versions(&self, name: &str) -> Vec<Version> {
        let Ok(entries) = std::fs::read_dir(self.folder(name)) else {
            return Vec::new();
        };
        let mut list: Vec<Version> = entries
            .filter_map(|e| {
                let file = e.ok()?.path();
                let stem = file.file_stem()?.to_str()?;
                let (millis, code) = stem.split_once('-')?;
                Some(Version {
                    millis: millis.parse().ok()?,
                    source: Source::from_code(code)?,
                    file: file.clone(),
                })
            })
            .collect();
        list.sort_by_key(|v| std::cmp::Reverse(v.millis));
        list
    }

    /// Copies the config at `path` unless the newest copy is the same; a
    /// config without a history yet gets [`Source::First`]. Returns the new
    /// version, if one was taken.
    pub fn snapshot(&self, path: &Path, source: Source) -> std::io::Result<Option<Version>> {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            return Ok(None);
        };
        let _taking = TAKING.lock().unwrap_or_else(|e| e.into_inner());
        if std::fs::metadata(path)?.len() > MAX_SIZE {
            return Ok(None);
        }
        let bytes = std::fs::read(path)?;
        let versions = self.versions(name);
        let source = match versions.first() {
            None => Source::First,
            Some(newest) if std::fs::read(&newest.file).ok().as_deref() == Some(&bytes) => {
                return Ok(None);
            }
            Some(_) => source,
        };
        let folder = self.folder(name);
        if !self.dir.exists() {
            std::fs::create_dir_all(&self.dir)?;
            // Which game this is, for a person looking into the folder.
            if let Some(game) = path.parent().and_then(Path::parent) {
                let _ = std::fs::write(self.dir.join("game.txt"), game.display().to_string());
            }
        }
        std::fs::create_dir_all(&folder)?;
        // Later than the newest, even when the clock went back or two copies
        // come in one millisecond.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let millis = versions.first().map_or(now, |v| now.max(v.millis + 1));
        let file = folder.join(format!("{millis:013}-{}.cfg", source.code()));
        let tmp = file.with_extension("tmp");
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, &file)?;
        for old in versions.iter().skip(KEEP - 1) {
            let _ = std::fs::remove_file(&old.file);
        }
        Ok(Some(Version {
            millis,
            source,
            file,
        }))
    }

    /// Copies every config of `paths` (see [`Store::snapshot`]); errors are
    /// logged.
    pub fn snapshot_all<'a>(&self, paths: impl IntoIterator<Item = &'a Path>, source: Source) {
        for path in paths {
            if let Err(e) = self.snapshot(path, source) {
                log::warn!("cannot keep a copy of {}: {e}", path.display());
            }
        }
    }

    /// Puts `version` back as the config at `path`, the file as it is now
    /// kept first; the restored file becomes the newest version.
    pub fn restore(&self, version: &Version, path: &Path) -> std::io::Result<()> {
        let bytes = std::fs::read(&version.file)?;
        if path.exists() {
            self.snapshot(path, Source::Outside)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".qznew");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        self.snapshot(path, Source::Restored)?;
        Ok(())
    }
}

/// FNV-1a, 64 bits: a short stable name for a game folder.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// One line of a comparison.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// The same in both, with its numbers in the old and the new text.
    Same(usize, usize, String),
    Removed(usize, String),
    Added(usize, String),
    /// Unchanged lines left out between two groups of changes.
    Gap,
}

/// The changes from `old` to `new`, with `context` unchanged lines around
/// each group of them; empty when the texts are the same.
pub fn compare(old: &str, new: &str, context: usize) -> Vec<Line> {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old, new);
    let mut lines = Vec::new();
    for (i, group) in diff.grouped_ops(context).iter().enumerate() {
        if i > 0 {
            lines.push(Line::Gap);
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let text = change.value().trim_end_matches(['\n', '\r']).to_owned();
                lines.push(match change.tag() {
                    ChangeTag::Equal => Line::Same(
                        change.old_index().unwrap_or(0) + 1,
                        change.new_index().unwrap_or(0) + 1,
                        text,
                    ),
                    ChangeTag::Delete => Line::Removed(change.old_index().unwrap_or(0) + 1, text),
                    ChangeTag::Insert => Line::Added(change.new_index().unwrap_or(0) + 1, text),
                });
            }
        }
    }
    lines
}

/// The lines added and removed from `old` to `new`.
pub fn counts(old: &str, new: &str) -> (usize, usize) {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_lines(old, new);
    diff.iter_all_changes()
        .fold((0, 0), |(added, removed), c| match c.tag() {
            ChangeTag::Insert => (added + 1, removed),
            ChangeTag::Delete => (added, removed + 1),
            ChangeTag::Equal => (added, removed),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("qz_history_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game").join("baseqz")).unwrap();
        dir
    }

    #[test]
    fn copies_taken_at_once_are_not_doubled() {
        let root = temp("at_once");
        let config = root.join("game").join("baseqz").join("a.cfg");
        let store = Store::at(&root.join("history"), &root.join("game"));
        for change in 0..20 {
            std::fs::write(&config, format!("seta a {change}")).unwrap();
            std::thread::scope(|s| {
                for _ in 0..4 {
                    s.spawn(|| store.snapshot(&config, Source::Outside).unwrap());
                }
            });
            assert_eq!(store.versions("a.cfg").len(), change + 1);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_a_copy_of_each_change() {
        let root = temp("keeps");
        let game = root.join("game");
        let config = game.join("baseqz").join("Metal.cfg");
        let store = Store::at(&root.join("history"), &game);

        std::fs::write(&config, "seta cg_fov 100\r\n").unwrap();
        let first = store.snapshot(&config, Source::Outside).unwrap().unwrap();
        assert_eq!(first.source, Source::First);
        // The same text again is not kept.
        assert_eq!(store.snapshot(&config, Source::Game).unwrap(), None);
        std::fs::write(&config, "seta cg_fov 110\r\n").unwrap();
        let saved = store.snapshot(&config, Source::Saved).unwrap().unwrap();
        assert!(saved.millis > first.millis);

        // Newest first, the name case ignored, the bytes as they were.
        let versions = store.versions("metal.cfg");
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[0].source, Source::Saved);
        assert_eq!(
            std::fs::read(&versions[1].file).unwrap(),
            b"seta cg_fov 100\r\n"
        );
        assert_eq!(versions[1].text().unwrap(), "seta cg_fov 100\n");

        // Restoring keeps the file as it is first, and the result after.
        std::fs::write(&config, "seta cg_fov 120\r\n").unwrap();
        store.restore(&versions[1], &config).unwrap();
        assert_eq!(std::fs::read(&config).unwrap(), b"seta cg_fov 100\r\n");
        let after: Vec<Source> = store
            .versions("metal.cfg")
            .iter()
            .map(|v| v.source)
            .collect();
        assert_eq!(
            after,
            [
                Source::Restored,
                Source::Outside,
                Source::Saved,
                Source::First
            ]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn keeps_at_most_the_newest() {
        let root = temp("prune");
        let game = root.join("game");
        let config = game.join("baseqz").join("a.cfg");
        let store = Store::at(&root.join("history"), &game);
        for i in 0..KEEP + 5 {
            std::fs::write(&config, format!("echo {i}")).unwrap();
            store.snapshot(&config, Source::Saved).unwrap();
        }
        let versions = store.versions("a.cfg");
        assert_eq!(versions.len(), KEEP);
        assert_eq!(versions[0].text().unwrap(), format!("echo {}", KEEP + 4));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn compares_texts() {
        let old = "a\nb\nc\nd\ne\nf\ng\nh\n";
        let new = "a\nB\nc\nd\ne\nf\ng\nh\ni\n";
        assert_eq!(
            compare(old, new, 1),
            [
                Line::Same(1, 1, "a".into()),
                Line::Removed(2, "b".into()),
                Line::Added(2, "B".into()),
                Line::Same(3, 3, "c".into()),
                Line::Gap,
                Line::Same(8, 8, "h".into()),
                Line::Added(9, "i".into()),
            ]
        );
        assert!(compare(old, old, 3).is_empty());
        assert_eq!(counts(old, new), (2, 1));
        assert_eq!(counts("", "x\ny\n"), (2, 0));
    }
}
