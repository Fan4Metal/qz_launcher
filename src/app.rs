//! The window: a drawn title bar, the navigation on the left with the game's
//! card and the Play button under it, and the page chosen (servers,
//! updates, demos, configs) on the right.
//!
//! Work that blocks (Steam, the network, the disk) runs on threads of its
//! own; their results come back through one channel as `Msg` and are taken
//! on the main thread in batches. Nothing blocks the first frame: the
//! release list and the notes are read from the cache, the rest arrives.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddrV4;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{EditorState, Escape, InputEvent, InputState, Search};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme, Sizable, TitleBar, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::a2s;
use crate::about::AboutView;
use crate::failure::Failure;
use crate::files::{ConfigText, Entry};
use crate::game::{self, Install, Joined, Shown};
use crate::i18n::{Lang, LangChoice};
use crate::rcon;
use crate::releases::{self, Release};
use crate::scheme::Scheme;
use crate::self_update;
use crate::servers::{Filter, Mode, Server};
use crate::settings::{GameClient, Page, Placement, Prefs, Renderer};
use crate::settings_view::SettingsView;
use crate::setup::Setup;
use crate::steam;
use crate::theme::{self, Palette, ThemePref, sc};
use crate::update::{Job, Progress};
use crate::{
    About, ClearConsole, FindCommand, GoConfigs, GoDemos, GoMatches, GoServers, GoUpdates,
    OpenSettings, Refresh, SaveConfig, ToggleComment,
};

/// A result of background work.
pub enum Msg {
    /// The game's folder, looked for at start; without one, the folder to
    /// offer for a new installation.
    Found(Option<Install>, Option<PathBuf>),
    SoundPreviewError(String),
    /// A server of Steam's list (of the refresh `generation`), or its end.
    Steam(u64, steam::Event),
    /// A favourite queried directly.
    Direct(SocketAddrV4, Result<(a2s::Info, u32), String>),
    /// The chosen server's own details, asked along with its players.
    Info(SocketAddrV4, a2s::Info, u32),
    Players(SocketAddrV4, Result<Vec<a2s::Player>, String>),
    /// An event of the RCON client (of that generation) of an own server.
    Rcon(SocketAddrV4, u64, rcon::Event),
    Releases(Result<Vec<Release>, Failure>),
    /// The version `launcher.toml` of the game in that folder records now.
    InstalledVersion(PathBuf, Option<String>),
    Notes(String, Lang, Result<String, String>),
    Update(Progress),
    Demos(Vec<Entry>),
    /// The configs, and those autoexec.cfg runs (see `files::startup_chain`).
    Configs(Vec<Entry>, HashMap<String, String>),
    /// The text editors installed (`editor.rs`).
    Editors(Vec<crate::editor::Editor>),
    ConfigText(u64, PathBuf, Result<ConfigText, String>),
    /// The launcher's own update (`self_update.rs`).
    Launcher(self_update::Event),
    /// The versions of a config (`config_history.rs`).
    History(PathBuf, Result<Vec<crate::config_history::Loaded>, String>),
    /// The game started here has quit, its configs copied into the history;
    /// whether it was a demo with its own options (`QzApp::demo_games`).
    GameExited(bool),
    /// Quake Live, looked for by the setup (`setup.rs`).
    QuakeLive(Option<crate::setup::QuakeLive>),
    /// The running game could not be shown.
    NotShown(Shown),
    /// What became of a server handed to the running game.
    Joined(SocketAddrV4, std::io::Result<Joined>),
    /// The reports of matches (`matches.rs`) with the demos the game noted
    /// of them, and what the chosen one holds.
    Matches(Vec<crate::matches::Match>, crate::match_demos::Media),
    MatchDetails(String, Result<crate::matches::Details, String>),
    MapPicture(String, Option<Vec<u8>>),
    /// Whom the player met in the matches, by their GUIDs.
    Encounters(Vec<(String, Vec<crate::matches::Encounter>)>),
    /// The Steam accounts of this computer, for the choice in Settings.
    SteamAccounts(Vec<u64>),
    /// The player's rating, of the request with that number.
    Rating(u64, crate::rating::Answer),
    /// A demo or a config went to the Recycle Bin, or could not.
    Recycled(Result<(), String>),
}

/// Whether the servers, and QLStats, are asked without the user's doing. A
/// test run leaves them alone (a debug build, or `QZ_LAUNCHER_NO_SCAN` in the
/// environment for a release one): each start would send queries to hundreds
/// of them for nothing. F5 and the Refresh buttons ask as ever.
pub(crate) fn scans_servers_by_itself() -> bool {
    !cfg!(debug_assertions) && std::env::var_os("QZ_LAUNCHER_NO_SCAN").is_none()
}

/// Something loaded in the background.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<E = String> {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(E),
}

pub use crate::settings::ServerTab;

/// An installation under way, or files of Quake Live being taken.
pub struct UpdateTask {
    pub job: Job,
    /// Begun by the user, who is told also that Quake Live was not found.
    pub asked: bool,
    pub progress: Progress,
    pub cancel: Arc<AtomicBool>,
}

pub struct QzApp {
    pub prefs: Prefs,
    pub install: Option<Install>,
    /// The games running a demo with its own options, whose configs are put
    /// back when they quit.
    demo_games: usize,
    pub installed_version: Option<String>,
    /// The game's folder is being looked for (the first start).
    pub finding: bool,
    /// Where to install the game when none was found.
    pub new_dir: Option<PathBuf>,
    pub setup: Setup,
    pub tx: smol::channel::Sender<Msg>,
    pub icon: Arc<Image>,
    notices: Vec<Notification>,
    title: String,
    /// The window's own focus, so that its keys work before anything is
    /// clicked; taken in the first frame.
    pub(crate) focus: FocusHandle,
    focus_first: bool,

    // Servers.
    pub servers: Vec<Server>,
    /// Indices into `servers` of the rows shown, in their order.
    pub shown: Vec<usize>,
    pub filter: Filter,
    pub steam: Load,
    pub steam_generation: u64,
    /// The refresh's first answer clears the previous list's Steam servers.
    pub steam_fresh: bool,
    pub steam_at: Option<Instant>,
    /// Saved servers asked directly, not answered yet.
    pub asking: HashSet<SocketAddrV4>,
    /// Dropping the task stops polling that server.
    pub watch_tasks: HashMap<SocketAddrV4, crate::servers_page::WatchTask>,
    pub(crate) watch_audio: crate::alert_sound::Player,
    pub selected_server: Option<SocketAddrV4>,
    /// The server list is too narrow for every column (set while drawing).
    pub servers_compact: bool,
    /// The server list's width, from the last frame (set while drawing).
    pub servers_width: Pixels,
    pub players: HashMap<SocketAddrV4, Result<Vec<a2s::Player>, String>>,
    pub players_loading: HashSet<SocketAddrV4>,
    pub server_search: Entity<InputState>,
    pub server_scroll: UniformListScrollHandle,
    pub folder_scroll: ScrollHandle,
    pub favorites: HashSet<SocketAddrV4>,

    /// The player's own servers with their RCON consoles.
    pub console: crate::console::Consoles,

    /// The player's rating on QLStats.
    pub rating: crate::rating::Ratings,
    /// The Matches page.
    pub matches: crate::matches_page::Matches,
    /// Of the match or the server shown.
    pub map_picture: crate::matches_page::MapPicture,

    // Updates.
    pub releases: Vec<Release>,
    pub releases_state: Load<Failure>,
    pub selected_release: Option<String>,
    pub notes: HashMap<(String, Lang), Result<String, String>>,
    pub notes_loading: HashSet<(String, Lang)>,
    pub notes_view: Option<crate::notes_find::NotesView>,
    pub notes_find: Option<crate::notes_find::NotesFind>,
    pub update: Option<UpdateTask>,
    /// Why the last job in the game's folder failed, shown on the Updates
    /// page until closed or repeated.
    pub update_failed: Option<(Job, Failure)>,
    /// The launcher's own update.
    pub launcher: self_update::Updates,

    // Demos and configs.
    pub demos: Vec<Entry>,
    pub demo_search: Entity<InputState>,
    pub demo_scroll: UniformListScrollHandle,
    pub selected_demo: Option<PathBuf>,
    pub configs: Vec<Entry>,
    /// The configs autoexec.cfg runs, by lower-case name, with the one that runs each.
    pub config_startup: HashMap<String, String>,
    pub selected_config: Option<PathBuf>,
    pub config_editor: Entity<EditorState>,
    /// The configs' names for the editor's `exec` completion.
    config_names: crate::config_editor::ConfigNames,
    /// The selected config as read, once it is.
    pub config_doc: Option<(PathBuf, Result<ConfigText, String>)>,
    /// Text read but not yet put into the editor (that needs the window).
    pub config_pending: Option<String>,
    /// The last reading of the selected config: the text of an earlier one,
    /// or of one begun before a save, is out of date.
    pub config_reading: u64,
    /// The editor's text differs from the file's.
    pub config_dirty: bool,
    /// The config is being edited; it opens read-only.
    pub config_editing: bool,
    /// The config's history, shown in place of the editor.
    pub config_history: Option<crate::config_history::HistoryView>,
    /// The text editors a config can be opened in; empty until listed,
    /// once per run, when the first config is shown.
    pub editors: Vec<crate::editor::Editor>,
    pub editors_asked: bool,

    _subscriptions: Vec<Subscription>,
}

impl QzApp {
    pub fn new(mut prefs: Prefs, window: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::apply(prefs.look(), window, cx);
        // A portable copy may have been configured on a different computer.
        if prefs.console_font != crate::settings::DEFAULT_CONSOLE_FONT
            && (!cx
                .text_system()
                .all_font_names()
                .contains(&prefs.console_font)
                || !crate::console::is_console_font(&prefs.console_font, cx))
        {
            prefs.console_font = crate::settings::DEFAULT_CONSOLE_FONT.into();
        }

        // Background results, taken on the main thread in batches.
        let (tx, rx) = smol::channel::unbounded::<Msg>();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = rx.recv().await {
                let mut batch = vec![first];
                while let Ok(more) = rx.try_recv() {
                    batch.push(more);
                }
                if this.update(cx, |app, cx| app.take(batch, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let server_search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!(
                "Name, map, address or connect",
                "Название, карта, адрес или connect"
            ))
        });
        let demo_search = cx
            .new(|cx| InputState::new(window, cx).placeholder(tr!("Search demos", "Поиск демок")));
        let mut subscriptions = vec![
            cx.subscribe_in(
                &server_search,
                window,
                |this, input, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.filter.search = input.read(cx).value().to_string();
                        this.rebuild_servers();
                        cx.notify();
                    } else if matches!(event, InputEvent::PressEnter { .. }) {
                        this.connect_from_search(cx);
                    }
                },
            ),
            cx.subscribe_in(&demo_search, window, |_, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        subscriptions.push(cx.observe_window_appearance(window, |this, window, cx| {
            if this.prefs.theme() == ThemePref::System {
                theme::apply(this.prefs.look(), window, cx);
            }
        }));

        // Back from another program, such as the editor a config was opened
        // in: the files may have changed.
        subscriptions.push(cx.observe_window_activation(window, |this, window, _| {
            if window.is_window_active() {
                this.scan_page();
            }
        }));

        let (matches, search) = crate::matches_page::Matches::new(window, cx);
        subscriptions.push(search);
        let (console, watch) = crate::console::Consoles::new(window, cx);
        subscriptions.push(watch);

        let config_names = crate::config_editor::ConfigNames::default();
        let config_editor = crate::config_editor::new(window, cx, config_names.clone());
        subscriptions.push(cx.subscribe_in(
            &config_editor,
            window,
            |this, editor, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    let dirty = match &this.config_doc {
                        Some((_, Ok(file))) => {
                            file.locked.is_none()
                                && editor.read(cx).value().as_ref() != file.text.as_str()
                        }
                        _ => false,
                    };
                    if dirty != this.config_dirty {
                        this.config_dirty = dirty;
                        cx.notify();
                    }
                }
            },
        ));

        let weak = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            if crate::tray::takes_close() {
                let placement = placement(window);
                weak.update(cx, |app, _| {
                    app.prefs.window = Some(placement);
                    app.prefs.save();
                })
                .ok();
                crate::tray::hide();
                return false;
            }
            may_close(&weak, window, cx)
        });
        let commands = crate::tray::attach(window);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(command) = commands.recv().await {
                let done = this.update_in(cx, |app, window, cx| {
                    app.tray_command(command, window, cx);
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
        crate::tray::set_mode(prefs.close_to_tray, prefs.tray_only);

        // The saved folder is checked at once; looking for one on every drive
        // is left to a thread.
        let install = (!prefs.game_dir.is_empty())
            .then(|| Install::at(&prefs.game_dir))
            .flatten();
        let finding = install.is_none();
        let installed_version = install.as_ref().and_then(Install::version);

        let filter = Filter {
            search: String::new(),
            modes: prefs
                .modes
                .iter()
                .filter_map(|m| Mode::FILTER.iter().copied().find(|f| f.short() == m))
                .collect(),
            countries: prefs
                .countries
                .iter()
                .filter_map(|c| crate::geo::Country::parse(c))
                .collect(),
            hide_empty: prefs.hide_empty,
            hide_full: prefs.hide_full,
            hide_password: prefs.hide_password,
            max_ping: prefs.max_ping.filter(|ms| Filter::PING_RANGE.contains(ms)),
        };
        let favorites = prefs
            .favorites
            .iter()
            .filter_map(|f| crate::servers::parse_addr(f))
            .collect();
        let releases = releases::load_cached_list();
        let selected_release = releases.first().map(|r| r.tag.clone());
        let folder_scroll = ScrollHandle::new();
        if let ServerTab::Folder(i) = prefs.active_server_tab() {
            folder_scroll.scroll_to_item(i);
        }

        let mut app = Self {
            prefs,
            install,
            installed_version,
            finding,
            new_dir: None,
            setup: Setup::new(),
            tx,
            icon: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!(concat!(env!("OUT_DIR"), "/app_icon_128.png")).to_vec(),
            )),
            notices: Vec::new(),
            title: String::new(),
            focus: cx.focus_handle(),
            focus_first: true,
            servers: Vec::new(),
            shown: Vec::new(),
            filter,
            steam: Load::Idle,
            steam_generation: 0,
            steam_fresh: false,
            steam_at: None,
            asking: HashSet::new(),
            watch_tasks: HashMap::new(),
            watch_audio: Default::default(),
            selected_server: None,
            servers_compact: false,
            servers_width: px(900.),
            players: HashMap::new(),
            players_loading: HashSet::new(),
            server_search,
            server_scroll: UniformListScrollHandle::new(),
            folder_scroll,
            favorites,
            console,
            rating: Default::default(),
            matches,
            map_picture: Default::default(),
            releases,
            releases_state: Load::Idle,
            selected_release,
            notes: HashMap::new(),
            notes_loading: HashSet::new(),
            notes_view: None,
            notes_find: None,
            demo_games: 0,
            update: None,
            update_failed: None,
            launcher: self_update::Updates::new(),
            demos: Vec::new(),
            demo_search,
            demo_scroll: UniformListScrollHandle::new(),
            selected_demo: None,
            configs: Vec::new(),
            config_startup: HashMap::new(),
            selected_config: None,
            config_editor,
            config_names,
            config_doc: None,
            config_pending: None,
            config_reading: 0,
            config_dirty: false,
            config_editing: false,
            config_history: None,
            editors: Vec::new(),
            editors_asked: false,
            _subscriptions: subscriptions,
        };

        app.add_my_rows();
        if scans_servers_by_itself() {
            app.restore_watches(window, cx);
        }
        app.rebuild_servers();
        if let Some(problem) = app.console.problem.take() {
            app.notify_error(problem);
        }
        if app.finding {
            let saved = app.prefs.game_dir.clone();
            app.work(move |tx| {
                let install = game::find(&saved);
                let new_dir = match install {
                    Some(_) => None,
                    None => game::new_dir(&saved, crate::game_data::quake_live().as_deref()),
                };
                let _ = tx.send_blocking(Msg::Found(install, new_dir));
            });
        } else {
            app.game_found(cx);
            app.prepare_setup(cx);
        }
        if scans_servers_by_itself() {
            if app.prefs.scan_at_start {
                app.refresh_servers(cx);
            } else {
                app.query_saved_servers();
            }
        }
        if app.prefs.asks_releases_at_start(app.prefs.page) {
            app.refresh_releases(cx);
        }
        if app.prefs.check_updates
            && self_update::due(self_update::now(), app.prefs.last_update_check)
        {
            app.check_launcher_update();
        }
        app.start_rating(cx);
        app.scan_matches();
        app
    }

    /// Runs `job` on a thread of its own with the channel back.
    pub fn work(&self, job: impl FnOnce(&smol::channel::Sender<Msg>) + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || job(&tx));
    }

    /// A message for the corner of the window (shown at the next frame).
    pub fn notify_error(&mut self, text: impl Into<SharedString>) {
        self.notices.push(Notification::error(text.into()));
    }

    pub fn notify_info(&mut self, text: impl Into<SharedString>) {
        self.notices.push(Notification::success(text.into()));
    }

    fn take(&mut self, batch: Vec<Msg>, cx: &mut Context<Self>) {
        let mut servers_changed = false;
        let mut consoles_changed = false;
        for msg in batch {
            match msg {
                Msg::Found(install, new_dir) => {
                    self.finding = false;
                    self.new_dir = new_dir;
                    // A folder chosen while the drives were searched stays.
                    if let Some(install) = install
                        && self.install.is_none()
                    {
                        self.set_install(install, cx);
                    }
                    self.prepare_setup(cx);
                }
                Msg::Steam(generation, event) => {
                    if generation == self.steam_generation {
                        servers_changed |= self.take_steam(event);
                    }
                }
                Msg::SoundPreviewError(message) => self.notify_error(message),
                Msg::Direct(addr, result) => {
                    servers_changed |= self.take_direct(addr, result);
                }
                Msg::Info(addr, info, ping) => {
                    // In place, the rows not sorted again: the click that
                    // asked may be the first of a double one, and the row
                    // must not move from under the pointer.
                    if let Some(s) = self.servers.iter_mut().find(|s| s.addr == addr) {
                        s.apply_info(&info, ping);
                    }
                    self.note_my_name(addr, &info.name);
                }
                Msg::Rcon(addr, generation, event) => {
                    self.take_rcon(addr, generation, event);
                    consoles_changed = true;
                }
                Msg::Players(addr, result) => {
                    self.players_loading.remove(&addr);
                    self.players.insert(addr, result);
                }
                Msg::Releases(result) => self.take_releases(result, cx),
                Msg::InstalledVersion(dir, version) => {
                    // Not under an update of ours, which sets it when done.
                    if self.update.is_none()
                        && self.install.as_ref().is_some_and(|i| i.dir == dir)
                        && version != self.installed_version
                    {
                        log::info!(
                            "installed version changed: {:?} -> {version:?}",
                            self.installed_version
                        );
                        self.installed_version = version;
                    }
                }
                Msg::Notes(tag, lang, result) => {
                    self.notes_loading.remove(&(tag.clone(), lang));
                    if let Ok(text) = &result {
                        releases::save_cached_notes(&tag, lang, text);
                    }
                    // A failure keeps notes read from the cache.
                    let key = (tag, lang);
                    if result.is_ok() || !self.notes.contains_key(&key) {
                        self.notes.insert(key, result);
                        self.search_releases();
                    }
                }
                Msg::Update(progress) => self.take_progress(progress, cx),
                Msg::Demos(list) => {
                    self.demos = list;
                    if self
                        .selected_demo
                        .as_ref()
                        .is_some_and(|p| !self.demos.iter().any(|d| &d.path == p))
                    {
                        self.selected_demo = None;
                    }
                    self.link_demos();
                }
                Msg::Editors(list) => self.editors = list,
                Msg::Configs(mut list, startup) => {
                    *self.config_names.borrow_mut() = list.iter().map(|c| c.name.clone()).collect();
                    // An edited config whose file is gone stays with its
                    // edits: saving writes it again.
                    if self.config_dirty
                        && let Some(entry) = self
                            .configs
                            .iter()
                            .find(|c| self.selected_config.as_ref() == Some(&c.path))
                        && !list.iter().any(|c| c.path == entry.path)
                    {
                        list.push(entry.clone());
                    }
                    self.configs = list;
                    self.config_startup = startup;
                    // The scan may have kept new versions.
                    self.reload_config_history();
                    let keep = self
                        .selected_config
                        .as_ref()
                        .is_some_and(|p| self.configs.iter().any(|c| &c.path == p));
                    if keep {
                        // It may have been changed outside.
                        self.reread_config();
                    } else {
                        let first = crate::files::ConfigGroups::of(&self.configs)
                            .first()
                            .map(|c| c.path.clone());
                        self.selected_config = None;
                        if let Some(first) = first {
                            self.select_config(first, cx);
                        } else {
                            // No config left (another folder): nothing shown.
                            self.config_doc = None;
                            self.config_pending = Some(String::new());
                            self.config_dirty = false;
                            self.config_editing = false;
                            self.config_history = None;
                        }
                    }
                }
                Msg::History(path, versions) => self.take_config_history(path, versions),
                // The game may have rewritten the config shown, which the scan
                // reads again.
                Msg::GameExited(own_options) => {
                    self.demo_games -= usize::from(own_options);
                    self.scan_files();
                    self.rating_after_game(cx);
                    self.scan_matches();
                }
                Msg::Matches(list, media) => self.take_matches(list, media, cx),
                Msg::MatchDetails(guid, details) => self.take_match_details(guid, details),
                Msg::MapPicture(map, data) => self.take_map_picture(map, data, cx),
                Msg::Encounters(met) => self.take_encounters(met),
                Msg::SteamAccounts(accounts) => self.rating.accounts = accounts,
                Msg::Rating(request, answer) => self.take_rating(request, answer, cx),
                Msg::QuakeLive(found) => self.take_quake_live(found),
                Msg::NotShown(shown) => self.take_not_shown(shown, cx),
                Msg::Joined(server, result) => self.take_joined(server, result, cx),
                Msg::Recycled(result) => {
                    if let Err(e) = result {
                        self.notify_error(tr!(
                            format!("The file could not be deleted: {e}"),
                            format!("Не удалось удалить файл: {e}")
                        ));
                    }
                    self.scan_files();
                }
                Msg::Launcher(event) => {
                    let answered = matches!(&event, self_update::Event::Checked(Ok(_)));
                    self.launcher.take(event);
                    if answered {
                        self.prefs.last_update_check = self_update::now();
                        self.prefs.save();
                    }
                }
                Msg::ConfigText(reading, path, text) => {
                    if reading == self.config_reading {
                        self.take_config_text(path, text);
                    }
                }
            }
        }
        if servers_changed {
            self.rebuild_servers();
        }
        if consoles_changed {
            self.run_console_ticks(cx);
        }
        cx.notify();
    }

    // The game.

    pub fn set_install(&mut self, install: Install, cx: &mut Context<Self>) {
        self.prefs.game_dir = install.dir.display().to_string();
        self.prefs.save();
        self.update_failed = None;
        self.install = Some(install);
        self.game_found(cx);
    }

    /// Reads what the game's folder holds: version, demos, configs, and the
    /// official launcher's favourites once.
    fn game_found(&mut self, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else {
            return;
        };
        self.installed_version = install.version();
        if !self.prefs.favorites_imported {
            self.prefs.favorites_imported = true;
            let theirs = install.official_favorites();
            let mut added = false;
            for f in theirs {
                if let Some(addr) = crate::servers::parse_addr(&f)
                    && self.favorites.insert(addr)
                {
                    added = true;
                }
            }
            if added {
                self.save_favorites();
                if scans_servers_by_itself() {
                    self.query_saved_servers();
                }
            }
            self.prefs.save();
        }
        self.scan_files();
        if install.has_game() && !install.has_data() {
            self.connect_data(false, cx);
        }
        cx.notify();
    }

    /// Reads anew what the page shown lists from the disk. The demos and the
    /// matches go together, as each page tells of the other's.
    pub fn scan_page(&self) {
        match self.prefs.page {
            Page::Demos => {
                self.scan_files();
                self.scan_matches();
            }
            Page::Configs => self.scan_files(),
            Page::Matches => {
                self.scan_matches();
                self.scan_demos();
            }
            Page::Servers | Page::Updates => {}
        }
    }

    fn scan_demos(&self) {
        let Some(install) = self.install.clone() else {
            return;
        };
        self.work(move |tx| {
            let _ = tx.send_blocking(Msg::Demos(crate::files::demos(&install.demos_dir())));
        });
    }

    pub fn scan_files(&self) {
        let Some(install) = self.install.clone() else {
            return;
        };
        self.work(move |tx| {
            let _ = tx.send_blocking(Msg::Demos(crate::files::demos(&install.demos_dir())));
            let list = crate::files::configs(&install.base());
            // A config changed since its newest copy (or new to the
            // history) gets a version.
            if let Some(store) = crate::history::Store::of(&install.dir) {
                store.snapshot_all(
                    list.iter().map(|c| c.path.as_path()),
                    crate::history::Source::Outside,
                );
            }
            let startup = crate::files::startup_chain(&list, |path| {
                crate::files::read_config(path, 1024 * 1024)
                    .ok()
                    .map(|c| c.text)
            });
            let _ = tx.send_blocking(Msg::Configs(list, startup));
        });
    }

    /// Play and both ways of joining a server use the client on the card.
    pub fn play(&mut self, server: Option<SocketAddrV4>, cx: &mut Context<Self>) {
        // Not in a game with a demo's options: what is changed in it is lost,
        // as the configs are put back when it quits.
        if self.prefs.game_client == GameClient::QuakeZero && self.demo_games > 0 {
            self.notify_error(tr!(
                "The game runs with the demos' own options. Close it to play",
                "Игра запущена с параметрами для демок. Закройте её, чтобы играть"
            ));
            cx.notify();
            return;
        }
        let can_start = self.install.is_some() && self.update.is_none();
        if let Some(addr) = server
            && (can_start || self.prefs.game_client == GameClient::QuakeLive)
        {
            self.note_recent(addr, cx);
        }
        match self.prefs.game_client {
            GameClient::QuakeLive => crate::win::shell_open(steam::launch_uri(server)),
            GameClient::QuakeZero => {
                if self.play_in_running_game(server, cx) {
                    return;
                }
                let args = match server {
                    Some(addr) => vec!["+connect".into(), addr.to_string()],
                    None => Vec::new(),
                };
                self.start_game(args, false, cx);
            }
        }
    }

    /// With the game running already, shows it, connecting to `server`
    /// without a restart; false when it does not run.
    fn play_in_running_game(
        &mut self,
        server: Option<SocketAddrV4>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(install) = self.install.clone().filter(Install::running) else {
            return false;
        };
        if server.is_some() {
            self.notify_info(tr!(
                "The running game switches to the server",
                "Запущенная игра переходит на сервер"
            ));
        }
        self.work(move |tx| {
            // Shown at once: the click lets the launcher give the focus away.
            if let Some(server) = server {
                install.show();
                // Longer than a map takes to load.
                let result = install.join(server, std::time::Duration::from_secs(20));
                log::info!("{server} for the running game: {result:?}");
                let _ = tx.send_blocking(Msg::Joined(server, result));
                return;
            }
            let shown = install.show_soon(std::time::Duration::from_secs(5));
            if shown != Shown::Window {
                log::info!("the running game: {shown:?}");
                let _ = tx.send_blocking(Msg::NotShown(shown));
            }
        });
        cx.notify();
        true
    }

    fn take_not_shown(&mut self, shown: Shown, cx: &mut Context<Self>) {
        match shown {
            Shown::Window => {}
            // It was closing as Play was pressed.
            Shown::Quit => self.play(None, cx),
            Shown::NoWindow => self.notify_error(tr!(
                "The game is running already, but it has no window. If none appears, end the quakezero process in the Task Manager and press Play again",
                "Игра уже запущена, но её окна нет. Если оно не появится, завершите процесс quakezero в диспетчере задач и нажмите «Играть» снова"
            )),
        }
    }

    fn take_joined(
        &mut self,
        server: SocketAddrV4,
        result: std::io::Result<Joined>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(Joined::Taken | Joined::Replaced) => {}
            // It was closing as the server was chosen.
            Ok(Joined::Quit) => self.play(Some(server), cx),
            Ok(Joined::Unanswered) => self.notify_error(tr!(
                format!(
                    "The running game did not take the server {server}. Close it and connect again"
                ),
                format!(
                    "Запущенная игра не приняла сервер {server}. Закройте её и подключитесь снова"
                )
            )),
            Err(e) => self.notify_error(tr!(
                format!("The server could not be handed to the running game: {e}"),
                format!("Не удалось передать сервер запущенной игре: {e}")
            )),
        }
    }

    /// Configs and demos come from Quake Zero's baseqz folder.
    pub fn play_config_file(&mut self, name: String, cx: &mut Context<Self>) {
        self.start_game(vec!["+exec".into(), name], false, cx);
    }

    /// Plays the demo `name` with the demos' own options.
    pub fn play_demo_file(&mut self, name: String, cx: &mut Context<Self>) {
        self.start_game(vec!["+demo".into(), name], true, cx);
    }

    fn start_game(&mut self, args: Vec<String>, demo: bool, cx: &mut Context<Self>) {
        let Some(install) = self.install.clone() else {
            self.notify_error(tr!(
                "Choose the game's folder first",
                "Сначала выберите папку игры"
            ));
            cx.notify();
            return;
        };
        if self.update.is_some() {
            self.notify_error(tr!(
                "Wait for the update to finish",
                "Дождитесь окончания обновления"
            ));
            cx.notify();
            return;
        }
        let launch = self.prefs.launch(demo);
        // Read before the game starts, so that nothing it writes is taken
        // for the player's.
        let written = launch
            .keep_configs
            .then(|| crate::files::Written::keep(&install.base()));
        match install.launch(launch.renderer, &args, &launch.extra) {
            // The configs copied as they are before the game and again when
            // it quits, so that what it wrote itself shows in their history.
            Ok(mut game) => {
                self.demo_games += usize::from(launch.keep_configs);
                self.work(move |tx| {
                    let store = crate::history::Store::of(&install.dir);
                    let snapshot = |source| {
                        if let Some(store) = &store {
                            let list = crate::files::configs(&install.base());
                            store.snapshot_all(list.iter().map(|c| c.path.as_path()), source);
                        }
                    };
                    snapshot(crate::history::Source::Outside);
                    let _ = game.wait();
                    if let Some(written) = written {
                        let count = written.restore();
                        log::info!("demo's options: {count} written configs put back");
                    }
                    snapshot(crate::history::Source::Game);
                    let _ = tx.send_blocking(Msg::GameExited(launch.keep_configs));
                })
            }
            Err(e) => self.notify_error(e),
        }
        cx.notify();
    }

    /// Whether the game's folder cannot be changed now, which is told: an
    /// update goes into it, or a config of it is edited.
    pub fn game_dir_is_held(&mut self, cx: &mut Context<Self>) -> bool {
        let why = if self.update.is_some() {
            tr!(
                "Wait for the update to finish",
                "Дождитесь окончания обновления"
            )
        } else if self.config_dirty {
            tr!(
                "Save or cancel the changes to the config first",
                "Сначала сохраните или отмените правки в конфиге"
            )
        } else {
            return false;
        };
        self.notify_error(why);
        cx.notify();
        true
    }

    /// Takes a folder without the game: the setup, which is shown, installs
    /// it there.
    pub fn set_new_dir(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        self.prefs.game_dir = dir.display().to_string();
        self.prefs.save();
        self.install = Some(Install { dir });
        self.installed_version = None;
        self.update_failed = None;
        // The previous folder's demos and configs go.
        self.scan_files();
        self.open_setup(cx);
    }

    pub fn choose_game_dir(&mut self, cx: &mut Context<Self>) {
        if self.game_dir_is_held(cx) {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr!("Choose", "Выбрать").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(dir) = paths.pop() else { return };
            this.update(cx, |app, cx| {
                // Begun while the dialog was open.
                if app.game_dir_is_held(cx) {
                    return;
                }
                if let Some(install) = Install::at(&dir) {
                    app.set_install(install, cx);
                } else if game::acceptable_dir(&dir) {
                    app.set_new_dir(dir, cx);
                } else {
                    app.notify_error(tr!(
                        "This folder has no Quake Zero in it and is not empty: choose the game's folder or an empty one",
                        "В этой папке нет Quake Zero, и она не пуста: выберите папку игры или пустую"
                    ));
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn set_renderer(&mut self, renderer: Renderer, cx: &mut Context<Self>) {
        self.prefs.renderer = renderer;
        self.prefs.save();
        cx.notify();
    }

    // The window.

    pub(crate) fn set_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.shows_setup() {
            self.leave_setup(cx);
        }
        self.prefs.page = page;
        // The Servers navigation item and Ctrl+1 always lead to the list.
        if page == Page::Servers {
            self.close_console(cx);
            return;
        }
        if page == Page::Updates {
            self.need_releases(cx);
        }
        self.scan_page();
        cx.notify();
    }

    fn refresh_page(&mut self, cx: &mut Context<Self>) {
        if self.shows_setup() {
            self.refresh_releases(cx);
            self.look_for_quake_live(cx);
            return;
        }
        match self.prefs.page {
            Page::Servers => self.refresh_tab(cx),
            Page::Updates => self.refresh_releases(cx),
            Page::Demos | Page::Configs | Page::Matches => self.scan_page(),
        }
        cx.notify();
    }

    fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let icon = self.icon.clone();
        let view = cx.new(|_| AboutView::new(icon));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr!("About", "О программе"))
                .width(px(500.))
                .child(view.clone())
        });
    }

    pub fn set_language(&mut self, choice: LangChoice, cx: &mut Context<Self>) {
        self.prefs.language = choice.name().into();
        crate::i18n::set_lang(choice.resolve());
        self.prefs.save();
        // The notes in the new language.
        if let Some(tag) = self.selected_release.clone() {
            self.load_notes(&tag);
        }
        self.notes_language_changed();
        cx.refresh_windows();
        cx.notify();
    }

    pub(crate) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.list_steam_accounts();
        let weak = cx.entity().downgrade();
        let view = cx.new(|cx| SettingsView::new(weak, &self.prefs, window, cx));
        // One surface without the dialog's title and margins: the view draws
        // its category column flush with the edges, the cross stays.
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .width(theme::sc(crate::settings_view::WIDTH))
                .p_0()
                .child(view.clone())
        });
    }

    pub fn set_settings_page(
        &mut self,
        page: crate::settings::SettingsPage,
        cx: &mut Context<Self>,
    ) {
        self.prefs.settings_page = page;
        self.prefs.save();
        cx.notify();
    }

    /// Puts the Settings window's choices back to their defaults; the game's
    /// folder stays, as it is where the game is rather than a preference.
    pub fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = Prefs::default();
        self.set_language(LangChoice::from_name(&defaults.language), cx);
        self.prefs.console_font = defaults.console_font;
        self.prefs.console_font_size = defaults.console_font_size;
        self.set_font_size(defaults.font_size, window, cx);
        self.prefs.light_theme = defaults.light_theme;
        self.prefs.dark_theme = defaults.dark_theme;
        self.set_theme(ThemePref::from_name(&defaults.theme), window, cx);
        self.prefs.game_client = defaults.game_client;
        self.prefs.renderer = defaults.renderer;
        self.prefs.game_args = defaults.game_args;
        self.prefs.demo_window = defaults.demo_window;
        self.prefs.demo_renderer = defaults.demo_renderer;
        self.prefs.demo_args = defaults.demo_args;
        self.prefs.scan_at_start = defaults.scan_at_start;
        self.set_server_tabs(defaults.show_my_servers, defaults.show_recent_servers, cx);
        self.set_tray(defaults.close_to_tray, defaults.tray_only, cx);
        self.prefs.watch_sound = defaults.watch_sound;
        self.prefs.watch_voice = defaults.watch_voice;
        self.prefs.watch_volume = defaults.watch_volume;
        self.set_watch_interval(defaults.watch_interval);
        self.prefs.editor = defaults.editor;
        self.prefs.hidden_editors = defaults.hidden_editors;
        self.prefs.experimental = defaults.experimental;
        self.set_check_game_updates(defaults.check_game_updates, cx);
        self.prefs.check_updates = defaults.check_updates;
        self.reset_rating(cx);
        self.prefs.save();
        cx.notify();
    }

    pub fn set_font_size(&mut self, size: u32, window: &mut Window, cx: &mut Context<Self>) {
        theme::set_font_size(size);
        self.prefs.font_size = theme::font_size();
        self.prefs.save();
        theme::apply(self.prefs.look(), window, cx);
        self.console.remeasure();
        cx.notify();
    }

    pub fn set_console_font(&mut self, family: &str, cx: &mut Context<Self>) {
        if self.prefs.console_font != family {
            self.prefs.console_font = family.to_owned();
            self.prefs.save();
            self.console.remeasure();
            cx.notify();
        }
    }

    pub fn set_console_font_size(&mut self, size: u32, cx: &mut Context<Self>) {
        if self.prefs.console_font_size != size {
            self.prefs.console_font_size = size;
            self.prefs.save();
            self.console.remeasure();
            cx.notify();
        }
    }

    pub fn set_game_args(&mut self, args: String) {
        if args != self.prefs.game_args {
            self.prefs.game_args = args;
            self.prefs.save();
        }
    }

    pub fn set_demo_args(&mut self, args: String) {
        if args != self.prefs.demo_args {
            self.prefs.demo_args = args;
            self.prefs.save();
        }
    }

    /// `to_tray`: the close button leaves the launcher in the tray; `only`:
    /// it has no button on the taskbar.
    pub fn set_tray(&mut self, to_tray: bool, only: bool, cx: &mut Context<Self>) {
        self.prefs.close_to_tray = to_tray;
        self.prefs.tray_only = only;
        self.prefs.save();
        crate::tray::set_mode(to_tray, only);
        cx.notify();
    }

    fn tray_command(
        &mut self,
        command: crate::tray::Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            crate::tray::Command::Play => {
                let told = self.notices.len();
                self.play(None, cx);
                // Why it does not start is told in the window.
                if self.notices.len() > told {
                    crate::tray::show();
                }
            }
            crate::tray::Command::Exit => {
                let weak = cx.entity().downgrade();
                // `may_close` updates the app itself.
                window.defer(cx, move |window, cx| {
                    if may_close(&weak, window, cx) {
                        window.remove_window();
                    }
                });
            }
        }
    }

    pub fn set_scan_at_start(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.scan_at_start = on;
        self.prefs.save();
        cx.notify();
    }

    /// Which of the tabs that can be hidden the Servers page shows.
    pub fn set_server_tabs(&mut self, mine: bool, recent: bool, cx: &mut Context<Self>) {
        self.prefs.show_my_servers = mine;
        self.prefs.show_recent_servers = recent;
        self.prefs.save();
        // The tab shown may be the one hidden.
        self.rebuild_servers();
        cx.notify();
    }

    pub fn set_demo_window(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.demo_window = on;
        self.prefs.save();
        cx.notify();
    }

    pub fn set_demo_renderer(&mut self, renderer: Option<Renderer>, cx: &mut Context<Self>) {
        self.prefs.demo_renderer = renderer;
        self.prefs.save();
        cx.notify();
    }

    pub fn set_theme(&mut self, pref: ThemePref, window: &mut Window, cx: &mut Context<Self>) {
        self.prefs.theme = pref.name().into();
        self.prefs.save();
        theme::apply(self.prefs.look(), window, cx);
        cx.notify();
    }

    /// Chooses the colour theme of its mode, and shows it: a mode set by hand
    /// follows it, the system's stays.
    pub fn set_scheme(&mut self, scheme: Scheme, window: &mut Window, cx: &mut Context<Self>) {
        let (kept, mode) = if scheme.is_dark() {
            (&mut self.prefs.dark_theme, ThemePref::Dark)
        } else {
            (&mut self.prefs.light_theme, ThemePref::Light)
        };
        *kept = scheme.name().into();
        let pref = match self.prefs.theme() {
            ThemePref::System => ThemePref::System,
            _ => mode,
        };
        self.set_theme(pref, window, cx);
    }

    // The launcher's own update.

    /// Asks GitHub for the launcher's latest release.
    pub fn check_launcher_update(&mut self) {
        let tx = self.tx.clone();
        self.launcher.check(move |event| {
            let _ = tx.send_blocking(Msg::Launcher(event));
        });
    }

    /// Downloads the newer launcher's installer; once it is checked, the
    /// window closes for it (`render`).
    pub fn download_launcher_update(&mut self) {
        let tx = self.tx.clone();
        self.launcher.download(move |event| {
            let _ = tx.send_blocking(Msg::Launcher(event));
        });
    }

    pub fn set_check_updates(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.check_updates = on;
        self.prefs.save();
        if on && self.launcher.status == self_update::Status::Unknown {
            self.check_launcher_update();
        }
        cx.notify();
    }

    pub fn set_check_game_updates(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.check_game_updates = on;
        self.prefs.save();
        if on {
            self.need_releases(cx);
        }
        cx.notify();
    }

    /// Starts the downloaded installer and closes the window, the settings
    /// saved; an edited config is asked about first, and cancelling that
    /// keeps the installer for "Install now".
    fn install_launcher_update(
        &mut self,
        file: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.window = Some(placement(window));
        self.prefs.save();
        let quit =
            move |window: &mut Window, cx: &mut App| match self_update::launch_installer(&file) {
                Ok(()) => window.remove_window(),
                Err(e) => {
                    log::error!("{e}");
                    window.push_notification(
                        Notification::error(tr!(
                            format!("The update could not be started: {e}"),
                            format!("Не удалось запустить обновление: {e}")
                        )),
                        cx,
                    );
                }
            };
        if self.config_dirty {
            let weak = cx.entity().downgrade();
            QzApp::ask_save_config(weak, self.config_name(), window, cx, quit);
        } else {
            quit(window, cx);
        }
    }

    /// The title bar's button of a newer launcher, with its menu.
    fn render_launcher_button(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let version = self.launcher.newer()?.to_owned();
        let progress = self.launcher.progress();
        let label = match progress {
            Some(p) => format!("{version} · {}%", (p * 100.0) as u32),
            None => version.clone(),
        };
        let can_install = self.launcher.can_install();
        let ready = self.launcher.ready().is_some();
        let error = self.launcher.download_error().map(str::to_owned);
        let url = self.launcher.release_url();
        let tip = match &error {
            Some(e) => tr!(
                format!("The download failed: {e}"),
                format!("Загрузка не удалась: {e}")
            ),
            None => tr!(
                format!("QZ Launcher {version} is available"),
                format!("Доступна версия QZ Launcher {version}")
            ),
        };
        let weak = cx.entity().downgrade();
        let button = Button::new("launcher-update")
            .ghost()
            .small()
            .icon(IconName::ArrowDownToLine)
            .label(label)
            .text_color(if error.is_some() {
                palette.warn
            } else {
                palette.accent
            })
            .tooltip(tip)
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                if can_install {
                    let w = weak.clone();
                    menu = if progress.is_some() {
                        menu.item(
                            PopupMenuItem::new(tr!("Cancel the download", "Отменить загрузку"))
                                .on_click(move |_, _, cx| {
                                    w.update(cx, |app, cx| {
                                        app.launcher.cancel_download();
                                        cx.notify();
                                    })
                                    .ok();
                                }),
                        )
                    } else {
                        let text = if ready {
                            tr!("Install now", "Установить сейчас").to_owned()
                        } else if error.is_some() {
                            tr!("Try the download again", "Повторить загрузку").to_owned()
                        } else {
                            tr!(
                                format!("Install {version}"),
                                format!("Установить {version}")
                            )
                        };
                        menu.item(PopupMenuItem::new(text).on_click(move |_, _, cx| {
                            w.update(cx, |app, cx| {
                                app.download_launcher_update();
                                cx.notify();
                            })
                            .ok();
                        }))
                    };
                } else if !self_update::installed_copy() {
                    menu = menu.item(PopupMenuItem::label(tr!(
                        "This copy is not installed: download the new one by hand",
                        "Эта копия не установлена: новую скачайте вручную"
                    )));
                }
                if let Some(url) = url.clone() {
                    menu = menu.item(
                        PopupMenuItem::new(tr!(
                            "Open the release page",
                            "Открыть страницу выпуска"
                        ))
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                    );
                }
                menu
            });
        Some(button.into_any_element())
    }

    fn update_title(&mut self, window: &mut Window) {
        let title = crate::FULL_NAME.to_owned();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }

    // Rendering.

    fn render_title_bar(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let pref = self.prefs.theme();
        let (theme_icon, theme_tip) = match pref {
            ThemePref::System => (
                IconName::SunMoon,
                tr!("Theme: as in Windows", "Тема: как в Windows"),
            ),
            ThemePref::Light => (IconName::Sun, tr!("Theme: light", "Тема: светлая")),
            ThemePref::Dark => (IconName::Moon, tr!("Theme: dark", "Тема: тёмная")),
        };
        let launcher = self.render_launcher_button(palette, cx);
        TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .justify_between()
                .pr_1()
                .child(
                    h_flex()
                        .gap_2()
                        .child(img(self.icon.clone()).size(px(18.)))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(palette.ink)
                                .child(crate::FULL_NAME),
                        ),
                )
                .child(
                    // Over the bar's drag area: without it Windows takes a press
                    // on a button for the caption's and the click is lost.
                    h_flex()
                        .occlude()
                        .gap_1()
                        .children(launcher)
                        .child(
                            Button::new("theme")
                                .ghost()
                                .small()
                                .icon(theme_icon)
                                .tooltip(theme_tip)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_theme(pref.next(), window, cx)
                                })),
                        )
                        .child(
                            Button::new("settings")
                                .ghost()
                                .small()
                                .icon(IconName::Settings)
                                .tooltip(tr!("Settings (Ctrl+,)", "Настройки (Ctrl+,)"))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_settings(window, cx)
                                })),
                        )
                        .child(
                            Button::new("about")
                                .ghost()
                                .small()
                                .icon(IconName::Info)
                                .tooltip(tr!("About (F1)", "О программе (F1)"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.open_about(window, cx)),
                                ),
                        ),
                ),
        )
    }

    fn render_nav(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = self.prefs.page;
        let update_ready = !self.lacks_game() && self.available_update().is_some();
        let items: Vec<AnyElement> = Page::ALL
            .iter()
            .map(|&p| {
                let (icon, label, key) = match p {
                    Page::Servers => (IconName::Server, tr!("Servers", "Серверы"), "Ctrl+1"),
                    Page::Updates => (IconName::Download, tr!("Updates", "Обновления"), "Ctrl+2"),
                    Page::Demos => (IconName::Clapperboard, tr!("Demos", "Демки"), "Ctrl+3"),
                    Page::Configs => (IconName::FileCog, tr!("Configs", "Конфиги"), "Ctrl+4"),
                    Page::Matches => (IconName::Swords, tr!("Matches", "Матчи"), "Ctrl+5"),
                };
                let badge: Option<String> = match p {
                    Page::Servers => {
                        (!self.servers.is_empty()).then(|| self.servers.len().to_string())
                    }
                    Page::Updates => update_ready.then(|| tr!("new", "новое").to_owned()),
                    Page::Demos => (!self.demos.is_empty()).then(|| self.demos.len().to_string()),
                    Page::Configs => {
                        (!self.configs.is_empty()).then(|| self.configs.len().to_string())
                    }
                    Page::Matches => {
                        (!self.matches.list.is_empty()).then(|| self.matches.list.len().to_string())
                    }
                };
                let selected = p == page && !(p == Page::Servers && self.console.full);
                let has_folders = p == Page::Servers && !self.prefs.server_folders.is_empty();
                let folders_open = has_folders && self.prefs.server_folders_open;
                let subtitle = match self.prefs.active_server_tab() {
                    ServerTab::Folder(i) if selected && has_folders && !folders_open => {
                        Some(self.prefs.server_folders[i].name.clone())
                    }
                    _ => None,
                };
                let accent_badge = p == Page::Updates && update_ready;
                let item = h_flex()
                    .id(SharedString::from(format!("nav-{label}")))
                    .relative()
                    .h(sc(40.))
                    .px_3()
                    .gap_3()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(if selected { palette.ink } else { palette.ink2 })
                    .when(selected, |d| d.bg(palette.layer_strong))
                    .hover(|d| d.bg(palette.hover).text_color(palette.ink))
                    .when(selected, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(11.))
                                .w(px(3.))
                                .h(px(18.))
                                .rounded_full()
                                .bg(palette.accent),
                        )
                    })
                    .child(
                        gpui_kit::component::Icon::new(icon)
                            .size(px(17.))
                            .text_color(if selected {
                                palette.accent
                            } else {
                                palette.ink3
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .font_weight(if selected {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::NORMAL
                            })
                            .child(label)
                            .when_some(subtitle, |d, name| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(palette.accent)
                                        .child(name),
                                )
                            }),
                    )
                    .children(badge.map(|b| {
                        div()
                            .px_1p5()
                            .rounded_full()
                            .text_xs()
                            .when(accent_badge, |d| {
                                d.bg(palette.accent).text_color(palette.on_accent)
                            })
                            .when(!accent_badge, |d| {
                                d.bg(palette.hover).text_color(palette.ink3)
                            })
                            .child(b)
                    }))
                    .when(has_folders, |d| {
                        d.pr_1().child(self.server_folders_toggle(cx))
                    })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(key).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_page(p, cx)));
                if folders_open {
                    v_flex()
                        .gap_0p5()
                        .child(item)
                        .child(self.render_server_folders(selected, palette, cx))
                        .into_any_element()
                } else {
                    item.into_any_element()
                }
            })
            .collect();

        v_flex()
            .w(sc(232.))
            .flex_none()
            .h_full()
            .gap_3()
            .child(
                v_flex()
                    .id("side-navigation")
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .flex_none()
                            .p_1p5()
                            .gap_0p5()
                            .rounded(px(10.))
                            .bg(palette.layer)
                            .border_1()
                            .border_color(palette.stroke)
                            .children(items),
                    )
                    .children(self.render_side_consoles(palette, cx)),
            )
            .children(self.render_rating_card(palette, cx))
            .child(self.render_game_card(palette, cx))
    }

    /// One Play button for the selected client. Only Quake Zero has
    /// a local installation and renderer managed by the launcher.
    fn render_game_card(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let client = self.prefs.game_client;
        let zero = client == GameClient::QuakeZero;
        let app = cx.entity().downgrade();
        let client_menu = Button::new("game-client")
            .ghost()
            .small()
            .compact()
            .font_weight(FontWeight::SEMIBOLD)
            .label(client.name())
            .dropdown_caret(true)
            .tooltip(tr!("Switch game client", "Сменить клиент игры"))
            .dropdown_menu(move |menu, _, _| {
                [GameClient::QuakeZero, GameClient::QuakeLive]
                    .into_iter()
                    .fold(menu, |menu, choice| {
                        let app = app.clone();
                        menu.item(
                            PopupMenuItem::new(choice.name())
                                .checked(choice == client)
                                .on_click(move |_, _, cx| {
                                    app.update(cx, |this, cx| {
                                        this.prefs.game_client = choice;
                                        this.prefs.save();
                                        this.prepare_setup(cx);
                                        cx.notify();
                                    })
                                    .ok();
                                }),
                        )
                    })
            });
        let renderer = self.prefs.renderer;
        let install = self.install.as_ref().filter(|_| zero);
        let has_game = install.is_some_and(Install::has_game);
        let version = self.installed_version.clone();
        let update = self
            .available_update()
            .filter(|_| !self.lacks_game())
            .map(|r| r.version().to_owned());
        let dir = install.map(|i| i.dir.clone());
        let weak = cx.entity().downgrade();
        let missing_data = has_game && install.is_some_and(|i| !i.has_data());
        let restorable = self.restorable().filter(|_| zero);
        // Installed, but its program is gone (an antivirus takes it away).
        let broken = restorable.clone().filter(|_| !has_game);
        let lacking = zero && !self.finding && self.lacks_game();
        // The share done of an installation begun in the setup.
        let installing = self
            .update
            .as_ref()
            .filter(|_| self.setup.installing)
            .map(|t| t.progress.fraction());
        // The share copied, when Quake Live's data is being connected.
        let copying = self
            .update
            .as_ref()
            .filter(|t| zero && matches!(t.progress, Progress::Data { .. }))
            .map(|t| t.progress.fraction());

        let renderer_button =
            |id: &'static str, label: &'static str, r: Renderer, cx: &mut Context<Self>| {
                let selected = renderer == r;
                let b = Button::new(id).small().label(label).flex_1();
                let b = if selected { b.primary() } else { b.ghost() };
                b.on_click(cx.listener(move |this, _, _, cx| this.set_renderer(r, cx)))
            };

        let status = zero.then(|| {
            if self.finding {
                div()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(tr!("Looking for the game…", "Ищем игру…"))
                    .into_any_element()
            } else if dir.is_none() {
                div()
                    .text_xs()
                    .text_color(palette.ink2)
                    .child(tr!(
                        "not found on this computer",
                        "не найдена на компьютере"
                    ))
                    .into_any_element()
            } else {
                let text = match &version {
                    Some(v) => v.clone(),
                    None if has_game => tr!("version unknown", "версия неизвестна").into(),
                    None => tr!("not installed", "не установлена").into(),
                };
                h_flex()
                    .gap_1p5()
                    .text_xs()
                    .text_color(palette.ink2)
                    .child(text)
                    .children(update.map(|v| {
                        div()
                            .id("update-pill")
                            .px_1p5()
                            .rounded_full()
                            .cursor_pointer()
                            .bg(palette.tint(palette.accent))
                            .text_color(palette.accent)
                            .child(tr!(format!("↑ {v}"), format!("↑ {v}")))
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_page(Page::Updates, cx)),
                            )
                    }))
                    .into_any_element()
            }
        });

        let play_enabled = !zero || (has_game && self.update.is_none());
        let play = big_button(
            "play",
            IconName::Play,
            tr!("PLAY", "ИГРАТЬ"),
            play_enabled,
            palette,
        )
        .w_full()
        .when(play_enabled, |d| {
            d.on_click(cx.listener(|this, _, _, cx| this.play(None, cx)))
        });

        v_flex()
            .p_3()
            .gap_2p5()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        v_flex()
                            .items_start()
                            .gap_0p5()
                            .child(client_menu)
                            .children(status),
                    )
                    .when_some(dir, |d, dir| {
                        let open = dir.clone();
                        d.child(
                            Button::new("game-menu")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Ellipsis)
                                .tooltip(dir.display().to_string())
                                .dropdown_menu(move |menu, _, _| {
                                    let open = open.clone();
                                    let w = weak.clone();
                                    let restore = weak.clone();
                                    menu.item(
                                        PopupMenuItem::new(tr!(
                                            "Open the game's folder",
                                            "Открыть папку игры"
                                        ))
                                        .on_click(
                                            move |_, _, _| {
                                                crate::win::shell_open(&open);
                                            },
                                        ),
                                    )
                                    .item(
                                        PopupMenuItem::new(tr!(
                                            "Change the folder…",
                                            "Сменить папку…"
                                        ))
                                        .on_click(
                                            move |_, _, cx| {
                                                w.update(cx, |this, cx| this.choose_game_dir(cx))
                                                    .ok();
                                            },
                                        ),
                                    )
                                    .when(has_game, |menu| {
                                        let (add, replace) = (weak.clone(), weak.clone());
                                        menu.separator()
                                            .item(
                                                PopupMenuItem::new(tr!(
                                                    "Take configs and demos from Quake Live",
                                                    "Забрать конфиги и демки из Quake Live"
                                                ))
                                                .on_click(move |_, _, cx| {
                                                    add.update(cx, |this, cx| {
                                                        this.import_quake_live(false, cx)
                                                    })
                                                    .ok();
                                                }),
                                            )
                                            .item(
                                                PopupMenuItem::new(tr!(
                                                    "Replace configs with those of Quake Live…",
                                                    "Заменить конфиги на конфиги Quake Live…"
                                                ))
                                                .on_click(move |_, window, cx| {
                                                    QzApp::confirm_import(
                                                        replace.clone(),
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                            )
                                    })
                                    .when_some(
                                        restorable.clone(),
                                        |menu, version| {
                                            menu.separator().item(
                                                PopupMenuItem::new(tr!(
                                                    "Restore the installation…",
                                                    "Восстановить установку…"
                                                ))
                                                .on_click(move |_, window, cx| {
                                                    QzApp::confirm_restore(
                                                        restore.clone(),
                                                        version.clone(),
                                                        window,
                                                        cx,
                                                    )
                                                }),
                                            )
                                        },
                                    )
                                }),
                        )
                    }),
            )
            .when(lacking, |d| {
                let label = match installing {
                    Some(share) => {
                        let share = share.map(|s| format!(" {:.0} %", s * 100.0));
                        let share = share.unwrap_or_default();
                        tr!(
                            format!("Installing…{share}"),
                            format!("Установка…{share}")
                        )
                    }
                    None => tr!("Install…", "Установить…").to_owned(),
                };
                d.child(
                    Button::new("open-setup")
                        .primary()
                        .icon(IconName::Download)
                        .label(label)
                        .on_click(cx.listener(|this, _, _, cx| this.open_setup(cx))),
                )
            })
            .children(copying.map(|share| {
                let share = share.map(|s| format!(" {:.0} %", s * 100.0));
                let share = share.unwrap_or_default();
                div().text_xs().text_color(palette.ink2).child(tr!(
                    format!("Connecting pak00.pk3 of Quake Live…{share}"),
                    format!("Подключение pak00.pk3 из Quake Live…{share}")
                ))
            }))
            .when_some(broken, |d, version| {
                d.child(div().text_xs().text_color(palette.warn).child(tr!(
                    "The game's program is missing in bin: an antivirus may have removed it",
                    "В bin нет программы игры: её мог удалить антивирус"
                )))
                .child(
                    Button::new("restore-game")
                        .small()
                        .outline()
                        .icon(IconName::Wrench)
                        .label(tr!("Restore…", "Восстановить…"))
                        .on_click(cx.listener(move |_, _, window, cx| {
                            let app = cx.entity().downgrade();
                            Self::confirm_restore(app, version.clone(), window, cx);
                        })),
                )
            })
            .when(missing_data && copying.is_none(), |d| {
                d.child(div().text_xs().text_color(palette.warn).child(tr!(
                    "pak00.pk3 of Quake Live is missing in baseqz",
                    "В baseqz нет pak00.pk3 из Quake Live"
                )))
                .when(self.update.is_none(), |d| {
                    d.child(
                        Button::new("connect-data")
                            .small()
                            .outline()
                            .icon(IconName::Link)
                            .label(tr!("Connect from Steam", "Подключить из Steam"))
                            .tooltip(tr!(
                                "Finds Quake Live in the Steam libraries and links its pak00.pk3 (copies it from another drive, about 1 GB)",
                                "Находит Quake Live в библиотеках Steam и подключает её pak00.pk3 ссылкой (с другого диска — копией, около 1 ГБ)"
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.connect_data(true, cx))),
                    )
                    .child(
                        Button::new("choose-data")
                            .small()
                            .outline()
                            .icon(IconName::FolderOpen)
                            .label(tr!("Choose a file…", "Выбрать файл…"))
                            .tooltip(tr!(
                                "Takes pak00.pk3 of Quake Live from another place: a copy, another computer's folder, an installation without Steam",
                                "Берёт pak00.pk3 из Quake Live из другого места: копию, папку с другого компьютера, установку без Steam"
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.choose_data(cx))),
                    )
                })
            })
            .when(zero, |d| {
                d.child(
                    h_flex()
                        .gap_1()
                        .p_0p5()
                        .rounded(px(7.))
                        .bg(palette.hover)
                        .child(renderer_button("vulkan", "Vulkan", Renderer::Vulkan, cx))
                        .child(renderer_button("opengl", "OpenGL", Renderer::OpenGl, cx)),
                )
            })
            .child(play)
    }
}

/// Before the window closes: saves the settings, its place with them, and
/// asks about a running game update (closing would cut its unpacking off,
/// leaving the game half replaced) and an edited config. False when asked:
/// the answer then closes it.
fn may_close(weak: &WeakEntity<QzApp>, window: &mut Window, cx: &mut App) -> bool {
    let placement = placement(window);
    let (updating, dirty, name) = weak
        .update(cx, |app, _| {
            app.prefs.window = Some(placement);
            app.prefs.save();
            // Copying Quake Live's data is safe to cut off: the next
            // start begins it again.
            let updating = app.update.as_ref().is_some_and(|t| {
                matches!(t.job, Job::Install { .. }) && !matches!(t.progress, Progress::Data { .. })
            });
            (updating, app.config_dirty, app.config_name())
        })
        .unwrap_or_default();
    if updating || dirty {
        // Where the question can be seen.
        crate::tray::show();
    }
    let close = move |weak: WeakEntity<QzApp>, window: &mut Window, cx: &mut App| {
        if dirty {
            QzApp::ask_save_config(weak, name.clone(), window, cx, |window, _| {
                window.remove_window()
            });
        } else {
            window.remove_window();
        }
    };
    if updating {
        let weak = weak.clone();
        let close = Rc::new(close);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (weak, close) = (weak.clone(), close.clone());
            alert
                .title(tr!("Quake Zero is being updated", "Идёт обновление Quake Zero"))
                .description(tr!(
                    "Closing the launcher stops the update; cut off while it unpacks, it leaves the game half replaced until it is run again.",
                    "Закрытие лаунчера прервёт обновление; прерванное во время распаковки, оно оставит игру наполовину обновлённой, пока его не запустят снова."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Close anyway", "Всё равно закрыть"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    weak.update(cx, |app, _| {
                        if let Some(task) = &app.update {
                            task.cancel
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    })
                    .ok();
                    // After this dialog has closed.
                    let (weak, close) = (weak.clone(), close.clone());
                    window.defer(cx, move |window, cx| close(weak, window, cx));
                    true
                })
        });
        return false;
    }
    if dirty {
        close(weak.clone(), window, cx);
    }
    !dirty
}

/// The window's place, for the next start.
fn placement(window: &Window) -> Placement {
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(b) => (b, crate::tray::returns_maximized()),
        WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
    };
    Placement {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        maximized,
    }
}

/// The button of the one thing the screen is for: Play, Install.
pub fn big_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    enabled: bool,
    palette: &Palette,
) -> Stateful<Div> {
    h_flex()
        .id(id)
        .h(sc(46.))
        .justify_center()
        .gap_2()
        .rounded(px(9.))
        .text_color(if enabled {
            palette.on_accent
        } else {
            gpui_kit::white()
        })
        .font_weight(FontWeight::BOLD)
        .text_size(px(16.))
        .when(enabled, |d| {
            d.cursor_pointer()
                .bg(linear_gradient(
                    100.,
                    linear_color_stop(palette.accent, 0.),
                    linear_color_stop(palette.accent2, 1.),
                ))
                .shadow_md()
                .hover(|d| d.opacity(0.92))
                .active(|d| d.opacity(0.8))
        })
        .when(!enabled, |d| d.bg(palette.idle.opacity(0.35)))
        .child(gpui_kit::component::Icon::new(icon).size(px(18.)))
        .child(label)
}

impl Render for QzApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        for note in self.notices.drain(..) {
            window.push_notification(note, cx);
        }
        self.update_title(window);
        if std::mem::take(&mut self.focus_first) {
            window.focus(&self.focus, cx);
        }
        if self.notes_find.is_some() && self.prefs.page != Page::Updates {
            self.close_notes_find(window, cx);
        }
        // A downloaded launcher update closes the window, but not under a
        // game update, which would be cut off.
        if self.update.is_none()
            && let Some(file) = self.launcher.take_install_request()
        {
            cx.defer_in(window, move |this, window, cx| {
                this.install_launcher_update(file, window, cx)
            });
        }
        let font_family = cx.theme().font_family.clone();

        let setup = self.shows_setup();
        let page: AnyElement = match self.prefs.page {
            _ if setup => self.render_setup(&palette, cx).into_any_element(),
            Page::Servers => self.render_servers(&palette, window, cx).into_any_element(),
            Page::Updates => self.render_updates(&palette, cx).into_any_element(),
            Page::Demos => self.render_demos(&palette, cx).into_any_element(),
            Page::Configs => self.render_configs(&palette, window, cx).into_any_element(),
            Page::Matches => self.render_matches(&palette, window, cx).into_any_element(),
        };

        v_flex()
            .id("qz-root")
            .track_focus(&self.focus)
            .key_context(crate::page_keys(self.prefs.page))
            .size_full()
            .bg(cx.theme().background)
            .text_color(palette.ink)
            .font_family(font_family)
            .on_action(cx.listener(|this, _: &About, window, cx| this.open_about(window, cx)))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)),
            )
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.refresh_page(cx)))
            .when(self.prefs.page == Page::Servers && !setup, |root| {
                root.capture_action(cx.listener(|this, _: &Search, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    if this.showing_full_console() {
                        this.open_console_find(window, cx);
                    } else {
                        this.server_search.update(cx, |input, cx| {
                            input.focus(window, cx);
                            input.select_all(window, cx);
                        });
                    }
                    cx.stop_propagation();
                }))
            })
            .when(self.prefs.page == Page::Updates && !setup, |root| {
                root.capture_action(cx.listener(|this, _: &Search, window, cx| {
                    if !window.has_active_dialog(cx) {
                        this.open_notes_find(window, cx);
                        cx.stop_propagation();
                    }
                }))
            })
            .when(self.prefs.page == Page::Configs && !setup, |root| {
                root.capture_action(cx.listener(|this, _: &Search, _, cx| {
                    if this.find_in_config(cx) {
                        cx.stop_propagation();
                    }
                }))
                .on_action(cx.listener(|this, _: &FindCommand, window, cx| {
                    this.open_command_finder(window, cx);
                }))
            })
            .when(self.notes_find.is_some(), |root| {
                root.capture_action(cx.listener(|this, _: &Escape, window, cx| {
                    this.close_notes_find(window, cx);
                    cx.stop_propagation();
                }))
            })
            .on_action(cx.listener(|this, _: &ClearConsole, _, cx| {
                if this.prefs.page == Page::Servers {
                    this.clear_console(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleComment, window, cx| {
                if this.prefs.page == Page::Configs && this.config_editing {
                    this.toggle_config_comment(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SaveConfig, _, cx| {
                if this.prefs.page == Page::Configs {
                    this.save_config(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &GoServers, _, cx| this.set_page(Page::Servers, cx)))
            .on_action(cx.listener(|this, _: &GoUpdates, _, cx| this.set_page(Page::Updates, cx)))
            .on_action(cx.listener(|this, _: &GoDemos, _, cx| this.set_page(Page::Demos, cx)))
            .on_action(cx.listener(|this, _: &GoConfigs, _, cx| this.set_page(Page::Configs, cx)))
            .on_action(cx.listener(|this, _: &GoMatches, _, cx| this.set_page(Page::Matches, cx)))
            .child(self.render_title_bar(&palette, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .pt_1()
                    .pb_3()
                    .gap_3()
                    .when(!setup, |d| d.child(self.render_nav(&palette, cx)))
                    .child(div().flex_1().min_w_0().h_full().child(page)),
            )
    }
}
