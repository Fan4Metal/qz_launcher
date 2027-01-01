//! QZ Launcher: a launcher for Quake Zero on GPUI. The server list (from the
//! running Steam client, with A2S for favourites), client updates with their
//! release notes, the demos and the configs of the game.

// The release build has no console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
#[allow(dead_code)]
mod i18n;
mod a2s;
mod about;
mod alert_sound;
mod app;
mod command_finder;
mod config_editor;
mod config_history;
mod console;
mod cvars;
mod editor;
mod failure;
mod files;
mod files_pages;
mod find_bar;
mod flags;
mod friends;
mod game;
mod game_data;
mod geo;
mod history;
mod icon;
mod import;
mod instance;
mod licenses;
mod match_demos;
mod match_stats;
mod match_stats_page;
mod matches;
mod matches_page;
mod my_servers;
mod notes_find;
mod player_menu;
mod qlstats;
mod rating;
mod rcon;
mod releases;
mod scheme;
mod self_update;
mod server_form;
mod servers;
mod servers_page;
mod settings;
mod settings_view;
mod setup;
mod signature;
mod steam;
mod theme;
mod tray;
mod update;
mod updates_page;
mod win;

use std::io::Write as _;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

/// The short name: settings folder, installer, release files, messages.
pub const APP_NAME: &str = "QZ Launcher";
/// Must match the notification registration and shortcuts in tools/setup.iss.
const APP_USER_MODEL_ID: &str = "Fan4Metal.QZLauncher";
/// The name in full, where there is room for it: the window's title and
/// About.
pub const FULL_NAME: &str = "Quake Zero Launcher";
pub const VERSION: &str = env!("APP_VERSION");

actions!(
    qz,
    [
        About,
        OpenSettings,
        Refresh,
        GoServers,
        GoUpdates,
        GoDemos,
        GoConfigs,
        GoMatches,
        SaveConfig,
        ToggleComment,
        FindCommand,
        ClearConsole,
        SaveConsoleLog,
        CopyConsole
    ]
);

/// The key context of the app's view.
pub const CONTEXT: &str = "QzLauncher";
pub const SERVERS_CONTEXT: &str = "QzServers";
pub const UPDATES_CONTEXT: &str = "QzUpdates";
pub const CONFIGS_CONTEXT: &str = "QzConfigs";
/// An RCON console's output, where Ctrl+C copies the selection.
pub const CONSOLE_CONTEXT: &str = "QzConsole";
pub const FULL_CONSOLE_CONTEXT: &str = "QzFullConsole";

// The root owns focus before the user clicks into a list or console.
fn page_keys(page: settings::Page) -> KeyContext {
    let mut keys = KeyContext::default();
    keys.add(CONTEXT);
    match page {
        settings::Page::Servers => keys.add(SERVERS_CONTEXT),
        settings::Page::Updates => keys.add(UPDATES_CONTEXT),
        settings::Page::Configs => keys.add(CONFIGS_CONTEXT),
        _ => {}
    }
    keys
}

fn launcher_keys() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("f1", About, Some(CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, Some(CONTEXT)),
        KeyBinding::new("f5", Refresh, Some(CONTEXT)),
        KeyBinding::new("ctrl-s", SaveConfig, Some(CONTEXT)),
        KeyBinding::new("ctrl-/", ToggleComment, Some(CONTEXT)),
        KeyBinding::new("ctrl-l", ClearConsole, Some(CONTEXT)),
        KeyBinding::new("ctrl-c", CopyConsole, Some(CONSOLE_CONTEXT)),
        KeyBinding::new("ctrl-s", SaveConsoleLog, Some(FULL_CONSOLE_CONTEXT)),
        KeyBinding::new(
            "ctrl-f",
            gpui_kit::component::input::Search,
            Some(SERVERS_CONTEXT),
        ),
        KeyBinding::new(
            "ctrl-f",
            gpui_kit::component::input::Search,
            Some(UPDATES_CONTEXT),
        ),
        KeyBinding::new(
            "ctrl-f",
            gpui_kit::component::input::Search,
            Some(CONFIGS_CONTEXT),
        ),
        KeyBinding::new("ctrl-shift-f", FindCommand, Some(CONFIGS_CONTEXT)),
        KeyBinding::new(
            "escape",
            gpui_kit::component::input::Escape,
            Some(FULL_CONSOLE_CONTEXT),
        ),
        KeyBinding::new(
            "escape",
            gpui_kit::component::input::Escape,
            Some(UPDATES_CONTEXT),
        ),
        // The editor has no key of its own for its completion menu.
        KeyBinding::new(
            "ctrl-space",
            gpui_kit::component::input::ShowCompletions,
            Some("Input"),
        ),
        KeyBinding::new("ctrl-1", GoServers, Some(CONTEXT)),
        KeyBinding::new("ctrl-2", GoUpdates, Some(CONTEXT)),
        KeyBinding::new("ctrl-3", GoDemos, Some(CONTEXT)),
        KeyBinding::new("ctrl-4", GoConfigs, Some(CONTEXT)),
        KeyBinding::new("ctrl-5", GoMatches, Some(CONTEXT)),
    ]
}

/// `--servers [favorites]`: prints a Steam server list, to check it
/// without the window.
fn print_servers(list: steam::List) {
    let t = std::time::Instant::now();
    steam::query(list, |event| {
        let _ = match event {
            steam::Event::Server(s) => writeln!(
                std::io::stdout(),
                "{:>6} ms  {:21} q{:5} {:2}/{:2} b{} {:12} {:20} [{}] {}",
                t.elapsed().as_millis(),
                s.addr.to_string(),
                s.query_port,
                s.players,
                s.max_players,
                s.bots,
                s.map,
                s.game,
                s.tags,
                s.plain_name()
            ),
            steam::Event::Done { count } => {
                writeln!(std::io::stdout(), "done: {count} in {:?}", t.elapsed())
            }
            steam::Event::Failed(e) => writeln!(std::io::stdout(), "failed: {e}"),
        };
    });
}

/// With `panic = "abort"` and no console the window would just vanish: say
/// what happened in a message box first.
fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        let what = info.payload_as_str().unwrap_or("unknown error").to_owned();
        let place = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        win::error_box(
            APP_NAME,
            &tr!(
                format!("{APP_NAME} has stopped because of an error:\n\n{what}\n{place}"),
                format!("{APP_NAME} остановлен из-за ошибки:\n\n{what}\n{place}")
            ),
        );
    }));
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match args.first().map(String::as_str) {
        Some("--servers") => {
            win::attach_parent_console();
            let list = match args.get(1).map(String::as_str) {
                Some("favorites") => steam::List::Favorites,
                _ => steam::List::Internet,
            };
            print_servers(list);
            return;
        }
        Some("--version") => {
            win::attach_parent_console();
            let _ = writeln!(std::io::stdout(), "{APP_NAME} {VERSION}");
            return;
        }
        // The installer's task "check for updates" (tools/setup.iss).
        Some("--updates") => {
            let on = match args.get(1).map(String::as_str) {
                Some("on") => true,
                Some("off") => false,
                _ => {
                    win::attach_parent_console();
                    let _ = writeln!(std::io::stderr(), "usage: qz_launcher --updates on|off");
                    std::process::exit(2);
                }
            };
            let mut prefs = settings::Prefs::load();
            prefs.check_updates = on;
            prefs.save();
            return;
        }
        _ => {}
    }
    if instance::runs_already() {
        return;
    }

    let prefs = settings::Prefs::load();
    i18n::set_lang(prefs.lang().resolve());
    theme::set_font_size(prefs.font_size);
    install_panic_hook();

    gpui_kit::application()
        // The whole Lucide catalog: the default set lacks some icons used here.
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            cx.set_app_identity(APP_USER_MODEL_ID, APP_NAME);
            if settings::location().portable
                && let Some(dir) = settings::location().dir()
                && let Err(e) = win::portable_notification_icon(dir)
            {
                log::warn!("notification icon: {e}");
            }
            gpui_kit::init(cx);
            cx.bind_keys(launcher_keys());

            let bounds = match prefs.window {
                Some(p) if p.width >= 900.0 && p.height >= 560.0 => {
                    let b = Bounds::new(
                        point(px(p.x), px(p.y)),
                        gpui_kit::size(px(p.width), px(p.height)),
                    );
                    if p.maximized {
                        WindowBounds::Maximized(b)
                    } else {
                        WindowBounds::Windowed(b)
                    }
                }
                _ => WindowBounds::centered(None, size(px(1240.), px(780.)), cx),
            };
            let options = WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(gpui_kit::size(px(900.), px(560.))),
                app_id: Some(APP_NAME.into()),
                ..TitleBar::window_options()
            };
            // The window is the app: closing it ends the run.
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    tray::remove();
                    cx.quit();
                }
            })
            .detach();
            gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| app::QzApp::new(prefs, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

#[cfg(test)]
mod tests {
    use super::{CONSOLE_CONTEXT, FULL_CONSOLE_CONTEXT, launcher_keys, page_keys, settings::Page};
    use gpui_kit::{KeyContext, Keymap, Keystroke};

    #[test]
    fn notification_identity_matches_the_installer() {
        let setup = include_str!("../tools/setup.iss");
        let id = format!(r#"#define MyAppUserModelID "{}""#, super::APP_USER_MODEL_ID);
        assert!(setup.lines().any(|line| line.trim() == id));
        assert!(setup.lines().any(|line| {
            line.contains(r"AppUserModelId\{#MyAppUserModelID}")
                && line.contains(r#"ValueName: "IconUri""#)
                && line.contains(r"{app}\images\icon.png")
        }));
    }

    #[test]
    fn find_is_bound_on_the_pages_with_a_search_with_or_without_console_focus() {
        let keymap = Keymap::new(launcher_keys());
        let find = [Keystroke::parse("ctrl-f").unwrap()];
        let bound =
            |contexts: &[KeyContext]| !keymap.bindings_for_input(&find, contexts).0.is_empty();
        for page in Page::ALL {
            let searched = matches!(page, Page::Servers | Page::Updates | Page::Configs);
            assert_eq!(bound(&[page_keys(page)]), searched);
        }
        for child in ["Input", CONSOLE_CONTEXT, FULL_CONSOLE_CONTEXT] {
            assert!(bound(&[
                page_keys(Page::Servers),
                KeyContext::parse(child).unwrap()
            ]));
        }
    }
}
