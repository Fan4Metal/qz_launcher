# CLAUDE.md

Guidance for Claude Code in this repository.

## Project

QZ Launcher: a Windows launcher for [Quake Zero](https://github.com/foressssst/quakezero) (a Quake Live client) on GPUI through `gpui-kit`, in the manner of `../ql_console_gpui` (drawn title bar, cards on a layered background). Four pages: the server list, client updates with release notes, demos, configs. Priorities: an instant window (nothing slow before the first frame; all network and disk scans on threads), a clean look, no third-party services: there is no Quake Club integration and none is to be added.

Two names: "QZ Launcher" (window, About, installer, `%APPDATA%\QZ Launcher`, release files `QZ_Launcher_<ver>_…`) and `qz_launcher` (package, exe, repository `Fan4Metal/qz_launcher`, portable file `qz_launcher.json`). README.md and README.ru.md are mirrors and change together, with the code they describe.

## Commands

```
cargo build                    # debug, with a console; RUST_LOG=qz_launcher=debug for the log
cargo test                     # unit tests
cargo test fetches_the_list -- --ignored   # asks GitHub for the releases (network)
cargo test icon_sheet -- --ignored         # draws the icon's sizes into a PNG sheet
cargo clippy --all-targets     # must stay warning-free
cargo fmt
target\debug\qz_launcher.exe --servers [favorites]   # Steam's list on the console (Steam running)
python tools/make_release.py --no-tests --install     # installer + portable zip into dist\, installs over the installed copy
python tools/geoip.py                                 # rebuilds assets/geoip.bin from DB-IP (now and then)
python tools/flags.py                                 # rebuilds assets/flags.bin from flagcdn (after geoip.py adds a code)
python tools/cvars.py [--source <quakezero checkout>] # rebuilds assets/cvars.txt from the game's source (after a release)
```

In the Bash tool `cargo` may not be on PATH: `export PATH="$HOME/.cargo/bin:$PATH"`. A running exe locks the link: close it first (`make_release.py` closes the one it builds over). Kaspersky sometimes deletes a freshly built build script ("could not execute process … build_script_build (never executed)"): the `target` folder is in its exclusions on the user's machine; do not retry in a loop.

## Architecture

- **`main.rs`**: actions and keys (`F1` About, `Ctrl+,` Settings, `F5` refresh, `Ctrl+1..4` pages, in the `QzLauncher` context; the root view takes the focus in its first frame), the window from the saved placement, the panic hook (`win::error_box`), CLI modes `--servers`, `--version`.
- **`app.rs`**: `QzApp`, all state. Background work runs on threads (`work`) and sends `Msg` over a `smol` channel; one task takes them in batches on the main thread (`take`). Notifications are queued and pushed during render. Navigation and the game's card (version, update pill, folder menu, Vulkan/OpenGL, Play) live here; the pages are `impl QzApp` blocks in `servers_page.rs`, `updates_page.rs`, `files_pages.rs`.
- **`steam.rs`**: the server list. Valve's UDP master (`hl2master.steampowered.com`) no longer resolves, so the list comes from the running Steam client: `steamclient64.dll` from `HKCU\Software\Valve\Steam\SteamPath`, loaded with `LOAD_WITH_ALTERED_SEARCH_PATH`; `CreateInterface("SteamClient017")` → `CreateSteamPipe` → `ConnectToGlobalUser` → `GetISteamMatchmakingServers("SteamMatchMakingServers002")` → `RequestInternetServerList(282440)` with our own response object (a C++ vtable of three callbacks). The loop must call `ISteamClient::RunFrame` (vtable 19), or no callback ever comes. `GameServerItem` is `repr(C)`, 376 bytes (a test checks it). Steam prints "Don't know our AppID" lines and, at exit of the CLI mode, "Illegal termination of worker thread": harmless.
- **`a2s.rs`**: `A2S_INFO` and `A2S_PLAYER` with the challenge, for favourites (Steam may not list them) and the chosen server's players.
- **`servers.rs`**: `Server` (Steam counts bots among `players`; `humans()` subtracts them), `Mode` from the game description and tags, `Filter` (modes, countries, flags, search), `SortKey`, `strip_colors`, `parse_addr` (port 27960 by default).
- **`geo.rs`**: the country of an IPv4 address by binary search over `assets/geoip.bin` (DB-IP IP to Country Lite, CC BY 4.0: about 367 000 ranges, 1.8 MB, embedded with `include_bytes!`, nothing decoded at start). `python tools/geoip.py` rebuilds it from DB-IP's current month; the layout is in that script. Quake Club used to give the country, Steam does not, and no online lookup is to be added. The licence asks for credit: About and the READMEs carry `IP Geolocation by DB-IP`. Names of the countries in English and Russian are in `geo::NAMES` (a test checks that every code of the table has one).
- **`flags.rs`**: the flags of `assets/flags.bin` (flagcdn's 48×36 PNGs for every code of the geoip table, 268 KB, embedded; a test checks that each code has one), each made into an `Image` once and shown with `flags::flag(country, height)`: in the country chips and menu, the Country column and the card. The list drops its Map column and the country codes when it is narrower than `sc(720)` (`servers_compact`, worked out from the window's width while drawing), or the names would shrink to a few letters beside the card. The country chips are as many as fit in one line of that width (`servers_width`, 3 to 10).
- **`releases.rs`**: releases from the GitHub API (`foressssst/quakezero`), falling back to the R2 mirror `pub-ad23407a3c15497799842a38688c8ab4.r2.dev/launcher/release-{beta,latest}.json` (newest only). Notes: the `notas-en.md`/`notas-ru.md` assets, else the body's `### English` part (the body is Spanish first). List and notes cached under `cache/`. Versions compare with a preview before its release; only 4.x is installable (3.x ships another archive layout).
- **`update.rs`**: `{R2}/v{ver}/files.txt` (`name size sha256`) → `quakezero-windows-x64.zip` streamed into `<game>\qz_launcher-download.part` with size and SHA-256 checked → refused while the game runs → unpacked with `enclosed_name`, each file written as `.qznew` then renamed (a locked target is renamed to `.old` first) → `launcher.toml` `version` set. The Ed25519 signature `files.txt.sig` is not checked: the key could not be found in the official launcher; documented in README.
- **`game.rs`**: the installation (`bin\quakezero[-vulkan].x86_64.exe`, the same binary, the name picks the renderer; `baseqz\`), `launcher.toml` of the official launcher (version, favourites), finding the folder, starting with `+connect`, `+demo`, `+exec` and `game_args`. The game must get `QUAKEZERO_LAUNCHER` in its environment: without it, it passes its command line to `quakezero-launcher.exe` and quits, so the official launcher opened instead of the game.
- **`files.rs`**: demos (`baseqz\demos\*.dm_<n>`), configs (`baseqz\*.cfg`, roles: `qzconfig.cfg` is rewritten by the game; `ConfigGroups` orders the page: autoexec pinned, own, the game's folded (`Prefs::game_configs_open`); `read_config`/`write_config` keep CRLF and the BOM, and lock a file over 1 MB or not UTF-8), Recycle Bin, sizes and local times.
- **`cvars.rs`**: the game's variables and commands from `assets/cvars.txt` (`tools/cvars.py` pulls it out of the source of `foressssst/quakezero`: the console help of `code/qcommon/cvar_help.c` and `cmd_help.c` plus `Cvar_SetHelp`/`Cmd_SetHelp`/`Cvar_SetDescription`, defaults, ranges and flags of every `Cvar_Get`/`Cvar_GetRange` and cvar table, names of every command; GPL-2.0, credited in the READMEs). Help keeps the game's marks (bytes 1–4) and becomes Markdown in `Entry::markdown`; `values()` reads the `0 = Hidden` lines.
- **`config_editor.rs`**: gpui-component's `EditorState` with our own `InputHighlighter` (no tree-sitter grammar: the whole text is scanned on each change, after the qlcfg extension's rules), a `CompletionProvider` (names by place: command, variable after `set`/`seta`…, key after `bind`, listed values after a variable; items carry a `text_edit` for the word) and a `HoverProvider`. Colours are the `highlight.syntax` part of `assets/theme.json` (`keyword` commands in violet, `variable` variables in amber, `constant` keys in teal, after the user's VS Code scheme; red is kept for the controls). A config opens read-only; **Edit** sets `config_editing`, **Save** saves and ends it, **Cancel** puts the file's text back; `Ctrl+/` (`ToggleComment`, in editing only) runs `toggle_comment` over the selection's lines and puts the result in with `set_selected_range` + `replace`, one undo step. The text reaches the editor in render (`config_pending`: `set_value` needs the window); `config_dirty` follows `InputEvent::Change`; an edited config is asked about (Save / Don't save / Cancel, a custom dialog footer) before another is chosen and when the window closes.
- **`win.rs`**: WinHTTP (`https_get`, `https_stream`: system certificates and proxy; the user's TLS is intercepted by an antivirus, so rustls-based clients fail), CNG SHA-256, Shell calls. **`settings.rs`**: `Prefs` (`#[serde(default)]`, written via `.tmp` + rename), portable `qz_launcher.json`. **`theme.rs`**: `assets/theme.json` (Quake Live's red on warm greys) and `Palette`, Quake colour codes, the font size: `apply` sets `Theme::font_size` (GPUI's rem follows it, so text and `px_*`/`gap_*` scale), and fixed sizes written in pixels go through `theme::sc(v)` (`v` at 14, scaled to the chosen size: 13–18, 15 by default). **`settings_view.rs`**: the Settings dialog in two groups, Interface (language, font size, theme) and Game (folder, `game_args`), a name and note on the left and the control on the right; the choices are its own segmented control (`segmented`); each change applied and saved at once; **`about.rs`**: About. **`icon.rs`**: the drawn icon, rendered by `build.rs`: a round red badge in the manner of Quake Live's with a white Qz, a thick round ring and inside it a z whose foot runs out of the ring to the lower right as a long blade, the Q's tail (after the user's sketch; a lightning z read as "Q3"). It is drawn to be its own and not the Quake emblem, an id Software trademark: no open crescent with a nail.

## GPUI notes

- Rows of a `uniform_list` need `.w_full()`, and fixed-width cells `.flex_none()`, or the columns drift from the header.
- Controls in the `TitleBar` must `.occlude()` (it is a drag area).
- Rust 2024: render helpers taking `&mut self` return `impl IntoElement + use<>`.
- Code that runs inside an entity's own update (a `cx.listener` of its view, its `update` closure) must not `read` or `update` that entity again, also not through a `WeakEntity`: GPUI panics "cannot read … while it is already being updated". Pass the values in (`ask_save_config` takes the file name).
- The favourite mark is `theme::q_mark`: the icon's Qz as inline SVG (`Icon::default().data`), coloured by the parent's text colour; the gap between ring and z is a mask of the z's outline stroked wider. An earlier plain ring with a 45° tail read as a magnifier.
- Icons are Lucide names in CamelCase (`gpui_kit::assets::IconName`, the whole catalog via `AllAssets`); `trash-2` and `history` do not exist.

## Conventions

- Every user-visible string goes through `tr!("English", "Русский")`; logs and technical errors stay English.
- GPUI keeps nothing between runs by itself (no memory as in egui): a choice the user expects back (page, tab, sort, filters, theme, font, window) is a field of `Prefs` with a default, set and saved where it changes.
- Version from `Cargo.toml`; a `-dev` version gets `git describe` appended by `build.rs`.
- Commits end with a `Co-Authored-By:` trailer naming the Claude model doing the work.
- The game is at `E:\Games\quakezero` on the user's machine, with hand-patched files (a Cyrillic font: `*.cyrfont`, `*.orig` beside `pak01.pk3`, `qzbin.pk3` and the renderer DLLs). Never run an update against it without the user's go-ahead: it overwrites those files.
- GUI checks: a launched window takes the focus; warn the user first, and close test windows with `taskkill /PID` without `/F` (WM_CLOSE saves the settings). Screenshots: `CopyFromScreen` of `DWMWA_EXTENDED_FRAME_BOUNDS` from a DPI-aware process. The README screenshot comes from a portable copy in a separate folder with `"language": "en", "theme": "light"`.
