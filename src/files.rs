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

/// A config's text, at most `limit` bytes of it; Quake's files are Latin-1
/// at worst, so invalid UTF-8 is shown replaced rather than refused.
pub fn read_text(path: &Path, limit: usize) -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64)
        .read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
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

/// Moves `path` to the Recycle Bin.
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
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
