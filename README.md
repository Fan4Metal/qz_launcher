<div align="center">

<img src="images/icon.png" width="128" height="128" alt="QZ Launcher icon">

<h1>QZ Launcher</h1>

<p>A fast launcher for Quake Zero: servers, client updates, demos and configs</p>

<a href="https://github.com/Fan4Metal/qz_launcher/releases"><img src="https://img.shields.io/github/v/release/Fan4Metal/qz_launcher?label=release" alt="Release"></a>
<img src="https://img.shields.io/badge/Windows-10%2B-0078D6" alt="Windows 10+">
<img src="https://img.shields.io/badge/Rust-GPUI-orange" alt="Rust, GPUI">
<a href="#license"><img src="https://img.shields.io/badge/license-MIT%20%2B%20GPL--2.0-blue" alt="MIT license, GPL-2.0 with the help texts of Quake Zero"></a>

<b>English</b> | <a href="README.ru.md">Русский</a>

</div>

QZ Launcher starts [Quake Zero](https://github.com/foressssst/quakezero) and keeps it up to date. The window opens at once and shows the Quake Live server list with the players of each server, the game's releases with their notes, the recorded demos and the configs of `baseqz`. The interface is built with [GPUI](https://www.gpui.rs/) and is available in English and Russian, in twelve dark and eight light colour themes.

![QZ Launcher: the server list with a server's card and its players](images/screenshot.png)

*Screenshot of version 0.5.0.*

![The launcher in use: filtering the servers, the release notes, the demos, editing a config, a match report, the dark theme](images/demo.webp)

*The pages in half a minute, recorded in version 0.6.2. The players' names in the match reports are made up.*

## Features

- **Server list** from the Steam client: name with Quake colours, mode, country with its flag, map, players with bots apart, ping. Search, filters by mode and by country, hiding empty, full and passworded servers, sorting by any column. See [Servers](#servers).
- **Favourites**, marked in the list with the red Qz of the icon and asked directly over UDP, so they are shown also when Steam does not list them. The official launcher's favourites are taken at the first start.
- **My servers**: the player's own servers, added with their RCON password, with an RCON console in the server's card and a large one in place of the list. See [My servers](#my-servers).
- **Server card** with the picture of the map (from the game's files), the players' names, scores and time on the server (`2 h 57 min`), the tags, and **Connect** (double-click a row does the same). Separate buttons copy the server name without colour codes and the `connect` command with the address. Choosing a server, or the refresh button beside its players, also updates its row in the list: the players, the map, the ping.
- **Client updates** with the release notes in English or Russian, stable releases or also previews ("experimental"), installing any 4.x version. See [Updates](#updates).
- **Demos**: watch, search, show in Explorer, move to the Recycle Bin. A demo of a match you have played shows its mode, map, length, server and your result, can be found by them, and leads to the match's report. Demos can start with options of their own (Settings → Game → Demos): in a window, with another renderer, with an extra command line such as `+exec demo.cfg`. The game would save those settings as the player's, so the launcher puts `qzconfig.cfg` and `repconfig.cfg` back when such a demo ends.
- **Configs**: an editor with the game's syntax, completion of its commands, variables, key names and values, and the help of each name under the pointer; a search through all the game's commands and variables; the history of each config with its changes and restoring an earlier version; copy, start the game with a config (`+exec`). See [Configs](#configs).
- **Choose a client** by clicking the game name above **Play**. Choose **Quake Zero** (Vulkan or OpenGL) or **Quake Live (Steam)**. The launcher remembers your choice for **Play**, **Connect** and double-clicking a server. When Quake Zero is already running, **Connect** takes it to the server without a restart, and **Play** shows its window. With Quake Zero selected, the icon beside a server's address lets you join through Steam once without changing the selection. Game updates, demos and configs belong to Quake Zero.
- **Matches**: the reports of the matches you have played in Quake Zero, with the players, the weapons and the course of each match. See [Matches](#matches).
- **Your rating** from [QLStats](https://qlstats.net) on a card above the game's, with its change and a chart; off by default. See [Rating](#rating).
- **Tray** (Settings → Interface → Tray, both off by default). **Close to the tray**: the window's close button leaves the launcher as an icon by the clock, where it goes on watching servers and your rating. **Only in the tray**: the launcher has no button on the taskbar, and minimizing its window puts it in the tray. A click on the icon brings the window back; its menu has **Play** and **Exit**.
- **Settings** (`Ctrl+,`), in five categories: **Interface** (the language, the font size: 13–18, 15 by default, the whole window scales with it; the light or dark mode, or that of Windows, and the colour theme of each: Quake, Black, Midnight, Graphite, Dimmed, Plum, Forest, Espresso, Lagoon, Lavender, Sage and Coral for the dark one, Quake, Frost, Sepia, Mint, Wisteria, Peach, Linen and Sky for the light one, each with an accent colour of its own; loading all servers at start, showing the **My servers** and recent servers tabs, the tray), **Notifications** (server alert sounds, the announcer's voice and volume), **Game** (its folder, the renderer, an extra command line; the demos' own options), **Rating** (your Elo from QLStats) and **Updates** (the update checks of the launcher and of the game, experimental versions of the game). **Reset** puts them back to their defaults, the game's folder aside.
- **Updates of the launcher itself**: a check once a day (if enabled), and a button in the title bar that installs a newer version and starts it again. See [Network and privacy](#network-and-privacy).

## Installation

The installer `QZ_Launcher_<version>_Setup.exe` needs no administrator rights and installs into `%LOCALAPPDATA%\Programs\QZ Launcher`. The portable archive `QZ_Launcher_<version>_portable.zip` holds the program and an empty `qz_launcher.json`: with that file next to the exe, the settings are kept in it instead of the user profile. Starting the launcher again while it runs shows the window already open; the installed and the portable copy can run side by side.

The installer offers the task "Check for launcher updates at start (once a day)"; it is checked at the first installation, and later installations take its state from the launcher's settings.

The program is not signed, so SmartScreen may warn about it at the first start ("More info" → "Run anyway").

At the first start the launcher looks for the game in the folder of the official launcher (which registers itself in Windows as the program for demos) and where it is usually installed (`%LOCALAPPDATA%\Programs\quakezero`, `<drive>:\Games\quakezero` and similar). Another folder is chosen from the **…** menu of the game's card.

When the game is not found, the launcher opens on its setup. It shows the version to install and the folder, on the drive of Quake Live (`<drive>:\Games\quakezero`, or `%LOCALAPPDATA%\Programs\quakezero` on the drive of the user profile and without Quake Live); **Choose…** takes another empty folder, or that of a Quake Zero you already have. The language and the colour theme can be chosen there too. **Install** does the rest. **Go to the launcher** leaves the setup, also during the installation; **Install…** on the game's card opens it again. Quake Zero also needs `pak00.pk3` of Quake Live, which its builds do not carry: when it is missing in `baseqz`, the launcher finds Quake Live in the Steam libraries and connects the file by itself, after an installation and at start. On the same drive it is a hard link, which takes no space; from another drive it is a copy of about 1 GB. If Quake Live is installed later, press **Connect from Steam** on the game's card; **Choose a file…** beside it takes `pak00.pk3` from any other place (a copy, a folder of another computer). The launcher checks that it is Quake Live's by what is in it, so its name does not matter.

A new installation, one without any config, also gets the player's configs, HUDs (the `ui` folder) and demos of Quake Live, those of the Steam account used last, unless **Take my configs and demos** is turned off in the setup. For an installation already there, the **…** menu of the card has **Take configs and demos from Quake Live**, which adds the missing ones, and **Replace configs with those of Quake Live…**, which keeps the present ones in the history. The files of Quake Live are not changed. Demos are copied, so they take as much space again.

## Servers

Sign in to Steam to load the full server list. Valve's public master server no longer answers, and the launcher does not use any third-party list. About 800 servers usually arrive in 10–15 seconds, with rows appearing as servers respond. With **Settings** → **Interface** → **Load all servers at start** off, press `F5` on **All** to load the full list. The launcher queries servers in **Favourites**, **My servers**, the recent ones and custom folders directly, even without Steam. In each of these lists, `F5` refreshes only its servers.

**Recent servers.** The tab with the clock lists the last 20 servers you connected to from the launcher, the latest first; it appears after the first one. The menu of a row there removes the server or clears the list. This tab and **My servers** can be hidden in **Settings** → **Interface**; their servers are kept.

**Connecting to an address.** Paste `1.2.3.4:27960`, a `connect 1.2.3.4:27960` command or a `steam://connect/…` link into the search box and press `Enter`, or click ▶ in it. A password in the command is not passed on.

**Server alerts.** Click the bell on a server's card or right-click the server and choose **Watch server**. **Every join** reports new players. **At least 4 players**, for example, alerts when the count rises from below four to four or more. It alerts again only after the count drops below four and reaches the threshold again. Bots are excluded. The bell tab lists watched servers. Choose **Off** in the same menu to stop watching a server.

The launcher remembers your choices and checks watched servers every 15 seconds by default while running. In **Settings → Notifications → Check interval**, choose 15 or 30 seconds, or 1, 2, 5 or 10 minutes for all watched servers. The first reply establishes the baseline. If a server withholds player names, only increases in the count are detectable. Short visits between checks can be missed. Alerts appear in Windows even when the launcher is in the foreground. Click an alert to open the server's card.

**Settings → Notifications** lets you choose a Quake Zero announcer voice and line, the Windows sound or silence. Click **Listen** to hear the selected sound or **Test notification** to also see the Windows banner. The default is **Fight!** in the standard voice. **Announcer volume** makes the clip quieter and plays it when you release the slider. The Windows sound follows the volume of Windows. Clips are read from your installed game. If a clip is unavailable, the launcher plays the Windows sound. Automatic sounds are suppressed during full-screen games and presentations when Windows reports them.

**Friends.** Point at a player in a server's card and click the star, or click the one beside a player's name in a match report. When a friend joins a watched server you are told so, whatever the rule of that server; with **Friends only** nothing else is reported. Friends are known by their nickname (colours and case aside), as servers do not tell the account; they are listed in **Settings → Notifications**.

**Server folders.** Right-click a server and choose **Folders → New folder…** to create a folder containing that server. Once you have a folder, an arrow appears next to **Servers** in the sidebar. Click the arrow to expand or collapse the list. Click a folder to open it or use **⋯** beside it to rename or delete it.

To add a server to one or more folders, right-click the server and check the folders in the **Folders** menu. Uncheck a folder to remove the server from it. You can also add a server to the open folder by typing its address in the search box and clicking **+** beside the box.

Drag a row to its new position or right-click a server and choose **Folders → Move up** or **Move down**. Each folder remembers its own order. Rows can be moved only in manual order. After sorting by a column, click the numbered list icon on the left of the table header to restore it. Rows hidden by a search keep their positions.

Steam counts bots among the players. The list shows the real players first and the bots with a robot icon; empty servers are dimmed. Some servers pass most of their bots off as players; for saved servers and the selected server, the launcher also counts the names that begin with `(Bot)`. The numbers on the mode and country filters count the servers with real players.

On the **All** tab, open **Filters → Maximum ping**. Choose 25, 50, 75, 80, 100 or 125 ms or enter a whole number from 1 to 125. A limit of 80 ms shows only servers with a measured ping of 80 ms or less. Click **×** beside the limit or choose **No limit** to clear the filter.

**Right-click a server row** to connect with the selected client, view or refresh the server, change its favourite status, or copy its name, address or `connect` command. For your own servers you can open the RCON console or edit the address and password. Other servers can be added to **My servers**.

**Reset all filters and search**, the funnel with an × next to the filters, clears the search, modes, countries, ping limit and all three visibility options. It keeps your tab, sort order and favourites.

The country row shows the countries with the most servers that have players, as many as fit in one line (up to ten); **More** lists every country of the list with its servers (and those with players), and **×** shows all countries again. Several modes and several countries can be chosen at once. The filters, the selected tab or folder and the sort column are kept between runs. The search also finds a country by its name. When the list is narrow (a small window with a server's card open), the map column is left out and the country is shown by its flag; the map is on the card.

<details><summary>Where the data comes from</summary>

- The list: `ISteamMatchmakingServers::RequestInternetServerList` of `steamclient64.dll` from the Steam folder, for Quake Live's app id 282440.
- Favourites, and the players of the chosen server: the A2S queries (`A2S_INFO`, `A2S_PLAYER`) sent to the server itself over UDP.
- The country: from the server's IP address, in the table of [DB-IP](https://db-ip.com) built into the program (IP to Country Lite, CC BY 4.0); no request is made for it. `tools/geoip.py` rebuilds the table from DB-IP's current month.
- The flags: PNG images of [flagcdn](https://flagcdn.com), also built into the program (`tools/flags.py`); flags of countries are in the public domain.
- A favourite is added with **+** next to the search box (an `ip:port` typed there), or with the Qz at the start of a row.

</details>

### My servers

The third tab lists the player's own servers. One is added with the key in the card of any server, or with **+** on the tab: the address, the RCON port (the game's port + 1000 when left empty) and the RCON password (`zmq_rcon_password`).

- **The small console** is at the foot of the server's card and can be folded. A command is typed and sent at once: the launcher connects by itself, and the command waits for the connection. The plug in its header connects and disconnects by hand.
- **The large console** opens in place of the list, from the card or with the terminal icon in the server's row, which also shows the state of the connection. The own servers are above it to switch between; their connections stay while the launcher runs, and a dot marks a server with new output. The connected consoles are also listed under the navigation, on every page: a click opens one, the cross disconnects it.
- **Full-width console.** Click the × on the server card or the button to the right of Search in the large console. Use the same button to bring the card back. The launcher remembers this choice for all large consoles. The server list still shows the card as usual.
- **A player's menu** opens with a right click on them in the card, or with the **…** in their row: a message only they see (the game shows it as `server whisper: …`), mute and unmute, moving to a team or to the spectators, kick, kick until the match ends, ban, and copying the Steam ID. The launcher asks the server for a fresh list first and sends the command to the slot the player has in it; when they have left, or several have the name, nothing is sent. A ban is lifted in the console: `unban <Steam ID>`.
- Open **Banned players…** from the RCON console's **…** menu or by right-clicking your server. It lists permanent and match-only bans from `listaccess`. Search by Steam ID or by name if the launcher has seen the player on this server during the current session. Click **Unban…** and check the Steam ID and server address. Once you confirm, the launcher sends `unban` and checks the list again. Separate bans managed by minqlx plugins are excluded.
- In **Write a message…**, pick a text colour from `^0` to `^9`. Each message starts with green `^2` selected. The launcher appends a line break to each private message.
- **Silence** requires the [minqlx silence plugin](https://github.com/MinoMino/minqlx-plugins/blob/master/silence.py) with the `!` prefix. Choose a preset or enter a duration in minutes, hours or days. Add an optional reason and confirm. The restriction persists across reconnects. **Check silence** shows the server's reply in RCON. Use **Unsilence** to lift it early. The regular `unmute` command leaves the plugin's record in place.
- **Spectators** are listed apart, under the players, while the server's console is connected; the eye above the list connects it. In the modes with rounds those out of the round are among them, as the server does not tell the two apart. Nor does it tell the red team from the blue one.
- The command line suggests the server's commands and variables, the values of some, and the players for commands such as `kick`. The output keeps Quake's colours; a drag selects it and `Ctrl+C` copies.
- In either console, start a **minqlx** command with `!`. For example, the launcher sends `!info 3` as `qlx !info 3` and keeps `!info 3` in the history.
- **Console font.** In **Settings → Interface**, choose an installed monospaced RCON font and use the slider to set its size from 12 to 20. The preview updates as you drag. The console text size is independent of the window scale. The default is Consolas 14. The mini console uses proportionally smaller text.
- **Find in the large console** opens with `Ctrl+F` or the magnifying glass. Matches are highlighted regardless of case. `Enter` goes to the next match, `Shift+Enter` to the previous one, and `Esc` returns focus to the command line. The scrollbar marks matching lines, with a brighter mark for the current result. Browsing the large console's history leaves the small console's scroll position unchanged.
- **Favourite commands** are shared across servers. In either console, type a command or recall it with ↑, click the star and choose **Save current command**. Click a saved command to edit it in the input field, ▶ to run it immediately on the selected server, or the trash icon to remove it. Commands such as `quit`, `map` and `kick` ask for confirmation first. Saved commands are stored as plain text in settings, so a command that sets a password cannot be saved.
- **Timestamps and new lines in the large console.** The local time each line was added appears on the left (`14:32:05`). Toggle it under **… → Show timestamps**. Search and copy only use the message text. While you read earlier output, the down arrow shows how many new lines have arrived, for example `+12`. Returning to the latest line resets the count.
- **Saving the log.** In the large console, choose **… → Save log…** or press `Ctrl+S`. The UTF-8 text file contains the selected server's history (up to 10,000 lines) as it stood when the dialog opened. Timestamps are included if shown. Before sharing a log, check commands and server replies for passwords.
- The **…** menu disconnects, clears the console, shows the server's echo of each command or its output as it comes, changes the password and removes the server.

A lost connection is restored by itself. The server needs `zmq_rcon_enable 1`.

## Updates

The **Updates** page lists the releases of [foressssst/quakezero](https://github.com/foressssst/quakezero/releases) with their notes; the notes are shown in the interface language when the release has them. **Experimental versions** adds the previews to the updates offered. A newer version is marked on the game's card and on the page; any 4.x release can also be installed from its notes, also an older one. The installed version is read from the game's `launcher.toml` again at each refresh of the page (`F5`), so an update made meanwhile by the official launcher shows.

Installing downloads the Windows build (about 34 MB) into the game's folder, checks its size and SHA-256 against the release's `files.txt`, whose signature (Ed25519) must be that of Quake Zero's authors, and unpacks it over the installation. The game must be closed. Files of the installation that the build contains are replaced, including any modified by hand (for example a patched font in `pak01.pk3`); configs, demos and other files are kept.

If the game's files are damaged or missing, **Restore the installation…** in the **…** menu of the game's card (or **Restore…** in the notes of the installed version) downloads the same version again and puts its files back; it asks first, as files modified by hand are replaced too. When the game's program itself is gone, the card says so and offers the same. `pak00.pk3` is not part of the build and is not touched: if it is damaged, check the files of Quake Live in Steam, delete it in `baseqz` and connect it again.

When a download or an installation fails, the page tells what could not be done, why and what to try, with the address, the file and the error code; **Copy** takes the whole message, **Try again** repeats the installation.

<details><summary>Limits</summary>

- The releases before 4.0 have no build of this layout and are not installable from the launcher.
- A version whose signature does not match is not installed at once: the page warns of it and offers **Install anyway**, for the case that the authors have changed their keys and the launcher does not know the new ones yet. A version without a signature, or with an unreadable one, is not installed at all. All the 4.x releases so far are signed.
- When GitHub does not answer, the newest release is taken from the project's mirror; the older ones are then not listed.

</details>

## Configs

The **Configs** page lists the `.cfg` files of `baseqz`: `autoexec.cfg`, which the game runs at start, pinned on top (or a row that creates it), then your own configs, then those the game writes itself (`qzconfig.cfg`, `repconfig.cfg`) in a group that folds. The configs that `autoexec.cfg` runs with `exec`, and those they run in turn, are marked green and say which file runs them ("At start, from autoexec.cfg"). The chosen one opens read-only, and **Edit** turns it into an editor. Commands, variables, key names, numbers, strings and comments are coloured as in the [qlcfg](https://github.com/Fan4Metal/qlcfg) extension for VS Code; a name the game does not know keeps the plain colour. Typing a name offers the game's commands and variables that begin with it (or contain it), after `bind` the key names, after `exec` the configs of `baseqz`, after a variable its listed values and its default; `Ctrl+Space` asks at any place. Resting the pointer on a name shows its help, its default, its range and whether it is saved in `qzconfig.cfg` or takes effect after a restart.

**Game commands** (`Ctrl+Shift+F`) lists all the game's commands and variables and finds them by the name or by words of the description. The chosen one is shown with its help and the lines of this config that have it: `Enter` goes to the first of them, or adds the name when the config does not have it. A variable is added with its default, a command such as `+attack` as a `bind`, under the line of the caret (at the end when the config was not being edited); nothing is saved until you do. Under the list is the version of the game it was made from, and whether that lags behind the one installed. **Find** (`Ctrl+F`) searches the text of the config itself, and replaces while it is being edited.

**Save** writes the file with the line breaks and the byte order mark it had and ends editing (`Ctrl+S` saves and goes on), **Cancel** drops the changes; switching to another config or closing the window with unsaved changes asks first. **Launch with this config** saves the changes and starts the game with `+exec`. A file that is not UTF-8 (an old code page) or is larger than 1 MB is shown but not written; edit it in another program.

The button with the arrow opens the config in a text editor, at the line of the caret. The menu beside it lists the editors found: the known ones installed (VS Code, Cursor, Zed, Notepad++, Sublime Text and others), those Windows recommends for `.cfg` and `.txt` files, and Notepad; **Other program…** takes any other, and **Show in the list** hides the programs you do not need there or brings them back. The one chosen opens the file and is remembered; until then the first of the list is used. A file that is not UTF-8 opens in Notepad unless another is picked in the menu, as many editors would spoil its letters.

**History** shows the versions of the config, newest first: the launcher keeps a copy of a config whenever it changes, that is when it is saved here, when a refresh of the list finds it changed by another program, before the game starts and after it quits (what the game wrote itself, such as `qzconfig.cfg`), and when a version is restored. Each version shows its time, what made it and the lines it added and removed; on the right are the changes in the chosen version, or the changes since it to the file now. **Restore this version** writes it into the file, and the file as it was stays in the history, so a restore can be undone too. The copies are kept in the `history` folder beside the settings, at most 100 for each config; a change made while the launcher is closed becomes one version at its next start.

The help comes from the game's source code, the same text its console shows (in English); `tools/cvars.py` rebuilds `assets/cvars.txt` from it.

## Matches

Quake Zero saves a report when a match ends. The **Matches** page (`Ctrl+5`) lists them, the last one first, with the map, the mode, your place or result and your kills and deaths; the search takes a map, a mode or a server.

The report of a match has:

- the result over the map's picture, the server, the length and why the match ended;
- your kills, deaths, damage, best streak and medals, whom you killed the most and who killed you the most;
- the items: how many of the Mega Healths, armors and power-ups of the match you took, and how long after an item returned you took it, on average;
- the frags of you and of the three best others over the match;
- the table of the players; click one to see their numbers and weapons in place of yours;
- the weapons with their accuracy, kills and damage;
- **Watch the demo**, when the match was recorded.

What is shown depends on the mode:

- **Duel**: the two players side by side: damage, items, accuracy by weapon;
- **Team Deathmatch**: the items of every player in the table;
- **Capture the Flag** and its kin: captures, defends and assists; **Freeze Tag**: teammates thawed; **Clan Arena**: the damage first; **Race**: the best times;
- in all team modes: the players by teams, the winning one first, the teams compared by frags, damage and items, and the frags of the teams over the match.

**Summary**, above the list, puts all the matches together: wins, K/D and damage a minute, how they and the accuracy with the Lightning Gun, the Railgun and the Rocket Launcher go from week to week, your records (a click opens the match), the players you killed the most and those who killed you the most, and the numbers by modes and maps. With a search, only the matches found are counted; a click on a map or a mode searches for it.

The reports, and the game's list of which demo belongs to which match, are read from `%LOCALAPPDATA%\quakezero\matches` and never changed or sent anywhere. To have every match recorded, set `cl_autoRecordDemo 1` in the game. Matches played in Quake Live (Steam) are not there.

## Rating

Turn on **Settings** → **Rating** → **Show my rating** to see your Elo from [qlstats.net](https://qlstats.net) on a card above the game's. It is off by default, as your SteamID is sent to that site.

- **Mode**: the one with the most games, or a mode you choose in the settings or on the card itself. A click on the rating opens all your modes with a chart; point at it to see the rating, its change and the date of each dot. Over the chart you choose how much it shows: the last 30 changes, the last 100 or all of them, with the lowest and the highest rating among those.
- **Rating list**: QLStats keeps two, A and B, each with its own games. Take the one with more of yours.
- **SteamID**: found by itself, from the running Steam or from the folder of Quake Live. If it is not found, or you want another account, enter the SteamID64 or the address of a profile with it (`steamcommunity.com/profiles/…`).
- **How often**: every 15 or 30 minutes, 1 or 3 hours, once a day or by hand only. Unless by hand only, the rating is also asked for after a game started from the launcher.
- **History**: the site does not give it, so the launcher keeps its own from the first answer on. It shows how the rating has changed since the last time, or in 24 hours, 7 or 30 days, and the lowest and the highest rating since the history began, with their dates. It can be turned off.

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Ctrl+1` | Open the server list and keep RCON connections active |
| `Ctrl+2` … `Ctrl+5` | Updates, Demos, Configs, Matches |
| `F5` | Refresh the page |
| `Ctrl+S` | Save the config or the log of the large RCON console |
| `Ctrl+Space` | Suggestions in the config editor |
| `Ctrl+Shift+F` | Find a command or a variable of the game, on the **Configs** page |
| `Ctrl+/` | Comment out the lines in the config editor, or back |
| `Ctrl+,` | Settings |
| `Ctrl+L` | Clear the RCON console |
| `Ctrl+F` | Focus server search and select the query. In the large RCON console, search the log; on the **Updates** page, the release notes (`Enter` next match, `Shift+Enter` previous, `Esc` closes). Releases whose notes have no match are dimmed in the list. On the **Configs** page, search the text of the config |
| `↑`, `↓`, `Tab`, `Esc` | In the console's command line: earlier commands or the suggestions, put a suggestion in, hide them |
| `F1` | About |
| Double-click a server | Connect |

## Settings and command line

The settings are kept in `%APPDATA%\QZ Launcher\settings.json`, or in `qz_launcher.json` next to the exe of a portable copy; the list of releases and their notes are cached in the `cache` folder beside them, the versions of the configs are kept in the `history` folder, and the player's own servers with their RCON passwords, in plain text, in `my_servers.json`; the history of the rating is in `qlstats.json`. The language, the font size, the mode and the colour themes, loading all servers at start, the game's folder, an extra command line for the game (for example `+set r_mode -1`, added to every start before the launcher's own commands), the demos' own options and the update check of the launcher are set in **Settings**, the gear in the title bar; the renderer, the favourites and the filters are changed in the window itself.

| Command | Action |
|---|---|
| `qz_launcher --servers` | Print Steam's server list (Steam must be running) |
| `qz_launcher --servers favorites` | Print Steam's own favourites list |
| `qz_launcher --version` | Print the version |
| `qz_launcher --updates on\|off` | Turn the launcher's update check on or off (the installer's task uses it) |

## Network and privacy

The launcher connects to `api.github.com` and the project's release mirror (`*.r2.dev`) for the releases, their notes and the builds, and to the game servers for their info and players; to the RCON port of one of the player's own servers only when its console is opened or a command is sent to it, from a player's menu too (RCON itself is not encrypted). The countries of the servers come from a table inside the program. The server list is asked from the local Steam client. The game's releases are asked for at each start; with **Settings** → **Updates** → **Quake Zero** → **Check at start** off, only when the **Updates** page is opened, or when the game is not found and is offered for installation. With **Settings** → **Rating** → **Show my rating** on, your SteamID is sent to `qlstats.net` to ask for your rating; off, as it is by default, that site is never asked. Nothing else is sent, and nothing is downloaded until an update is installed. The requests go through WinHTTP, with the system's certificates and proxy.

The launcher's own update is checked only when enabled (the installer's task, or **Settings** → **Updates**): at most once a day, at start, with one request for the latest release of `Fan4Metal/qz_launcher` to `api.github.com`; **Check now** asks at any time. A newer version shows as a button with its number in the title bar. Its menu installs it: the installer `QZ_Launcher_<version>_Setup.exe` is downloaded from the release into the temporary folder, its size and SHA-256 are checked against the release, the window closes (an edited config is asked about first) and the installer runs silently, keeping the previous folder and tasks, and starts the launcher again. A game update in progress is finished first. A portable copy, or one run from the build folder, only opens the release page: its installer would update the installed copy instead.

## Building

Requirements: Windows 10 or newer, Rust (stable, MSVC), Visual Studio Build Tools with the C++ workload; Python 3 and Inno Setup 6 for the installer.

```
cargo build --release
python tools/make_release.py            # tests, build, installer and portable zip into dist\
python tools/make_release.py --install  # the same, then installs the build over the installed copy
```

<details><summary>Source layout</summary>

- `main.rs` — start, key bindings, the command line modes.
- `app.rs` — the window, the navigation and the game's card; `servers_page.rs`, `updates_page.rs`, `files_pages.rs` — the pages; `setup.rs` — the setup shown while the game is not installed; `about.rs` — About; `settings_view.rs` — Settings.
- `steam.rs` — the Steam client's server list; `a2s.rs` — the A2S queries; `servers.rs` — the server model, modes, filter and sorting; `geo.rs` — the country of an address.
- `my_servers.rs` — the player's own servers; `server_form.rs` — their dialog; `player_menu.rs` — the menu of their players; `console.rs` — the RCON consoles; `rcon/` — the RCON client, the server's output and the suggestions.
- `releases.rs` — releases and notes; `update.rs` — downloading and installing a build; `game.rs` — the installation and starting the game; `files.rs` — demos and configs; `config_editor.rs` — the config editor's colours, completion and help; `command_finder.rs` — the search of the game's commands; `cvars.rs` — the game's commands and variables.
- `settings.rs`, `theme.rs`, `scheme.rs`, `i18n.rs`, `icon.rs`, `win.rs` — settings, colours and the colour themes, languages, the drawn icon, WinHTTP and other Windows calls.

</details>

## Built with

- [GPUI](https://www.gpui.rs/) and [gpui-component](https://github.com/longbridge/gpui-component) — the interface.
- [zip](https://crates.io/crates/zip) — unpacking the game's build.
- [Symphonia](https://crates.io/crates/symphonia) — decoding the game's Ogg Vorbis announcer clips.
- [serde](https://serde.rs/) — settings and the GitHub answers.
- [smol](https://crates.io/crates/smol) — the channel from the background threads.
- [windows-sys](https://crates.io/crates/windows-sys) — WinHTTP, the Recycle Bin, Explorer and other Windows calls.
- [DB-IP](https://db-ip.com) — IP Geolocation by DB-IP: the countries of the servers (IP to Country Lite, CC BY 4.0).
- [flagcdn](https://flagcdn.com) — the country flags.
- [Quake Zero](https://github.com/foressssst/quakezero) — the help of the game's commands and variables, from its source code (GPL-2.0 or later; see [License](#license)).

QZ Launcher is not affiliated with the Quake Zero project, id Software or Bethesda.

## License

MIT, see [LICENSE](LICENSE). The program includes the help texts of Quake Zero's commands and variables, taken from its source code, which is licensed under the GNU GPL version 2 or later, so the program as distributed is subject to the terms of that license; the sources and details are listed in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md), with DB-IP's data (CC BY 4.0) and the flags. The licences and copyright notices of the Rust libraries and icons compiled into the program are in [licenses/THIRD_PARTY_NOTICES.txt](licenses/THIRD_PARTY_NOTICES.txt) (`python tools/notices.py` writes it again after the dependencies change). The program shows all of these texts in its About window (**MIT License** and **Third-party licenses…**), with a search over them, and the installer and the portable archive include them as files.
