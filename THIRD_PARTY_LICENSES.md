# Third-party licenses

QZ Launcher's own source code is licensed under the MIT License (see [LICENSE](LICENSE)). `qz_launcher.exe` also includes the material below.

## Quake Zero's help texts

The config editor shows the help of the game's commands and variables, their defaults, ranges and flags. They are taken from the source code of [Quake Zero](https://github.com/foressssst/quakezero), commit [`2c47aa4`](https://github.com/foressssst/quakezero/tree/2c47aa405c54057ea721710841ae111681868717) (version 4.0.0-preview-4): the console help of `code/qcommon/cvar_help.c` and `code/qcommon/cmd_help.c`, the help set elsewhere with `Cvar_SetHelp`, `Cmd_SetHelp` and `Cvar_SetDescription`, and the defaults and ranges of the game's `Cvar_Get` calls and cvar tables. That source is Copyright (C) 1999-2005 Id Software, Inc. and the authors of ioquake3 and Quake Zero, and is licensed under the **GNU General Public License, version 2 or (at your option) any later version** (see [licenses/GPL-2.0.txt](licenses/GPL-2.0.txt)).

The texts are compiled into `qz_launcher.exe`, so the program as distributed is subject to the terms of the GNU GPL version 2 or later; the MIT-licensed source code of QZ Launcher is compatible with them. The complete corresponding source code is this repository: the extracted texts are [assets/cvars.txt](assets/cvars.txt), written by [tools/cvars.py](tools/cvars.py) from the Quake Zero commit above, whose source is available at <https://github.com/foressssst/quakezero>.

## DB-IP

The country of each server comes from `assets/geoip.bin`, built by `tools/geoip.py` from DB-IP's [IP to Country Lite](https://db-ip.com/db/download/ip-to-country-lite) database: the ranges of IPv4 addresses with their country, neighbouring ranges of one country merged, stored in a binary table. The database is licensed under the [Creative Commons Attribution 4.0 International License](https://creativecommons.org/licenses/by/4.0/) (CC BY 4.0). [IP Geolocation by DB-IP](https://db-ip.com).

## Flags

The country flags in `assets/flags.bin` are the PNG images of [flagcdn](https://flagcdn.com) (48 × 36 pixels), collected by `tools/flags.py`. Flags of countries are in the public domain.

## Rust libraries and icons

The interface uses [GPUI](https://www.gpui.rs/) through [gpui-kit](https://github.com/longbridge/gpui-kit) (gpui-component), licensed under the Apache License 2.0, with the [Lucide](https://lucide.dev) icons (ISC License; the icons derived from Feather under the MIT License), and further Rust crates under permissive licenses (MIT, Apache 2.0, BSD, ISC, Zlib, BSL, Unicode and others), compiled into `qz_launcher.exe`. One of them, [option-ext](https://github.com/soc/option-ext), is licensed under the Mozilla Public License 2.0; it is included unmodified, and its source code is available from its repository and from [crates.io](https://crates.io/crates/option-ext). The licence texts and copyright notices of all these crates are in [licenses/THIRD_PARTY_NOTICES.txt](licenses/THIRD_PARTY_NOTICES.txt), written by `tools/notices.py` from `Cargo.lock`; the program also shows them in its About window (**Third-party licenses…**).
