//! The game's demos and configs, as files in `baseqz`.
//!
//! Demos are `baseqz\demos\*.dm_<protocol>` (Quake Live's `dm_90` and
//! `dm_91`, Quake Zero's own), configs are `baseqz\*.cfg`. Both are listed
//! newest first; a config's text is read when it is selected.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: SystemTime,
    /// Of a demo the beginning of its recording; of a copy that of the copying.
    pub created: Option<SystemTime>,
}

impl Entry {
    /// The name without the extension: what `+demo` and `+exec` take.
    pub fn stem(&self) -> String {
        Path::new(&self.name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.name.clone())
    }

    pub fn extension(&self) -> String {
        Path::new(&self.name)
            .extension()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// The files of `dir` (not of its subfolders) whose extension `accept`s.
fn list(dir: &Path, accept: impl Fn(&str) -> bool) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let ext = Path::new(&name)
                .extension()?
                .to_string_lossy()
                .to_ascii_lowercase();
            accept(&ext).then(|| Entry {
                path: e.path(),
                name,
                size: meta.len(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                created: meta.created().ok(),
            })
        })
        .collect();
    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.name.cmp(&b.name)));
    entries
}

pub fn demos(dir: &Path) -> Vec<Entry> {
    list(dir, |ext| {
        ext.strip_prefix("dm_")
            .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
    })
}

pub fn configs(base: &Path) -> Vec<Entry> {
    list(base, |ext| ext == "cfg")
}

/// What a config is to the game, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigRole {
    /// Written by the game on exit: changes made here are overwritten.
    Written,
    /// Run by the game at start.
    Autoexec,
    /// Run when a mode starts on the server (ca.cfg, duel.cfg…).
    Mode,
    Own,
}

pub fn config_role(name: &str) -> ConfigRole {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "qzconfig.cfg" | "repconfig.cfg" | "qlconfig.cfg" | "q3config.cfg" => ConfigRole::Written,
        "autoexec.cfg" => ConfigRole::Autoexec,
        "ffa.cfg" | "duel.cfg" | "race.cfg" | "tdm.cfg" | "ca.cfg" | "ctf.cfg" | "1f.cfg"
        | "ob.cfg" | "har.cfg" | "ft.cfg" | "dom.cfg" | "ad.cfg" | "rr.cfg" => ConfigRole::Mode,
        _ => ConfigRole::Own,
    }
}

/// The configs as the Configs page lists them: `autoexec.cfg` pinned on
/// top, the player's own (the mode configs among them), then the ones the
/// game writes itself; each list keeps the newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfigGroups {
    pub autoexec: Option<Entry>,
    pub own: Vec<Entry>,
    pub game: Vec<Entry>,
}

impl ConfigGroups {
    pub fn of(list: &[Entry]) -> Self {
        let mut groups = Self::default();
        for entry in list {
            match config_role(&entry.name) {
                ConfigRole::Autoexec => groups.autoexec = Some(entry.clone()),
                ConfigRole::Written => groups.game.push(entry.clone()),
                ConfigRole::Mode | ConfigRole::Own => groups.own.push(entry.clone()),
            }
        }
        groups
    }

    /// The config chosen when none is: autoexec, else the newest own one.
    pub fn first(&self) -> Option<&Entry> {
        self.autoexec
            .as_ref()
            .or(self.own.first())
            .or(self.game.first())
    }
}

/// The configs a config runs with `exec`, as written (`metal`, `metal.cfg`):
/// commands split at `;` and line breaks, comments left out. Only those run
/// when the file is, so an `exec` inside the quotes of a `bind` or an
/// `alias` does not count; `exec "name"` does.
pub fn execs(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut words: Vec<String> = Vec::new();
        let mut word = String::new();
        let mut quoted = false;
        let mut had_quote = false;
        let mut chars = line.chars().peekable();
        let flush = |words: &mut Vec<String>, word: &mut String, had_quote: &mut bool| {
            if !word.is_empty() || *had_quote {
                words.push(std::mem::take(word));
            }
            *had_quote = false;
        };
        let end_command = |words: &mut Vec<String>, found: &mut Vec<String>| {
            if words.len() >= 2 && words[0].eq_ignore_ascii_case("exec") && !words[1].is_empty() {
                found.push(words[1].clone());
            }
            words.clear();
        };
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    quoted = !quoted;
                    had_quote = true;
                }
                '/' if !quoted && chars.peek() == Some(&'/') => break,
                ';' if !quoted => {
                    flush(&mut words, &mut word, &mut had_quote);
                    end_command(&mut words, &mut found);
                }
                c if c.is_whitespace() && !quoted => flush(&mut words, &mut word, &mut had_quote),
                c => word.push(c),
            }
        }
        flush(&mut words, &mut word, &mut had_quote);
        end_command(&mut words, &mut found);
    }
    found
}

/// The configs the game runs at start through `autoexec.cfg`: for each, by
/// its lower-case file name, the config whose `exec` runs it, followed from
/// autoexec down through the configs it runs. `read` gives a config's text
/// by its file name.
pub fn startup_chain(
    list: &[Entry],
    read: impl Fn(&Path) -> Option<String>,
) -> std::collections::HashMap<String, String> {
    let mut chain = std::collections::HashMap::new();
    let find = |name: &str| list.iter().find(|e| e.name.eq_ignore_ascii_case(name));
    let Some(autoexec) = find("autoexec.cfg") else {
        return chain;
    };
    let mut queue = vec![autoexec.clone()];
    while let Some(parent) = queue.pop() {
        let Some(text) = read(&parent.path) else {
            continue;
        };
        for name in execs(&text) {
            let name = name.replace('\\', "/");
            let name = if Path::new(&name).extension().is_some() {
                name
            } else {
                format!("{name}.cfg")
            };
            let Some(child) = find(&name) else {
                continue;
            };
            let key = child.name.to_ascii_lowercase();
            if key == "autoexec.cfg" || chain.contains_key(&key) {
                continue;
            }
            chain.insert(key, parent.name.clone());
            queue.push(child.clone());
        }
    }
    chain
}

/// Makes an `autoexec.cfg` in `base` (the game runs it at start), unless
/// there is one.
pub fn create_autoexec(base: &Path) -> std::io::Result<PathBuf> {
    let path = base.join("autoexec.cfg");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut file| {
            use std::io::Write;
            file.write_all(b"// Run by the game at start: settings of your own go here.\n")
        })?;
    Ok(path)
}

/// A config's text as the editor takes it: line breaks as `\n`, without the
/// byte order mark; how the file had them is kept to write it back the same.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigText {
    pub text: String,
    pub crlf: bool,
    pub bom: bool,
    /// Why it cannot be edited here, if so: it is shown, not written back.
    pub locked: Option<Locked>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Locked {
    /// Larger than the editor takes; only its start is shown.
    TooLarge,
    /// Not UTF-8 (an old code page): saving would change its letters.
    NotUtf8,
}

pub fn read_config(path: &Path, limit: usize) -> std::io::Result<ConfigText> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    let mut locked = None;
    if bytes.len() > limit {
        bytes.truncate(limit);
        locked = Some(Locked::TooLarge);
    }
    let bom = bytes.starts_with(b"\xEF\xBB\xBF");
    let body = if bom { &bytes[3..] } else { &bytes[..] };
    let text = match std::str::from_utf8(body) {
        Ok(text) => text.to_owned(),
        // A cut in the middle of a letter is not a wrong encoding.
        Err(e) if locked.is_some() && e.error_len().is_none() => {
            String::from_utf8_lossy(&body[..e.valid_up_to()]).into_owned()
        }
        Err(_) => {
            locked = locked.or(Some(Locked::NotUtf8));
            String::from_utf8_lossy(body).into_owned()
        }
    };
    let crlf = text.contains("\r\n");
    Ok(ConfigText {
        text: if crlf {
            text.replace("\r\n", "\n")
        } else {
            text
        },
        crlf,
        bom,
        locked,
    })
}

/// Writes `text` (with `\n` line breaks) as the config `path`, with the line
/// breaks and byte order mark `like` had; through a temporary file, so a
/// failed write leaves the old one.
pub fn write_config(path: &Path, text: &str, like: &ConfigText) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(text.len() + 64);
    if like.bom {
        bytes.extend_from_slice(b"\xEF\xBB\xBF");
    }
    if like.crlf {
        bytes.extend_from_slice(text.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
    } else {
        bytes.extend_from_slice(text.as_bytes());
    }
    replace_file(path, &bytes)
}

/// Writes `bytes` as `path` through a temporary file beside it.
pub fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".qznew");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The configs the game writes on exit, as they were before a game that is
/// to leave them alone: a demo with its own settings, whose `+set` values
/// the game would otherwise save as the player's.
pub struct Written {
    base: PathBuf,
    /// Every such config there was, read or not.
    existed: Vec<PathBuf>,
    kept: Vec<(PathBuf, Vec<u8>)>,
}

impl Written {
    pub fn keep(base: &Path) -> Self {
        let existed: Vec<PathBuf> = configs(base)
            .into_iter()
            .filter(|c| config_role(&c.name) == ConfigRole::Written)
            .map(|c| c.path)
            .collect();
        let kept = existed
            .iter()
            .filter_map(|p| std::fs::read(p).ok().map(|b| (p.clone(), b)))
            .collect();
        Self {
            base: base.to_owned(),
            existed,
            kept,
        }
    }

    /// Puts back the configs the game changed and removes those it wrote
    /// anew; how many it put back or removed.
    pub fn restore(&self) -> usize {
        let mut count = 0;
        for (path, bytes) in &self.kept {
            if std::fs::read(path).ok().as_deref() == Some(bytes.as_slice()) {
                continue;
            }
            match replace_file(path, bytes) {
                Ok(()) => count += 1,
                Err(e) => log::warn!("restore {}: {e}", path.display()),
            }
        }
        for entry in configs(&self.base) {
            if config_role(&entry.name) == ConfigRole::Written
                && !self.existed.contains(&entry.path)
            {
                match std::fs::remove_file(&entry.path) {
                    Ok(()) => count += 1,
                    Err(e) => log::warn!("remove {}: {e}", entry.path.display()),
                }
            }
        }
        count
    }
}

/// A free name for a copy of `entry`: `name (2).cfg`, `name (3).cfg`…
pub fn copy_name(entry: &Entry) -> PathBuf {
    let dir = entry.path.parent().unwrap_or(Path::new("."));
    let (stem, ext) = (entry.stem(), entry.extension());
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{ext}")))
        .find(|p| !p.exists())
        .unwrap()
}

/// Moves `path` to the Recycle Bin. Not for the main thread: the Shell may
/// run the thread's messages meanwhile (see `win::shell_open`).
pub fn recycle(path: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    // A list of paths ended by an empty one: two NULs at the end.
    let mut from = crate::win::wide(path);
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    let result = unsafe { SHFileOperationW(&mut op) };
    if result == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("error {result:#x}"))
    }
}

/// A size for people: `512 B`, `16.4 KB`, `3.2 MB`.
pub fn human_size(bytes: u64) -> String {
    let (kb, mb) = (1024.0, 1024.0 * 1024.0);
    let b = bytes as f64;
    let (value, unit) = if b < kb {
        return crate::tr!(format!("{bytes} B"), format!("{bytes} Б"));
    } else if b < mb {
        (b / kb, crate::tr!("KB", "КБ"))
    } else {
        (b / mb, crate::tr!("MB", "МБ"))
    };
    let text = format!("{value:.1}");
    let text = match crate::i18n::lang() {
        crate::i18n::Lang::Ru => text.replace('.', ","),
        crate::i18n::Lang::En => text,
    };
    format!("{text} {unit}")
}

/// `2026-12-17 23:42` in local time.
pub fn local_time(time: SystemTime) -> String {
    local_time_as(time, false)
}

/// The local time with its seconds.
pub fn local_time_seconds(time: SystemTime) -> String {
    local_time_as(time, true)
}

fn local_time_as(time: SystemTime, seconds: bool) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Ok(since) = time.duration_since(SystemTime::UNIX_EPOCH) else {
        return String::new();
    };
    // FILETIME counts 100 ns from 1601.
    let ticks = since.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut utc: SYSTEMTIME = std::mem::zeroed();
        let mut local: SYSTEMTIME = std::mem::zeroed();
        if FileTimeToSystemTime(&ft, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return String::new();
        }
        let mut text = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
        );
        if seconds {
            text.push_str(&format!(":{:02}", local.wSecond));
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_config_back_as_it_was() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_cfg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.cfg");
        std::fs::write(&path, b"\xEF\xBB\xBFseta a 1\r\nseta b 2\r\n").unwrap();
        let read = read_config(&path, 1024).unwrap();
        assert_eq!(read.text, "seta a 1\nseta b 2\n");
        assert!(read.crlf && read.bom && read.locked.is_none());
        write_config(&path, "seta a 3\nseta b 2\n", &read).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"\xEF\xBB\xBFseta a 3\r\nseta b 2\r\n"
        );
        std::fs::write(&path, b"say \xcf\xf0\xe8\xe2\xe5\xf2\n").unwrap();
        assert_eq!(
            read_config(&path, 1024).unwrap().locked,
            Some(Locked::NotUtf8)
        );
        std::fs::write(&path, "say Привет\n").unwrap();
        // Five bytes end in the middle of the "П".
        let cut = read_config(&path, 5).unwrap();
        assert_eq!(
            (cut.text.as_str(), cut.locked),
            ("say ", Some(Locked::TooLarge))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_demos_and_configs() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_files_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.dm_91", "b.dm_90", "c.dm_", "d.txt", "e.cfg", "F.CFG"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let mut demos: Vec<_> = demos(&dir).into_iter().map(|e| e.name).collect();
        demos.sort();
        assert_eq!(demos, ["a.dm_91", "b.dm_90"]);
        let mut configs: Vec<_> = configs(&dir).into_iter().map(|e| e.stem()).collect();
        configs.sort();
        assert_eq!(configs, ["F", "e"]);
        let entry = super::configs(&dir)
            .into_iter()
            .find(|e| e.name == "e.cfg")
            .unwrap();
        assert_eq!(copy_name(&entry).file_name().unwrap(), "e (2).cfg");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn puts_the_written_configs_back() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_written_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qzconfig.cfg"), b"seta r_fullscreen \"1\"\r\n").unwrap();
        std::fs::write(dir.join("autoexec.cfg"), b"bind x kill").unwrap();
        let written = Written::keep(&dir);
        // What the game does with a demo's `+set r_fullscreen 0`.
        std::fs::write(dir.join("qzconfig.cfg"), b"seta r_fullscreen \"0\"\r\n").unwrap();
        std::fs::write(dir.join("repconfig.cfg"), b"seta r_mode \"-1\"").unwrap();
        std::fs::write(dir.join("autoexec.cfg"), b"bind y kill").unwrap();
        assert_eq!(written.restore(), 2);
        let read = |name: &str| std::fs::read(dir.join(name)).ok();
        assert_eq!(
            read("qzconfig.cfg").unwrap(),
            b"seta r_fullscreen \"1\"\r\n"
        );
        assert_eq!(read("repconfig.cfg"), None);
        // The player's own configs are theirs to change.
        assert_eq!(read("autoexec.cfg").unwrap(), b"bind y kill");
        assert_eq!(written.restore(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_configs_a_config_runs() {
        let text = "exec metal.cfg\nexec metal_gfx // video\n// exec old\n\
                    seta a 1; exec \"spaced\"\nbind f \"exec bound\"\nalias x \"exec aliased\"\nEXEC Upper";
        assert_eq!(execs(text), ["metal.cfg", "metal_gfx", "spaced", "Upper"]);
    }

    #[test]
    fn follows_the_startup_chain() {
        let entry = |name: &str| Entry {
            path: PathBuf::from(name),
            name: name.to_owned(),
            size: 1,
            modified: SystemTime::UNIX_EPOCH,
            created: None,
        };
        let list: Vec<Entry> = [
            "autoexec.cfg",
            "metal.cfg",
            "gfx.cfg",
            "hud.cfg",
            "spare.cfg",
        ]
        .into_iter()
        .map(entry)
        .collect();
        let read = |path: &Path| {
            Some(
                match path.to_str().unwrap() {
                    "autoexec.cfg" => "exec metal\nexec missing",
                    "metal.cfg" => "exec GFX.cfg; exec hud\nexec autoexec",
                    "hud.cfg" => "exec metal",
                    _ => "",
                }
                .to_owned(),
            )
        };
        let chain = startup_chain(&list, read);
        assert_eq!(chain.len(), 3);
        assert_eq!(chain["metal.cfg"], "autoexec.cfg");
        assert_eq!(chain["gfx.cfg"], "metal.cfg");
        assert_eq!(chain["hud.cfg"], "metal.cfg");
        assert!(startup_chain(&list[1..], |_| None).is_empty());
    }

    #[test]
    fn groups_the_configs() {
        let entry = |name: &str| Entry {
            path: PathBuf::from(name),
            name: name.to_owned(),
            size: 1,
            modified: SystemTime::UNIX_EPOCH,
            created: None,
        };
        let list: Vec<Entry> = [
            "qzconfig.cfg",
            "metal.cfg",
            "ca.cfg",
            "AutoExec.cfg",
            "repconfig.cfg",
        ]
        .into_iter()
        .map(entry)
        .collect();
        let groups = ConfigGroups::of(&list);
        let names = |l: &[Entry]| l.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(groups.autoexec.as_ref().unwrap().name, "AutoExec.cfg");
        assert_eq!(names(&groups.own), ["metal.cfg", "ca.cfg"]);
        assert_eq!(names(&groups.game), ["qzconfig.cfg", "repconfig.cfg"]);
        assert_eq!(groups.first().unwrap().name, "AutoExec.cfg");
        let groups = ConfigGroups::of(&list[..1]);
        assert_eq!(groups.first().unwrap().name, "qzconfig.cfg");

        let dir = std::env::temp_dir().join(format!("qz_launcher_autoexec_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = create_autoexec(&dir).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("//"));
        assert!(create_autoexec(&dir).is_err(), "an existing one is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn knows_the_games_configs() {
        assert_eq!(config_role("qzconfig.cfg"), ConfigRole::Written);
        assert_eq!(config_role("AUTOEXEC.cfg"), ConfigRole::Autoexec);
        assert_eq!(config_role("ca.cfg"), ConfigRole::Mode);
        assert_eq!(config_role("metal.cfg"), ConfigRole::Own);
    }

    #[test]
    fn sizes_for_people() {
        crate::i18n::set_lang(crate::i18n::Lang::En);
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(16_998), "16.6 KB");
        assert_eq!(human_size(33_602_251), "32.0 MB");
    }
}
