//! Quake Zero's releases: the list with the release notes, from GitHub
//! (`foressssst/quakezero`), and where a version's files lie (Cloudflare
//! R2, where the official launcher takes them from).
//!
//! The list is kept in the cache, so the Updates page shows it at once and
//! then refreshes it. A release's notes come in Spanish with an English part
//! in the body; recent releases also carry `notas-<lang>.md` files (Russian
//! among them), taken when they exist.

use serde::{Deserialize, Serialize};

use crate::failure::Failure;
use crate::i18n::Lang;

const LIST_URL: &str = "https://api.github.com/repos/foressssst/quakezero/releases?per_page=40";
/// The official launcher's mirrors of GitHub's answers: the newest release
/// (preview included) and the newest stable one; a fallback when GitHub's
/// limit for unauthenticated clients (60 requests an hour) is reached.
const R2: &str = "https://pub-ad23407a3c15497799842a38688c8ab4.r2.dev";
pub const RELEASES_PAGE: &str = "https://github.com/foressssst/quakezero/releases";
/// The Windows build of Quake Zero (4.0 and later; earlier versions were
/// ioquakelive, laid out otherwise).
pub const ZIP_NAME: &str = "quakezero-windows-x64.zip";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

impl Release {
    /// The version: the tag without its `v`.
    pub fn version(&self) -> &str {
        self.tag.strip_prefix('v').unwrap_or(&self.tag)
    }

    /// `2026-12-14` of `2026-12-14T05:44:27Z`.
    pub fn date(&self) -> &str {
        self.published_at.get(..10).unwrap_or(&self.published_at)
    }

    pub fn page(&self) -> String {
        format!("{RELEASES_PAGE}/tag/{}", self.tag)
    }

    /// The notes file in `lang`, when the release has one.
    fn notes_asset(&self, lang: Lang) -> Option<&Asset> {
        let code = match lang {
            Lang::En => "en",
            Lang::Ru => "ru",
        };
        let name = format!("notas-{code}.md");
        self.assets.iter().find(|a| a.name == name)
    }

    /// Whether the notes in `lang` are in a file of their own, not the body.
    pub fn has_notes_file(&self, lang: Lang) -> bool {
        self.notes_asset(lang).is_some()
    }

    /// The notes from the body: its English part when there is one (after
    /// `### English`), else the whole body.
    pub fn body_notes(&self) -> String {
        english_part(&self.body)
    }

    /// Whether this launcher can install the version (it has a Quake Zero
    /// build for Windows: 4.0 and later).
    pub fn installable(&self) -> bool {
        installable(self.version())
    }
}

/// See [`Release::installable`].
pub fn installable(version: &str) -> bool {
    parse_version(version).is_some_and(|v| v.major >= 4)
}

/// The English part of a body written Spanish first.
pub fn english_part(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let start = lines.iter().position(|l| {
        let l = l.trim().trim_start_matches('#').trim();
        l.eq_ignore_ascii_case("english")
    });
    match start {
        Some(at) => lines[at + 1..].join("\n").trim().to_owned(),
        None => body.trim().to_owned(),
    }
}

/// The releases, newest first, drafts left out.
pub fn fetch_list() -> Result<Vec<Release>, Failure> {
    match get_json::<Vec<Release>>(LIST_URL) {
        Ok(list) => Ok(clean(list)),
        Err(github) => {
            log::warn!("releases from GitHub: {github}; trying the mirror");
            let mirror = format!("{R2}/launcher/release-beta.json");
            // GitHub's failure is the one told, the mirror's among the details.
            let mut list = get_json::<Vec<Release>>(&mirror).map_err(|e| Failure {
                details: [github.details.clone(), e.details].concat(),
                ..github
            })?;
            if let Ok(latest) = get_json::<Release>(&format!("{R2}/launcher/release-latest.json"))
                && !list.iter().any(|r| r.tag == latest.tag)
            {
                list.push(latest);
            }
            Ok(clean(list))
        }
    }
}

fn clean(mut list: Vec<Release>) -> Vec<Release> {
    list.retain(|r| !r.draft);
    list.sort_by(|a, b| compare(b.version(), a.version()));
    list
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, Failure> {
    let (status, body) = crate::win::https_get(url, 15_000, 8 << 20)
        .map_err(|e| Failure::http(no_list(), url, &e))?;
    if status != 200 {
        return Err(Failure::status(no_list(), url, status));
    }
    parse_json(url, &body)
}

fn parse_json<T: serde::de::DeserializeOwned>(url: &str, body: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(body).map_err(|e| {
        let cause = crate::tr!(
            "the server's answer could not be read",
            "не удалось прочитать ответ сервера"
        );
        Failure::new(no_list(), cause)
            .hint(crate::tr!(
                "A proxy, a VPN or the sign-in page of a network may have answered instead: check the connection and try again.",
                "Вместо сервера могли ответить прокси, VPN или страница входа в сеть: проверьте подключение и повторите."
            ))
            .detail("url", url)
            .detail("error", e)
    })
}

fn no_list() -> &'static str {
    crate::tr!(
        "The list of versions was not received",
        "Не удалось получить список версий"
    )
}

/// The release's notes in `lang`: its notes file, else the body's English part.
pub fn fetch_notes(release: &Release, lang: Lang) -> Result<String, String> {
    let Some(asset) = release.notes_asset(lang) else {
        return Ok(release.body_notes());
    };
    let (status, body) = crate::win::https_get(&asset.url, 15_000, 1 << 20)?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    Ok(String::from_utf8_lossy(&body).trim().to_owned())
}

/// The cache file of the list.
fn list_cache() -> Option<std::path::PathBuf> {
    Some(
        crate::settings::location()
            .cache_dir()?
            .join("releases.json"),
    )
}

fn notes_cache(tag: &str, lang: Lang) -> Option<std::path::PathBuf> {
    let lang = match lang {
        Lang::En => "en",
        Lang::Ru => "ru",
    };
    let safe: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Some(
        crate::settings::location()
            .cache_dir()?
            .join("notes")
            .join(format!("{safe}.{lang}.md")),
    )
}

pub fn load_cached_list() -> Vec<Release> {
    list_cache()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save_cached_list(list: &[Release]) {
    if let Some(file) = list_cache()
        && let Err(e) = crate::settings::write_json(&file, &list)
    {
        log::warn!("cannot cache the releases: {e}");
    }
}

pub fn load_cached_notes(tag: &str, lang: Lang) -> Option<String> {
    std::fs::read_to_string(notes_cache(tag, lang)?).ok()
}

pub fn save_cached_notes(tag: &str, lang: Lang, text: &str) {
    let Some(file) = notes_cache(tag, lang) else {
        return;
    };
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap())?;
        std::fs::write(&file, text)
    };
    if let Err(e) = write() {
        log::warn!("cannot cache the notes: {e}");
    }
}

/// The address of a version's file manifest and of one of its files.
pub fn files_url(version: &str) -> String {
    format!("{R2}/v{version}/files.txt")
}

/// The Ed25519 signature of [`files_url`]'s list, in hex (`signature.rs`).
pub fn signature_url(version: &str) -> String {
    format!("{}.sig", files_url(version))
}

pub fn file_url(version: &str, name: &str) -> String {
    format!("{R2}/v{version}/{name}")
}

/// A version: `4.0.0` or `4.0.0-preview-3` (a preview comes before its release).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// `u32::MAX` for a release, the preview's number otherwise.
    pub pre: u32,
}

pub fn parse_version(text: &str) -> Option<Version> {
    let text = text.trim().trim_start_matches('v');
    let (main, pre) = match text.split_once('-') {
        Some((main, pre)) => {
            let digits: String = pre.chars().filter(char::is_ascii_digit).collect();
            (main, digits.parse().unwrap_or(0))
        }
        None => (text, u32::MAX),
    };
    let mut parts = main.split('.').map(|p| p.parse::<u32>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    Some(Version {
        major,
        minor,
        patch,
        pre,
    })
}

/// Orders two version texts; unreadable ones come first.
pub fn compare(a: &str, b: &str) -> std::cmp::Ordering {
    parse_version(a).cmp(&parse_version(b))
}

/// The release to offer as an update over `installed`: the newest, preview
/// or not as `experimental` says, when it is newer.
pub fn update_for<'a>(
    list: &'a [Release],
    installed: Option<&str>,
    experimental: bool,
) -> Option<&'a Release> {
    let newest = list
        .iter()
        .filter(|r| r.installable() && (experimental || !r.prerelease))
        .max_by(|a, b| compare(a.version(), b.version()))?;
    match installed {
        Some(v) if compare(newest.version(), v).is_le() => None,
        _ => Some(newest),
    }
}

/// A line of `files.txt`: name, size, SHA-256.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

pub fn parse_files(text: &str) -> Vec<FileEntry> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let name = parts.next()?.to_owned();
            let size = parts.next()?.parse().ok()?;
            let sha256 = parts.next()?.to_ascii_lowercase();
            (sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit()))
                .then_some(FileEntry { name, size, sha256 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, pre: bool) -> Release {
        Release {
            tag: tag.into(),
            name: tag.into(),
            prerelease: pre,
            draft: false,
            published_at: "2026-12-14T05:44:27Z".into(),
            body: String::new(),
            assets: Vec::new(),
        }
    }

    #[test]
    fn orders_versions() {
        assert!(compare("4.0.0-preview-3", "4.0.0-preview-2").is_gt());
        assert!(compare("4.0.0", "4.0.0-preview-3").is_gt());
        assert!(compare("3.1.6-preview-1", "3.1.5").is_gt());
        assert!(compare("3.1.5", "3.1.5-preview-8").is_gt());
        assert!(compare("v4.0.1", "4.0.0").is_gt());
        assert_eq!(parse_version("4.0.0-preview-3").unwrap().pre, 3);
        assert!(parse_version("junk").is_none());
    }

    #[test]
    fn offers_the_right_update() {
        let list = vec![
            release("v4.0.0-preview-3", true),
            release("v4.0.0-preview-2", true),
            release("v3.1.5", false),
        ];
        // Only previews are installable (4.x); a stable 3.x is not.
        assert_eq!(
            update_for(&list, Some("4.0.0-preview-2"), true)
                .unwrap()
                .tag,
            "v4.0.0-preview-3"
        );
        assert!(update_for(&list, Some("4.0.0-preview-3"), true).is_none());
        assert!(update_for(&list, Some("4.0.0-preview-2"), false).is_none());
        assert_eq!(
            update_for(&list, None, true).unwrap().tag,
            "v4.0.0-preview-3"
        );
    }

    #[test]
    fn takes_the_english_part() {
        let body =
            "### Changelog\n\n**Juego**\n\n- Algo.\n\n### English\n\n**Game**\n\n- Something.";
        assert_eq!(english_part(body), "**Game**\n\n- Something.");
        assert_eq!(english_part("- Only one part."), "- Only one part.");
    }

    #[test]
    fn reads_the_manifest() {
        let text = "quakezero-windows-x64.zip 33602251 7dcb23871f27d84f5908fa4d7514795415b665453a4ef615b0773fc3aee9b256\nbroken line\n";
        let files = parse_files(text);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, ZIP_NAME);
        assert_eq!(files[0].size, 33602251);
    }

    #[test]
    fn reads_githubs_answer() {
        let json = r#"[{"tag_name":"v4.0.0-preview-3","name":"4.0.0-preview-3 (experimental)","prerelease":true,"draft":false,"published_at":"2026-12-14T05:44:27Z","body":"x","assets":[{"name":"notas-ru.md","browser_download_url":"https://github.com/a/b","size":1731,"other":1}],"extra":{}}]"#;
        let list: Vec<Release> = serde_json::from_str(json).unwrap();
        assert_eq!(list[0].version(), "4.0.0-preview-3");
        assert_eq!(list[0].date(), "2026-12-14");
        assert_eq!(list[0].notes_asset(Lang::Ru).unwrap().size, 1731);
        assert!(list[0].notes_asset(Lang::En).is_none());
        assert!(list[0].installable());
    }

    #[test]
    fn an_answer_that_is_no_list_is_told_with_what_to_try() {
        let page = b"<html>Sign in to the network</html>";
        let failure = parse_json::<Vec<Release>>(LIST_URL, page).unwrap_err();
        assert!(failure.hint.is_some());
        assert!(failure.report().contains(LIST_URL));
    }

    /// Asks GitHub: `cargo test fetches_the_list -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_the_list() {
        let list = fetch_list().unwrap();
        assert!(!list.is_empty());
        let notes = fetch_notes(&list[0], Lang::Ru).unwrap();
        assert!(!notes.is_empty());
        let files = crate::win::https_get(&files_url(list[0].version()), 15_000, 1 << 16).unwrap();
        assert_eq!(files.0, 200);
    }
}
