# Testing and tools

<!-- Moved from CLAUDE.md, which points here. -->

The everyday commands are in CLAUDE.md.

```
cargo test fetches_the_list -- --ignored   # asks GitHub for the releases (network)
cargo test the_releases_are_signed -- --ignored --nocapture  # checks the signatures of all the versions offered (network)
cargo test installs_the_newest -- --ignored  # downloads and unpacks the newest version into a temporary folder (network, 34 MB)
cargo test finds_quake_live -- --ignored --nocapture  # finds Quake Live's pak00.pk3 on this machine (changes nothing)
$env:QZ_TEST_GAME='<copy of the game>'; cargo test the_real_game -- --ignored --nocapture  # starts it in a small window and hands it a server (a socket of the test); a copy, as the game writes its configs
cargo test reads_the_real_reports -- --ignored --nocapture  # reads the match reports of this machine (changes nothing)
cargo test links_the_real_demos -- --ignored --nocapture  # the demos of this machine with the matches in them (changes nothing)
cargo test asks_qlstats -- --ignored  # asks qlstats.net about an account that does not exist (network)
cargo test icon_sheet -- --ignored         # draws the icon's sizes into a PNG sheet
target\debug\qz_launcher.exe --servers [favorites]   # Steam's list on the console (Steam running)
python tools/geoip.py                                 # rebuilds assets/geoip.bin from DB-IP (now and then)
python tools/flags.py                                 # rebuilds assets/flags.bin from flagcdn (after geoip.py adds a code)
python tools/cvars.py [--source <quakezero checkout>] # rebuilds assets/cvars.txt from the source of the game's newest version, by its tag (after a release; then the commit in THIRD_PARTY_LICENSES.md)
```

## GUI checks

- GUI checks: a launched window takes the focus; warn the user first, and close test windows with `taskkill /PID` without `/F` (WM_CLOSE saves the settings). Screenshots: `CopyFromScreen` of `DWMWA_EXTENDED_FRAME_BOUNDS` from a DPI-aware process. The README screenshot comes from a portable copy in a separate folder with `"language": "en", "theme": "light"`. The README clip (`images/demo.webp`) too, started with its own `LOCALAPPDATA` (reports with the names replaced) and a copy of the game with sample configs, on a `subst` drive, as the Configs page shows the path. It was driven by posted window messages (`WM_MOUSEMOVE`, `WM_LBUTTONDOWN`, `WM_CHAR`; the config only after **Edit**) and taken with `PrintWindow` (`PW_RENDERFULLCONTENT`), so neither the mouse nor the focus is needed after the start; the pointer is drawn in. ffmpeg's `libwebp_anim` makes the file: GitHub shows an animated WebP from the repository, but no video.
