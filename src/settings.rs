//! Where the settings live and what they hold.
//!
//! `settings.json` in `%APPDATA%\QZ Launcher`, or the portable file
//! `qz_launcher.json` next to the exe when it exists and can be written
//! (even empty). The cache (the release list, so the Updates page shows at
//! once) lies in a `cache` folder beside it.

use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::i18n::LangChoice;
use crate::qlstats::{ChangeSpan, ChartSpan, RatedMode, RatingInterval, RatingList};
use crate::scheme::Scheme;
use crate::servers::SortKey;
use crate::theme::{Look, ThemePref};

/// The settings file that makes a copy portable.
pub const PORTABLE_FILE: &str = "qz_launcher.json";

pub const DEFAULT_CONSOLE_FONT: &str = "Consolas";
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
    Matches,
}

impl Page {
    /// In the order of the navigation and of the keys `Ctrl+1`…
    pub const ALL: [Page; 5] = [
        Page::Servers,
        Page::Updates,
        Page::Demos,
        Page::Configs,
        Page::Matches,
    ];
}

/// The categories of the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsPage {
    #[default]
    Interface,
    Notifications,
    Game,
    Rating,
    Updates,
}

impl SettingsPage {
    pub const ALL: [SettingsPage; 5] = [
        SettingsPage::Interface,
        SettingsPage::Notifications,
        SettingsPage::Game,
        SettingsPage::Rating,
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
    Watched,
    /// The servers played on from here, the last one first.
    Recent,
    /// Index in the saved folder list, in creation order.
    Folder(usize),
}

/// How many servers [`Prefs::recent_servers`] keeps.
const RECENT: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchRule {
    EachJoin,
    AtLeast(std::num::NonZeroU8),
    /// Only those of `Prefs::friends`; the other rules tell of them too.
    Friends,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerWatch {
    pub query_port: u16,
    pub rule: WatchRule,
}

/// Seconds between completed queries. Only these presets can be loaded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WatchInterval {
    #[default]
    #[serde(rename = "15s")]
    Seconds15 = 15,
    #[serde(rename = "30s")]
    Seconds30 = 30,
    #[serde(rename = "1m")]
    Minute = 60,
    #[serde(rename = "2m")]
    Minutes2 = 120,
    #[serde(rename = "5m")]
    Minutes5 = 300,
    #[serde(rename = "10m")]
    Minutes10 = 600,
}

impl WatchInterval {
    pub const ALL: [Self; 6] = [
        Self::Seconds15,
        Self::Seconds30,
        Self::Minute,
        Self::Minutes2,
        Self::Minutes5,
        Self::Minutes10,
    ];

    pub fn duration(self) -> std::time::Duration {
        std::time::Duration::from_secs(self as u64)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Seconds15 => tr!("15 seconds", "15 секунд"),
            Self::Seconds30 => tr!("30 seconds", "30 секунд"),
            Self::Minute => tr!("1 minute", "1 минута"),
            Self::Minutes2 => tr!("2 minutes", "2 минуты"),
            Self::Minutes5 => tr!("5 minutes", "5 минут"),
            Self::Minutes10 => tr!("10 minutes", "10 минут"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderOrder {
    /// Old settings stored addresses in a set and sorted the table globally.
    Inherit,
    #[default]
    Manual,
    Column(SortKey, bool),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ServerFolder {
    pub name: String,
    /// In manual order even while a column sort is active.
    pub servers: Vec<SocketAddrV4>,
    #[serde(default = "ServerFolder::legacy_order")]
    pub order: FolderOrder,
}

impl ServerFolder {
    fn legacy_order() -> FolderOrder {
        FolderOrder::Inherit
    }

    pub fn add(&mut self, addr: SocketAddrV4) -> bool {
        if self.servers.contains(&addr) {
            return false;
        }
        self.servers.push(addr);
        true
    }

    pub fn toggle(&mut self, addr: SocketAddrV4) -> bool {
        if let Some(ix) = self.servers.iter().position(|&a| a == addr) {
            self.servers.remove(ix);
            false
        } else {
            self.servers.push(addr);
            true
        }
    }

    /// Moves a server within the manual order, preserving slots hidden by
    /// search. Refused under a column sort: it would replace the order
    /// arranged by hand with the sorted one.
    pub fn move_server(
        &mut self,
        mut visible: Vec<SocketAddrV4>,
        from: SocketAddrV4,
        to: SocketAddrV4,
    ) -> bool {
        if self.order != FolderOrder::Manual {
            return false;
        }
        let (Some(a), Some(b)) = (
            visible.iter().position(|&addr| addr == from),
            visible.iter().position(|&addr| addr == to),
        ) else {
            return false;
        };
        if a == b {
            return false;
        }
        let shown: BTreeSet<_> = visible.iter().copied().collect();
        if shown.len() != visible.len()
            || self
                .servers
                .iter()
                .filter(|addr| shown.contains(addr))
                .count()
                != visible.len()
        {
            return false;
        }
        visible.remove(a);
        visible.insert(b, from);
        for (slot, addr) in self
            .servers
            .iter_mut()
            .filter(|addr| shown.contains(addr))
            .zip(visible)
        {
            *slot = addr;
        }
        true
    }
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
    /// Monospaced family for the mini and full RCON consoles.
    pub console_font: String,
    /// Zero on reading older files, converted to their original size in parse.
    #[serde(default)]
    pub console_font_size: u32,
    /// The game's folder (with `bin` and `baseqz`); empty until found or chosen.
    pub game_dir: String,
    pub game_client: GameClient,
    pub renderer: Renderer,
    /// Ask for the game's releases at start; off, only once the Updates page
    /// is opened, or for a game still to be installed.
    pub check_game_updates: bool,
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
    /// The close button leaves the launcher in the tray (`tray.rs`).
    pub close_to_tray: bool,
    /// No button on the taskbar, only the icon in the tray.
    pub tray_only: bool,
    pub page: Page,
    /// The category the Settings window shows.
    pub settings_page: SettingsPage,
    /// Ask Steam for all the servers at start; off, only saved servers
    /// are asked until a refresh.
    pub scan_at_start: bool,
    pub watch_sound: crate::alert_sound::Sound,
    pub watch_voice: crate::alert_sound::Voice,
    /// Of the announcer, in percent; the Windows sound follows Windows.
    pub watch_volume: u8,
    pub watch_interval: WatchInterval,
    /// Nicknames without colours (`friends.rs`).
    pub friends: Vec<String>,
    /// The active server list, including a custom folder.
    pub server_tab: ServerTab,
    pub server_folders: Vec<ServerFolder>,
    pub server_folders_open: bool,
    pub server_watches: BTreeMap<SocketAddrV4, ServerWatch>,
    /// The servers connected to from the launcher, the last one first.
    pub recent_servers: Vec<SocketAddrV4>,
    /// The tabs of the own and of the recent servers are shown. Hidden, their
    /// servers are kept all the same.
    pub show_my_servers: bool,
    pub show_recent_servers: bool,
    /// The server list's sort column, and whether it is reversed.
    pub sort: crate::servers::SortKey,
    pub sort_reverse: bool,
    /// The Configs page shows the configs the game writes (qzconfig.cfg…).
    pub game_configs_open: bool,
    /// The program configs open in (`editor.rs`); empty: the first one found.
    pub editor: PathBuf,
    /// Programs taken off the menu of editors.
    pub hidden_editors: Vec<PathBuf>,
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
    /// Only commands explicitly saved by the user, shared by all RCON consoles.
    pub favorite_commands: Vec<String>,
    pub window: Option<Placement>,
    /// Check for a newer launcher at start, once a day (`self_update.rs`);
    /// off until the installer's task or Settings turn it on.
    pub check_updates: bool,
    /// Unix seconds of the last check that got an answer.
    pub last_update_check: u64,
    /// Show the player's rating on qlstats.net (`rating.rs`), which sends
    /// the SteamID there; off until the user turns it on.
    pub elo: bool,
    /// The SteamID64 chosen or typed in; empty: the account of Steam.
    pub elo_account: String,
    /// The mode on the card; `None`: the one played most.
    pub elo_mode: Option<RatedMode>,
    pub elo_list: RatingList,
    pub elo_interval: RatingInterval,
    /// Keep the changes of the rating and show them.
    pub elo_history: bool,
    pub elo_change: ChangeSpan,
    /// Chosen over the chart itself.
    pub elo_chart: ChartSpan,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            light_theme: Scheme::QuakeLight.name().into(),
            dark_theme: Scheme::Quake.name().into(),
            language: "system".into(),
            font_size: crate::theme::DEFAULT_FONT,
            console_font: DEFAULT_CONSOLE_FONT.into(),
            console_font_size: crate::theme::DEFAULT_CONSOLE_SIZE,
            game_dir: String::new(),
            game_client: GameClient::default(),
            renderer: Renderer::Vulkan,
            check_game_updates: true,
            experimental: false,
            favorites: Vec::new(),
            favorites_imported: false,
            game_args: String::new(),
            demo_window: false,
            demo_renderer: None,
            demo_args: String::new(),
            close_to_tray: false,
            tray_only: false,
            page: Page::Servers,
            settings_page: SettingsPage::Interface,
            scan_at_start: true,
            watch_sound: Default::default(),
            watch_voice: Default::default(),
            watch_volume: crate::alert_sound::FULL_VOLUME,
            watch_interval: WatchInterval::default(),
            friends: Vec::new(),
            server_tab: ServerTab::All,
            server_folders: Vec::new(),
            server_folders_open: false,
            server_watches: BTreeMap::new(),
            recent_servers: Vec::new(),
            show_my_servers: true,
            show_recent_servers: true,
            sort: crate::servers::SortKey::Players,
            sort_reverse: false,
            game_configs_open: false,
            editor: PathBuf::new(),
            hidden_editors: Vec::new(),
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
            favorite_commands: Vec::new(),
            window: None,
            check_updates: false,
            last_update_check: 0,
            elo: false,
            elo_account: String::new(),
            elo_mode: None,
            elo_list: RatingList::default(),
            elo_interval: RatingInterval::default(),
            elo_history: true,
            elo_change: ChangeSpan::default(),
            elo_chart: ChartSpan::default(),
        }
    }
}

impl Prefs {
    pub fn active_server_tab(&self) -> ServerTab {
        match self.server_tab {
            ServerTab::Watched if self.server_watches.is_empty() => ServerTab::All,
            ServerTab::Recent if !self.has_recent_tab() => ServerTab::All,
            ServerTab::Mine if !self.show_my_servers => ServerTab::All,
            ServerTab::Folder(i) if i >= self.server_folders.len() => ServerTab::All,
            tab => tab,
        }
    }

    /// The column the list is sorted by; `None` when it has an order of its
    /// own: a folder's manual one, or that of the recent servers.
    pub fn server_sort(&self) -> Option<(SortKey, bool)> {
        match self.active_server_tab() {
            ServerTab::Recent => return None,
            ServerTab::Folder(i) => match self.server_folders[i].order {
                FolderOrder::Manual => return None,
                FolderOrder::Column(key, reverse) => return Some((key, reverse)),
                FolderOrder::Inherit => {}
            },
            _ => {}
        }
        Some((self.sort, self.sort_reverse))
    }

    /// Whether the start asks for the game's releases, with `page` open.
    pub fn asks_releases_at_start(&self, page: Page) -> bool {
        self.check_game_updates || page == Page::Updates
    }

    pub fn has_recent_tab(&self) -> bool {
        self.show_recent_servers && !self.recent_servers.is_empty()
    }

    /// Puts `addr` first among the recent servers.
    pub fn note_recent(&mut self, addr: SocketAddrV4) {
        self.recent_servers.retain(|&a| a != addr);
        self.recent_servers.insert(0, addr);
        self.recent_servers.truncate(RECENT);
    }

    /// Takes `addr` off the recent servers; all of them without it. The tab
    /// left empty is left for good: it would come back by itself with the
    /// next server played on.
    pub fn forget_recent(&mut self, addr: Option<SocketAddrV4>) {
        self.recent_servers
            .retain(|&a| addr.is_some_and(|addr| a != addr));
        if self.recent_servers.is_empty() && self.server_tab == ServerTab::Recent {
            self.server_tab = ServerTab::All;
        }
    }

    /// Nothing on the recent servers, whose order is that of the visits.
    pub fn sort_servers_by(&mut self, key: SortKey) {
        if self.active_server_tab() == ServerTab::Recent {
            return;
        }
        let reverse = self.server_sort() == Some((key, false));
        if let ServerTab::Folder(i) = self.active_server_tab() {
            self.server_folders[i].order = FolderOrder::Column(key, reverse);
        } else {
            (self.sort, self.sort_reverse) = (key, reverse);
        }
    }

    pub fn folder_servers(&self) -> impl Iterator<Item = SocketAddrV4> + '_ {
        self.server_folders
            .iter()
            .flat_map(|f| f.servers.iter().copied())
    }

    pub fn name_server_folder(
        &mut self,
        index: Option<usize>,
        name: &str,
    ) -> Result<usize, &'static str> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err(tr!(
                "Enter a name of 1–40 characters.",
                "Введите название от 1 до 40 символов."
            ));
        }
        let key = name.to_lowercase();
        if self
            .server_folders
            .iter()
            .enumerate()
            .any(|(i, f)| Some(i) != index && f.name.to_lowercase() == key)
        {
            return Err(tr!(
                "This folder already exists.",
                "Папка с таким названием уже есть."
            ));
        }
        let i = match index {
            Some(i) => i,
            None => {
                // Older settings may still mark an empty list as expanded.
                if self.server_folders.is_empty() {
                    self.server_folders_open = false;
                }
                self.server_folders.push(ServerFolder::default());
                self.server_folders.len() - 1
            }
        };
        self.server_folders[i].name = name.to_owned();
        Ok(i)
    }

    pub fn delete_server_folder(&mut self, index: usize) {
        self.server_folders.remove(index);
        if let ServerTab::Folder(i) = self.server_tab {
            self.server_tab = match i.cmp(&index) {
                std::cmp::Ordering::Equal => ServerTab::All,
                std::cmp::Ordering::Greater => ServerTab::Folder(i - 1),
                std::cmp::Ordering::Less => self.server_tab,
            };
        }
    }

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

    pub fn add_favorite_command(&mut self, line: &str) {
        let line = line.trim();
        if !line.is_empty()
            && !line.contains(['\n', '\r', '\0'])
            && !self.favorite_commands.iter().any(|cmd| cmd == line)
        {
            self.favorite_commands.push(line.to_owned());
        }
    }

    /// The settings in `text` (none in an empty one, as the portable archive
    /// has it). A field that cannot be read, such as a choice a later
    /// version has, takes its default and leaves the others alone; `None`
    /// when it is not JSON at all.
    fn parse(text: &str) -> Option<Self> {
        use crate::theme::{CONSOLE_FONT_SIZES, FONT_SIZES};
        let mut prefs = Self::parse_fields(text)?;
        for folder in &mut prefs.server_folders {
            let mut seen = BTreeSet::new();
            folder.servers.retain(|addr| seen.insert(*addr));
        }
        for line in std::mem::take(&mut prefs.favorite_commands) {
            prefs.add_favorite_command(&line);
        }
        if prefs.console_font_size == 0 {
            // Before the separate slider the console followed the UI at -1.
            prefs.console_font_size = prefs
                .font_size
                .clamp(*FONT_SIZES.start(), *FONT_SIZES.end())
                - 1;
        }
        prefs.console_font_size = prefs
            .console_font_size
            .clamp(*CONSOLE_FONT_SIZES.start(), *CONSOLE_FONT_SIZES.end());
        let volumes = crate::alert_sound::VOLUMES;
        prefs.watch_volume = prefs.watch_volume.clamp(*volumes.start(), *volumes.end());
        Some(prefs)
    }

    /// Takes out of the folders and the watches only what cannot be read, so
    /// that one bad entry does not cost the user the whole list.
    fn keep_readable_entries(name: &str, value: &mut serde_json::Value) {
        use serde_json::Value;
        fn reads<T: serde::de::DeserializeOwned>(value: &Value) -> bool {
            let good = serde_json::from_value::<T>(value.clone()).is_ok();
            if !good {
                log::warn!("settings: an entry is not understood: {value}");
            }
            good
        }
        match (name, value) {
            ("server_folders", Value::Array(folders)) => {
                for folder in folders.iter_mut().filter_map(Value::as_object_mut) {
                    if let Some(Value::Array(servers)) = folder.get_mut("servers") {
                        servers.retain(reads::<SocketAddrV4>);
                    }
                    if folder
                        .get("order")
                        .is_some_and(|o| !reads::<FolderOrder>(o))
                    {
                        folder.remove("order");
                    }
                }
                folders.retain(reads::<ServerFolder>);
            }
            ("recent_servers", Value::Array(servers)) => {
                servers.retain(reads::<SocketAddrV4>);
            }
            ("server_watches", Value::Object(watches)) => {
                watches.retain(|addr, watch| {
                    addr.parse::<SocketAddrV4>().is_ok() && reads::<ServerWatch>(watch)
                });
            }
            _ => {}
        }
    }

    fn parse_fields(text: &str) -> Option<Self> {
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
            .map(|(name, mut value)| {
                Self::keep_readable_entries(&name, &mut value);
                (name, value)
            })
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
    fn favorite_commands_are_single_lines_in_saved_order() {
        let mut prefs = Prefs::parse("{}").unwrap();
        assert!(prefs.favorite_commands.is_empty());
        for line in [" ", " status ", "say Привет", "status", "!info 3", "a\nb"] {
            prefs.add_favorite_command(line);
        }
        assert_eq!(prefs.favorite_commands, ["status", "say Привет", "!info 3"]);
        prefs.favorite_commands.retain(|line| line != "status");
        let saved = serde_json::to_string(&prefs).unwrap();
        assert_eq!(
            Prefs::parse(&saved).unwrap().favorite_commands,
            ["say Привет", "!info 3"]
        );
    }

    #[test]
    fn console_size_keeps_legacy_scale_then_round_trips_independently() {
        let mut prefs = Prefs::parse(r#"{"font_size":16}"#).unwrap();
        assert_eq!(prefs.console_font_size, 15);
        prefs.font_size = 13;
        let saved = serde_json::to_string(&prefs).unwrap();
        assert_eq!(Prefs::parse(&saved).unwrap().console_font_size, 15);
        for (size, expected) in [(1, 12), (18, 18), (99, 20)] {
            let json = format!(r#"{{"console_font_size":{size}}}"#);
            assert_eq!(Prefs::parse(&json).unwrap().console_font_size, expected);
        }
        assert_eq!(
            Prefs::parse("{}").unwrap().console_font_size,
            crate::theme::DEFAULT_CONSOLE_SIZE
        );
    }

    #[test]
    fn missing_fields_take_defaults() {
        let prefs: Prefs = serde_json::from_str(r#"{"theme":"dark","page":"demos"}"#).unwrap();
        assert_eq!(prefs.theme, "dark");
        assert_eq!(prefs.page, Page::Demos);
        assert_eq!(prefs.game_client, GameClient::QuakeZero);
        assert!(prefs.console_timestamps);
        assert_eq!(prefs.console_font, DEFAULT_CONSOLE_FONT);
        assert!(prefs.console_server_card);
        assert_eq!(prefs.max_ping, None);
        assert_eq!(prefs.renderer, Renderer::Vulkan);
        assert!(prefs.favorites.is_empty());
        assert!(prefs.server_folders.is_empty());
        assert!(!prefs.server_folders_open);
    }

    #[test]
    fn one_unreadable_entry_does_not_cost_the_other_folders_and_watches() {
        let prefs = Prefs::parse(
            r#"{
            "server_folders":[
                {"name":"a","servers":["127.0.0.1:1","nowhere"],"order":"manual"},
                {"name":"b","servers":["127.0.0.1:2"],"order":"by_moon"},
                {"servers":[]},
                {"name":"c","servers":[],"order":{"column":["ping",true]}}
            ],
            "server_watches":{
                "127.0.0.1:1":{"query_port":1,"rule":"each_join"},
                "127.0.0.1:2":{"query_port":2,"rule":"full_moon"},
                "nowhere":{"query_port":3,"rule":"each_join"}
            }
        }"#,
        )
        .unwrap();
        let folders: Vec<_> = prefs
            .server_folders
            .iter()
            .map(|f| (f.name.as_str(), f.servers.len(), f.order))
            .collect();
        assert_eq!(
            folders,
            [
                ("a", 1, FolderOrder::Manual),
                ("b", 1, FolderOrder::Inherit),
                ("c", 0, FolderOrder::Column(SortKey::Ping, true)),
            ]
        );
        let watched: Vec<_> = prefs.server_watches.keys().map(|a| a.port()).collect();
        assert_eq!(watched, [1]);
    }

    #[test]
    fn folder_order_uses_displayed_rows_and_keeps_hidden_slots() {
        let [a, b, c, d] =
            [1, 2, 3, 4].map(|port| SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port));
        let mut folder = ServerFolder::default();
        for addr in [a, b, c, d] {
            assert!(folder.add(addr));
        }
        folder.order = FolderOrder::Column(SortKey::Ping, false);
        assert!(!folder.move_server(vec![d, a, c], d, c));
        assert_eq!(folder.servers, [a, b, c, d]);
        assert_eq!(folder.order, FolderOrder::Column(SortKey::Ping, false));
        folder.order = FolderOrder::Manual;
        assert!(folder.move_server(vec![a, c, d], d, a));
        assert_eq!(folder.servers, [d, b, a, c]);
        assert!(folder.move_server(vec![d, a, c], d, a));
        assert_eq!(folder.servers, [a, b, d, c]);
        assert!(!folder.move_server(vec![d, c], a, c));
        assert!(!folder.move_server(vec![a, c], c, c));
        assert!(!folder.toggle(c));
        assert!(!folder.move_server(vec![a, c], a, c));
        assert_eq!(folder.servers, [a, b, d]);
    }

    #[test]
    fn legacy_folders_keep_global_sort_until_set_to_manual_then_persist_independently() {
        let mut prefs = Prefs::parse(
            r#"{
            "sort":"ping","sort_reverse":true,
            "server_folders":[{"name":"old","servers":["127.0.0.1:1","127.0.0.1:2","127.0.0.1:1"]}]
        }"#,
        )
        .unwrap();
        prefs.server_tab = ServerTab::Folder(0);
        assert_eq!(prefs.server_sort(), Some((SortKey::Ping, true)));
        let addresses = prefs.server_folders[0].servers.clone();
        assert_eq!(addresses.len(), 2);
        let (a, b) = (addresses[0], addresses[1]);
        let other = prefs.name_server_folder(None, "new").unwrap();
        prefs.server_folders[other].servers = addresses.clone();
        assert!(!prefs.server_folders[0].move_server(addresses.clone(), a, b));
        prefs.server_folders[0].order = FolderOrder::Manual;
        assert!(prefs.server_folders[0].move_server(addresses, a, b));
        let mut prefs = Prefs::parse(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(prefs.server_sort(), None);
        prefs.sort_servers_by(SortKey::Name);
        assert_eq!(prefs.server_sort(), Some((SortKey::Name, false)));
        prefs.sort_servers_by(SortKey::Name);
        assert_eq!(prefs.server_sort(), Some((SortKey::Name, true)));
        assert_eq!(prefs.server_folders[0].servers, [b, a]);
        prefs.server_tab = ServerTab::Folder(other);
        assert_eq!(prefs.server_sort(), None);
        assert_eq!(prefs.server_folders[other].servers, [a, b]);
        prefs.server_tab = ServerTab::All;
        assert_eq!(prefs.server_sort(), Some((SortKey::Ping, true)));
    }

    #[test]
    fn server_folders_share_addresses_but_keep_membership_independent() {
        let addr = "127.0.0.1:27960".parse().unwrap();
        let mut prefs = Prefs::default();
        prefs.favorites.push("127.0.0.1:27960".into());
        let a = prefs.name_server_folder(None, "  Дуэли ").unwrap();
        let b = prefs.name_server_folder(None, "Friends").unwrap();
        assert_eq!(prefs.server_folders[a].name, "Дуэли");
        assert!(prefs.server_folders[a].toggle(addr));
        assert!(prefs.server_folders[b].toggle(addr));
        assert!(!prefs.server_folders[b].add(addr));
        assert!(!prefs.server_folders[a].toggle(addr));
        assert_eq!(prefs.folder_servers().collect::<Vec<_>>(), [addr]);
        prefs.name_server_folder(Some(b), "Друзья").unwrap();
        prefs.server_tab = ServerTab::Folder(b);
        prefs.server_folders_open = true;
        let mut restored = Prefs::parse(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(restored, prefs);
        restored.delete_server_folder(a);
        assert_eq!(restored.active_server_tab(), ServerTab::Folder(0));
        assert_eq!(restored.server_folders[0].name, "Друзья");
        assert!(restored.server_folders[0].servers.contains(&addr));
        restored.delete_server_folder(0);
        assert_eq!(restored.server_tab, ServerTab::All);
        assert_eq!(restored.favorites, prefs.favorites);
    }

    #[test]
    fn watch_intervals_round_trip_and_unknown_values_do_not_enable_fast_polling() {
        for (interval, seconds) in WatchInterval::ALL
            .into_iter()
            .zip([15, 30, 60, 120, 300, 600])
        {
            let prefs = Prefs {
                watch_interval: interval,
                ..Prefs::default()
            };
            let restored = Prefs::parse(&serde_json::to_string(&prefs).unwrap()).unwrap();
            assert_eq!(restored.watch_interval.duration().as_secs(), seconds);
        }
        for json in ["{}", r#"{"watch_interval":"0s"}"#] {
            assert_eq!(
                Prefs::parse(json).unwrap().watch_interval,
                WatchInterval::Seconds15
            );
        }
    }

    #[test]
    fn notification_preferences_survive_restarts_and_old_settings_use_fight() {
        use crate::alert_sound::{Sound, Voice};
        let mut prefs = Prefs::parse("{}").unwrap();
        assert_eq!(prefs.watch_sound, Sound::Fight);
        assert_eq!(prefs.watch_voice, Voice::Standard);
        assert_eq!(prefs.watch_volume, 100);
        for (volume, expected) in [(0, 5), (35, 35), (200, 100)] {
            let json = format!(r#"{{"watch_volume":{volume}}}"#);
            assert_eq!(Prefs::parse(&json).unwrap().watch_volume, expected);
        }
        prefs.settings_page = SettingsPage::Notifications;
        prefs.watch_voice = Voice::Classic;
        prefs.watch_volume = 40;
        for sound in Sound::ALL {
            prefs.watch_sound = sound;
            let saved = serde_json::to_string(&prefs).unwrap();
            assert_eq!(Prefs::parse(&saved).unwrap(), prefs);
        }
    }

    #[test]
    fn watches_keep_the_query_port_and_rule_and_the_last_removal_hides_the_tab() {
        let addr = "127.0.0.1:27960".parse().unwrap();
        let mut prefs = Prefs::default();
        assert!(prefs.server_watches.is_empty());
        prefs.server_tab = ServerTab::Watched;
        prefs.server_watches.insert(
            addr,
            ServerWatch {
                query_port: 27961,
                rule: WatchRule::AtLeast(4.try_into().unwrap()),
            },
        );
        let mut restored = Prefs::parse(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(restored, prefs);
        assert_eq!(restored.active_server_tab(), ServerTab::Watched);
        restored.server_watches.remove(&addr);
        assert_eq!(restored.active_server_tab(), ServerTab::All);
    }

    #[test]
    fn recent_servers_keep_the_order_of_the_visits() {
        let addr = |port: u16| SocketAddrV4::new([127, 0, 0, 1].into(), port);
        let mut prefs = Prefs {
            server_tab: ServerTab::Recent,
            ..Prefs::default()
        };
        assert_eq!(prefs.active_server_tab(), ServerTab::All);
        for port in [1, 2, 3, 1] {
            prefs.note_recent(addr(port));
        }
        assert_eq!(prefs.recent_servers, [addr(1), addr(3), addr(2)]);
        assert_eq!(prefs.active_server_tab(), ServerTab::Recent);
        // A click on a column leaves them, and the other tabs' order.
        prefs.sort_servers_by(SortKey::Name);
        assert_eq!(prefs.server_sort(), None);
        assert_eq!(prefs.sort, Prefs::default().sort);
        let restored = Prefs::parse(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(restored, prefs);
        let damaged = r#"{"recent_servers":["127.0.0.1:2","nowhere",5]}"#;
        assert_eq!(Prefs::parse(damaged).unwrap().recent_servers, [addr(2)]);
        for port in 1..=100 {
            prefs.note_recent(addr(port));
        }
        assert_eq!(prefs.recent_servers.len(), RECENT);
        assert_eq!(prefs.recent_servers[0], addr(100));
        prefs.forget_recent(Some(addr(100)));
        assert_eq!(prefs.recent_servers[0], addr(99));
        assert_eq!(prefs.active_server_tab(), ServerTab::Recent);
        // Cleared, the tab does not open again with the next server.
        prefs.forget_recent(None);
        prefs.note_recent(addr(1));
        assert_eq!(prefs.active_server_tab(), ServerTab::All);
    }

    #[test]
    fn a_hidden_tab_gives_way_to_all_and_comes_back_with_its_servers() {
        let mut prefs = Prefs::parse("{}").unwrap();
        prefs.note_recent("127.0.0.1:27960".parse().unwrap());
        for tab in [ServerTab::Mine, ServerTab::Recent] {
            prefs.server_tab = tab;
            assert_eq!(prefs.active_server_tab(), tab, "shown by default");
            (prefs.show_my_servers, prefs.show_recent_servers) = (false, false);
            assert_eq!(prefs.active_server_tab(), ServerTab::All);
            (prefs.show_my_servers, prefs.show_recent_servers) = (true, true);
            assert_eq!(prefs.active_server_tab(), tab);
        }
        assert_eq!(prefs.recent_servers.len(), 1);
    }

    #[test]
    fn first_server_folder_starts_collapsed_without_switching_tabs() {
        let mut prefs =
            Prefs::parse(r#"{"server_folders_open":true,"server_tab":"favorites"}"#).unwrap();
        prefs.name_server_folder(None, "Friends").unwrap();
        assert!(!prefs.server_folders_open);
        assert_eq!(prefs.active_server_tab(), ServerTab::Favorites);
        prefs.server_folders_open = true;
        prefs.name_server_folder(None, "Practice").unwrap();
        assert!(prefs.server_folders_open);
    }

    #[test]
    fn folder_names_are_unique_and_a_missing_folder_falls_back_to_all() {
        let mut prefs = Prefs::default();
        let i = prefs.name_server_folder(None, "Турнир").unwrap();
        assert!(prefs.name_server_folder(Some(i), "ТУРНИР").is_ok());
        for invalid in ["  ", " турнир ", &"я".repeat(41)] {
            assert!(prefs.name_server_folder(None, invalid).is_err());
        }
        let j = prefs.name_server_folder(None, "Test").unwrap();
        assert!(prefs.name_server_folder(Some(j), "Турнир").is_err());
        assert_eq!(prefs.server_folders[j].name, "Test");
        assert_eq!(prefs.server_folders.len(), 2);
        prefs.server_tab = ServerTab::Folder(2);
        assert_eq!(prefs.active_server_tab(), ServerTab::All);
    }

    #[test]
    fn the_games_releases_are_asked_for_until_turned_off() {
        assert!(Prefs::parse("{}").unwrap().check_game_updates);
        let off = Prefs {
            check_game_updates: false,
            ..Prefs::default()
        };
        assert!(off.asks_releases_at_start(Page::Updates));
        assert!(!off.asks_releases_at_start(Page::Servers));
        assert!(Prefs::default().asks_releases_at_start(Page::Servers));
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
            console_font: "Cascadia Mono".into(),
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
