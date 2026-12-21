//! Where the settings live and what they hold.
//!
//! `settings.json` in `%APPDATA%\QZ Launcher`, or the portable file
//! `qz_launcher.json` next to the exe when it exists and can be written
//! (even empty). The cache (the release list, so the Updates page shows at
//! once) lies in a `cache` folder beside it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::i18n::LangChoice;
use crate::scheme::Scheme;
use crate::theme::{Look, ThemePref};

/// The settings file that makes a copy portable.
pub const PORTABLE_FILE: &str = "qz_launcher.json";
const FILE_NAME: &str = "settings.json";

#[derive(Debug)]
pub struct Location {
    pub file: Option<PathBuf>,
    pub portable: bool,
}

impl Location {
    pub fn dir(&self) -> Option<&Path> {
        self.file.as_deref().and_then(Path::parent)
    }

    pub fn cache_dir(&self) -> Option<PathBuf> {
        Some(self.dir()?.join("cache"))
    }
}

/// Where the settings are kept, decided once per run.
pub fn location() -> &'static Location {
    static LOCATION: OnceLock<Location> = OnceLock::new();
    LOCATION.get_or_init(|| {
        let portable = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(Path::to_path_buf))
            .map(|d| d.join(PORTABLE_FILE))
            .filter(|f| std::fs::OpenOptions::new().append(true).open(f).is_ok());
        match portable {
            Some(file) => Location {
                file: Some(file),
                portable: true,
            },
            None => Location {
                file: std::env::var_os("APPDATA")
                    .map(|a| PathBuf::from(a).join(crate::APP_NAME).join(FILE_NAME)),
                portable: false,
            },
        }
    })
}

/// The window's place, to open it there again.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// The pages of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    #[default]
    Servers,
    Updates,
    Demos,
    Configs,
}

impl Page {
    pub const ALL: [Page; 4] = [Page::Servers, Page::Updates, Page::Demos, Page::Configs];
}

/// The categories of the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsPage {
    #[default]
    Interface,
    Game,
    Updates,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 3] = [
        SettingsPage::Interface,
        SettingsPage::Game,
        SettingsPage::Updates,
    ];
}

/// The client used by Play and by the server list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameClient {
    #[default]
    QuakeZero,
    QuakeLive,
}

impl GameClient {
    pub fn name(self) -> &'static str {
        match self {
            Self::QuakeZero => "Quake Zero",
            Self::QuakeLive => "Quake Live (Steam)",
        }
    }
}

/// Which renderer Quake Zero starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Vulkan,
    OpenGl,
}

/// Which servers the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerTab {
    #[default]
    All,
    Favorites,
    /// The player's own servers (`my_servers.rs`).
    Mine,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// `system`, `light` or `dark`.
    pub theme: String,
    /// The colour themes of the light and the dark mode (`Scheme::name`).
    pub light_theme: String,
    pub dark_theme: String,
    pub language: String,
    /// The interface font size in points (`theme::FONT_SIZES`).
    pub font_size: u32,
    /// The game's folder (with `bin` and `baseqz`); empty until found or chosen.
    pub game_dir: String,
    pub game_client: GameClient,
    pub renderer: Renderer,
    /// Offer preview releases ("experimental") as updates.
    pub experimental: bool,
    /// Favourite servers, `ip:port`.
    pub favorites: Vec<String>,
    /// The official launcher's favourites were taken (once, at the first start).
    pub favorites_imported: bool,
    /// Extra command line for the game.
    pub game_args: String,
    /// Demos play in a window (`+set r_fullscreen 0`).
    pub demo_window: bool,
    /// The renderer demos play with; `None`: the game's.
    pub demo_renderer: Option<Renderer>,
    /// Extra command line for demos, after the game's.
    pub demo_args: String,
    pub page: Page,
    /// The category the Settings window shows.
    pub settings_page: SettingsPage,
    /// Ask Steam for all the servers at start; off, only the favourites
    /// are asked until a refresh.
    pub scan_at_start: bool,
    /// All servers, the favourites or the player's own.
    pub server_tab: ServerTab,
    /// The server list's sort column, and whether it is reversed.
    pub sort: crate::servers::SortKey,
    pub sort_reverse: bool,
    /// The Configs page shows the configs the game writes (qzconfig.cfg…).
    pub game_configs_open: bool,
    pub hide_empty: bool,
    pub hide_full: bool,
    pub hide_password: bool,
    pub max_ping: Option<u32>,
    /// The modes of the server filter, by short name; empty shows all.
    pub modes: Vec<String>,
    /// The countries of the server filter, by ISO code; empty shows all.
    pub countries: Vec<String>,
    /// The RCON console in the card of an own server is unfolded.
    pub mini_console: bool,
    /// Show the server card beside the large RCON console.
    pub console_server_card: bool,
    /// The consoles hide the server's echo of each command.
    pub console_hide_echo: bool,
    /// The consoles take off the `print "…"` around the server's lines.
    pub console_clean: bool,
    /// Local time beside each line in the large RCON console.
    pub console_timestamps: bool,
    pub window: Option<Placement>,
    /// Check for a newer launcher at start, once a day (`self_update.rs`);
    /// off until the installer's task or Settings turn it on.
    pub check_updates: bool,
    /// Unix seconds of the last check that got an answer.
    pub last_update_check: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            light_theme: Scheme::QuakeLight.name().into(),
            dark_theme: Scheme::Quake.name().into(),
            language: "system".into(),
            font_size: crate::theme::DEFAULT_FONT,
            game_dir: String::new(),
            game_client: GameClient::default(),
            renderer: Renderer::Vulkan,
            experimental: false,
            favorites: Vec::new(),
            favorites_imported: false,
            game_args: String::new(),
            demo_window: false,
            demo_renderer: None,
            demo_args: String::new(),
            page: Page::Servers,
            settings_page: SettingsPage::Interface,
            scan_at_start: true,
            server_tab: ServerTab::All,
            sort: crate::servers::SortKey::Players,
            sort_reverse: false,
            game_configs_open: false,
            hide_empty: false,
            hide_full: false,
            hide_password: false,
            max_ping: None,
            modes: Vec::new(),
            countries: Vec::new(),
            mini_console: true,
            console_server_card: true,
            console_hide_echo: true,
            console_clean: true,
            console_timestamps: true,
            window: None,
            check_updates: false,
            last_update_check: 0,
        }
    }
}

impl Prefs {
    /// Search only lives in the current window.
    pub fn set_server_filters(&mut self, filter: &crate::servers::Filter) {
        self.modes = filter.modes.iter().map(|m| m.short().to_owned()).collect();
        self.countries = filter
            .countries
            .iter()
            .map(|c| c.code().to_owned())
            .collect();
        self.hide_empty = filter.hide_empty;
        self.hide_full = filter.hide_full;
        self.hide_password = filter.hide_password;
        self.max_ping = filter.max_ping;
    }

    /// The settings file; the defaults when there is none or it is broken.
    pub fn load() -> Self {
        let Some(file) = location().file.as_ref() else {
            return Self::default();
        };
        let Ok(bytes) = std::fs::read(file) else {
            return Self::default();
        };
        Self::parse(&String::from_utf8_lossy(&bytes)).unwrap_or_else(|| {
            // Kept for the user to mend, as the next save replaces it; a
            // copy, as the portable file must stay where it is.
            log::error!("{} is not JSON", file.display());
            let _ = std::fs::copy(file, file.with_extension("json.broken"));
            Self::default()
        })
    }

    /// The settings in `text` (none in an empty one, as the portable archive
    /// has it). A field that cannot be read, such as a choice a later
    /// version has, takes its default and leaves the others alone; `None`
    /// when it is not JSON at all.
    fn parse(text: &str) -> Option<Self> {
        // Notepad of old puts a byte order mark before it.
        let text = text.trim_start_matches('\u{feff}');
        if text.trim().is_empty() {
            return Some(Self::default());
        }
        if let Ok(prefs) = serde_json::from_str(text) {
            return Some(prefs);
        }
        let fields: serde_json::Map<String, serde_json::Value> = serde_json::from_str(text).ok()?;
        let readable = fields
            .into_iter()
            .filter(|(name, value)| {
                let alone = serde_json::Map::from_iter([(name.clone(), value.clone())]);
                let good = serde_json::from_value::<Self>(alone.into()).is_ok();
                if !good {
                    log::warn!("settings: {name} is not understood: {value}");
                }
                good
            })
            .collect::<serde_json::Map<_, _>>();
        serde_json::from_value(readable.into()).ok()
    }

    pub fn save(&self) {
        let Some(file) = location().file.as_ref() else {
            return;
        };
        if let Err(e) = write_json(file, self) {
            log::error!("cannot save {}: {e}", file.display());
        }
    }

    pub fn theme(&self) -> ThemePref {
        ThemePref::from_name(&self.theme)
    }

    pub fn look(&self) -> Look {
        Look {
            pref: self.theme(),
            light: Scheme::from_name(&self.light_theme, false),
            dark: Scheme::from_name(&self.dark_theme, true),
        }
    }

    pub fn lang(&self) -> LangChoice {
        LangChoice::from_name(&self.language)
    }

    /// How the game starts: for a demo with its own options, else as set
    /// for the game.
    pub fn launch(&self, demo: bool) -> Launch {
        let mut launch = Launch {
            renderer: self.renderer,
            extra: self.game_args.trim().to_owned(),
            keep_configs: false,
        };
        if !demo {
            return launch;
        }
        let mut own = String::new();
        if self.demo_window {
            own.push_str("+set r_fullscreen 0");
        }
        let args = self.demo_args.trim();
        if !args.is_empty() {
            if !own.is_empty() {
                own.push(' ');
            }
            own.push_str(args);
        }
        let renderer = self.demo_renderer.unwrap_or(self.renderer);
        // The game saves what `+set` changes, and a renderer of its own
        // changes the video settings too: the player's game would start
        // with the demo's settings unless its configs are put back.
        launch.keep_configs = !own.is_empty() || renderer != self.renderer;
        launch.renderer = renderer;
        if !own.is_empty() {
            if !launch.extra.is_empty() {
                launch.extra.push(' ');
            }
            launch.extra.push_str(&own);
        }
        launch
    }
}

/// What the game is started with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub renderer: Renderer,
    /// The command line before the launcher's own arguments.
    pub extra: String,
    /// The configs the game writes are put back when it quits.
    pub keep_configs: bool,
}

/// Writes `value` as JSON through a temporary file, so a crash leaves the
/// old file whole.
pub fn write_json(file: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value).map_err(std::io::Error::other)?;
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"dark","page":"demos"}"#).unwrap();
        assert_eq!(prefs.theme, "dark");
        assert_eq!(prefs.page, Page::Demos);
        assert_eq!(prefs.game_client, GameClient::QuakeZero);
        assert!(prefs.console_timestamps);
        assert!(prefs.console_server_card);
        assert_eq!(prefs.max_ping, None);
        assert_eq!(prefs.renderer, Renderer::Vulkan);
        assert!(prefs.favorites.is_empty());
    }

    #[test]
    fn a_bad_field_does_not_cost_the_others() {
        let text = r#"{"sort":"by_a_later_version","font_size":"big","favorites":["1.2.3.4:27960"],"theme":"dark"}"#;
        let prefs = Prefs::parse(text).unwrap();
        assert_eq!(prefs.favorites, ["1.2.3.4:27960"]);
        assert_eq!(prefs.theme, "dark");
        assert_eq!(prefs.sort, Prefs::default().sort);
        assert_eq!(prefs.font_size, Prefs::default().font_size);
        assert_eq!(Prefs::parse("").unwrap(), Prefs::default());
        assert_eq!(
            Prefs::parse("\u{feff}{\"theme\":\"dark\"}").unwrap().theme,
            "dark"
        );
        assert!(Prefs::parse("{ not json").is_none());
    }

    #[test]
    fn resetting_server_filters_preserves_the_tab_sort_and_favorites() {
        use crate::servers::{Filter, Mode, SortKey};
        let mut prefs = Prefs {
            server_tab: ServerTab::Favorites,
            sort: SortKey::Ping,
            sort_reverse: true,
            favorites: vec!["1.2.3.4:27960".into()],
            ..Prefs::default()
        };
        let before = prefs.clone();
        prefs.set_server_filters(&Filter {
            search: "bloodrun".into(),
            modes: vec![Mode::Duel],
            countries: vec![crate::geo::Country::parse("RU").unwrap()],
            hide_empty: true,
            hide_full: true,
            hide_password: true,
            max_ping: Some(80),
        });
        assert_eq!(prefs.max_ping, Some(80));
        assert!(!prefs.modes.is_empty() && !prefs.countries.is_empty());
        assert!(prefs.hide_empty && prefs.hide_full && prefs.hide_password);
        prefs.set_server_filters(&Filter::default());
        assert_eq!(prefs, before);
    }

    #[test]
    fn round_trips() {
        let prefs = Prefs {
            favorites: vec!["1.2.3.4:27960".into()],
            game_client: GameClient::QuakeLive,
            console_timestamps: false,
            console_server_card: false,
            max_ping: Some(80),
            renderer: Renderer::OpenGl,
            ..Prefs::default()
        };
        let text = serde_json::to_string(&prefs).unwrap();
        assert_eq!(serde_json::from_str::<Prefs>(&text).unwrap(), prefs);
    }

    #[test]
    fn demos_start_with_their_own_options() {
        let mut prefs = Prefs {
            game_args: " +set cl_maxpackets 125 ".into(),
            ..Prefs::default()
        };
        let game = Launch {
            renderer: Renderer::Vulkan,
            extra: "+set cl_maxpackets 125".into(),
            keep_configs: false,
        };
        assert_eq!(prefs.launch(true), game);
        prefs.demo_window = true;
        prefs.demo_args = "+exec demo.cfg".into();
        prefs.demo_renderer = Some(Renderer::OpenGl);
        assert_eq!(prefs.launch(false), game);
        assert_eq!(
            prefs.launch(true),
            Launch {
                renderer: Renderer::OpenGl,
                extra: "+set cl_maxpackets 125 +set r_fullscreen 0 +exec demo.cfg".into(),
                keep_configs: true,
            }
        );
        // The game's own renderer chosen again changes nothing.
        prefs.demo_window = false;
        prefs.demo_args.clear();
        prefs.demo_renderer = Some(Renderer::Vulkan);
        assert_eq!(prefs.launch(true), game);
    }
}
