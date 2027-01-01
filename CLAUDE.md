# CLAUDE.md

Guidance for Claude Code in this repository. The details are in `docs/dev/`; read the part that concerns the task before starting it, and keep it current when the code changes.

## Project

QZ Launcher: a Windows launcher for [Quake Zero](https://github.com/foressssst/quakezero) (a Quake Live client) on GPUI through `gpui-kit`, in the manner of `../ql_console_gpui` (drawn title bar, cards on a layered background). Five pages: the server list, client updates with release notes, demos, configs, the reports of matches. Priorities: an instant window (nothing slow before the first frame; all network and disk scans on threads), a clean look, no third-party services: there is no Quake Club integration and none is to be added. The one exception, asked for by the user, is the player's own rating from qlstats.net (`qlstats.rs`): off by default, and only the player's own account is asked about.

Names: "Quake Zero Launcher" in full where there is room (`FULL_NAME`: the window's title bar and title, About), "QZ Launcher" otherwise (`APP_NAME`: installer, `%APPDATA%\QZ Launcher`, release files `QZ_Launcher_<ver>_…`, messages) and `qz_launcher` (package, exe, repository `Fan4Metal/qz_launcher`, portable file `qz_launcher.json`). README.md and README.ru.md are mirrors and change together, with the code they describe.

## Where the details are

- `docs/dev/architecture.md`: every module, what it does and why, the formats and the traps. Read a module's entry before changing it; update the entry with the change.
- `docs/dev/testing.md`: the rarer commands (ignored tests, command line modes, rebuilding the assets) and how the README screenshot is made.

Map: `main.rs` (keys, window, CLI modes), `instance.rs` (one window per copy), `tray.rs` (the icon in the tray), `app.rs` (`QzApp`, all state), the pages `servers_page.rs`, `updates_page.rs`, `files_pages.rs`, `setup.rs` (shown instead of them while the game is not installed); servers: `steam.rs`, `a2s.rs`, `servers.rs`, `geo.rs`, `flags.rs`, `friends.rs` (the players marked with a star); own servers and RCON: `console.rs`, `my_servers.rs`, `server_form.rs`, `player_menu.rs`, `rcon/`; the player's rating: `qlstats.rs` (the site, the history), `rating.rs` (the card, the window); matches played: `matches.rs` (the game's reports), `matches_page.rs`, `match_stats.rs` and `match_stats_page.rs` (the summary), `match_demos.rs` (which demo holds which match); updates: `releases.rs`, `notes_find.rs` (the notes' text and its search, with the shared `find_bar.rs`), `update.rs` (the game), `signature.rs` (whether a release is its authors'), `self_update.rs` (the launcher), `failure.rs` (their errors); the game and its files: `game.rs`, `game_data.rs` (Quake Live's `pak00.pk3`), `import.rs` (its configs and demos), `files.rs`; configs: `cvars.rs`, `config_editor.rs`, `command_finder.rs` (the search of the game's commands), `editor.rs` (external editors), `history.rs`, `config_history.rs`; `settings.rs`, `settings_view.rs`, `i18n.rs` (`tr!`), `scheme.rs`, `theme.rs`, `about.rs`, `licenses.rs`, `icon.rs`, `win.rs`.

## Commands

```
cargo build                    # debug, with a console; RUST_LOG=qz_launcher=debug for the log
cargo test                     # unit tests
cargo clippy --all-targets     # must stay warning-free
cargo fmt
python tools/make_release.py --no-tests --install     # installer + portable zip into dist\, installs over the installed copy
python tools/notices.py                               # rewrites licenses/THIRD_PARTY_NOTICES.txt (after the dependencies change; a test fails until then)
```

In the Bash tool `cargo` may not be on PATH: `export PATH="$HOME/.cargo/bin:$PATH"`. A running exe locks the link: close it first (`make_release.py` closes the one it builds over). Kaspersky sometimes deletes a freshly built build script ("could not execute process … build_script_build (never executed)"): the `target` folder is in its exclusions on the user's machine; do not retry in a loop.

## GPUI notes

- Rows of a `uniform_list` need `.w_full()`, and fixed-width cells `.flex_none()`, or the columns drift from the header.
- Controls in the `TitleBar` must `.occlude()` (it is a drag area).
- Rust 2024: render helpers taking `&mut self` return `impl IntoElement + use<>`.
- Code that runs inside an entity's own update (a `cx.listener` of its view, its `update` closure) must not `read` or `update` that entity again, also not through a `WeakEntity`: GPUI panics "cannot read … while it is already being updated". Pass the values in (`ask_save_config` takes the file name).
- No Shell call or modal dialog on the main thread: it dispatches GPUI's tasks while it waits and ends the program (`RefCell already borrowed`). Use `win::shell_open`, `show_in_folder` or `work` (`architecture.md`, "GPUI traps").
- A test module must not `use super::*` where that brings in gpui_kit's glob: its `test` attribute shadows the standard one.
- Icons are Lucide names in CamelCase (`gpui_kit::assets::IconName`, the whole catalog via `AllAssets`); `trash-2` and `history` do not exist.

## Conventions

- Every user-visible string goes through `tr!("English", "Русский")`; logs and technical errors stay English.
- GPUI keeps nothing between runs by itself (no memory as in egui): a choice the user expects back (page, tab, sort, filters, theme, font, window) is a field of `Prefs` with a default, set and saved where it changes.
- HTTPS goes through `win.rs` (WinHTTP): the user's TLS is intercepted by an antivirus, so rustls-based clients fail.
- Steam's `loginusers.vdf` is not to be read: account stealers do that, and the user's antivirus killed a build that did (`qlstats::accounts` takes the SteamID from elsewhere).
- The passwords in `my_servers.json` are in the clear: they never go into `settings.json` or the log.
- Connecting to a real server is the user's to do: test with the fake servers of the tests, or a local one.
- Version from `Cargo.toml`; a `-dev` version gets `git describe` appended by `build.rs`.
- Commits end with a `Co-Authored-By:` trailer naming the Claude model doing the work.
- The game is at `E:\Games\quakezero` on the user's machine, with hand-patched files (a Cyrillic font: `*.cyrfont`, `*.orig` beside `pak01.pk3`, `qzbin.pk3` and the renderer DLLs). Never run an update against it without the user's go-ahead: it overwrites those files.
- A test run does not ask the servers by itself: a debug build never does at start, a release build does not with `QZ_LAUNCHER_NO_SCAN=1` in its environment; set it for every test copy, and press F5 only where the check is about the servers.
- GUI checks: a launched window takes the focus; warn the user first, and close test windows with `taskkill /PID` without `/F` (WM_CLOSE saves the settings).
