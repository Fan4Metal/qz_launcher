//! Suggestions for the command line, from QL Console's catalog:
//! Quake Live's server commands and cvars with a short hint, the values
//! of some cvars, and the players of the server for the commands that take
//! one. `complete` decides from what is typed which word is completed and
//! with what; the command line shows the list (`console.rs`).
//!
//! The curated entries have hints in both languages; `assets/
//! rcon_commands.tsv` adds the long tail of a live server's `cvarlist` and
//! `cmdlist`, with the default value as the hint.

use std::sync::OnceLock;

use super::text::Player;
use crate::i18n::Lang;

/// What a suggestion is; the list marks each with its sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Command,
    Cvar,
    Value,
    Player,
}

impl Kind {
    pub fn sign(self) -> char {
        match self {
            Kind::Command => '>',
            Kind::Cvar => '$',
            Kind::Value => '=',
            Kind::Player => '@',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: Kind,
    /// As listed.
    pub name: String,
    /// What goes into the line in place of the word typed (a name with
    /// spaces quoted), a space after it.
    pub insert: String,
    pub hint: String,
}

/// The suggestions for the word that starts at byte `start` of the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub start: usize,
    pub items: Vec<Suggestion>,
}

impl Completion {
    /// The line with the word replaced by suggestion `i`.
    pub fn apply(&self, line: &str, i: usize) -> Option<String> {
        let item = self.items.get(i)?;
        Some(format!("{}{} ", &line[..self.start], item.insert))
    }
}

/// The most suggestions listed.
pub const MAX_ITEMS: usize = 12;

/// Commands whose argument is a player's name.
const NAME_COMMANDS: [&str; 2] = ["kick", "dumpuser"];
/// Commands whose argument is a player's slot; the game refuses a name
/// ("Invalid player id, parameter must be an integer").
const SLOT_COMMANDS: [&str; 10] = [
    "clientkick",
    "put",
    "mute",
    "unmute",
    "tempban",
    "ban",
    "tell",
    "addadmin",
    "addmod",
    "demote",
];

/// Commands followed by a cvar and its value.
const SET_COMMANDS: [&str; 4] = ["set", "seta", "sets", "setu"];

/// Server cvars: name, English, Russian.
const CVARS: &[(&str, &str, &str)] = &[
    ("sv_hostname", "server name", "имя сервера"),
    ("sv_maxclients", "max player slots", "макс. число слотов"),
    (
        "sv_privateClients",
        "number of private slots",
        "число приватных слотов",
    ),
    (
        "sv_privatePassword",
        "private slot password",
        "пароль приватных слотов",
    ),
    (
        "sv_password",
        "server join password",
        "пароль входа на сервер",
    ),
    ("g_password", "game password", "пароль игры"),
    ("sv_fps", "server tick rate", "частота тиков сервера"),
    (
        "sv_pure",
        "official paks only (0/1)",
        "только официальные паки (0/1)",
    ),
    (
        "sv_floodProtect",
        "chat flood protection",
        "защита от флуда чата",
    ),
    ("sv_maxRate", "max client rate", "макс. rate клиентов"),
    ("sv_minPing", "min ping to join", "мин. пинг для входа"),
    ("sv_maxPing", "max ping to join", "макс. пинг для входа"),
    (
        "sv_allowDownload",
        "allow content download",
        "разрешить загрузку контента",
    ),
    (
        "sv_timeout",
        "connection timeout, sec",
        "таймаут соединения, сек",
    ),
    (
        "sv_zombietime",
        "disconnected-client retention time",
        "время хранения отключившихся",
    ),
    (
        "timelimit",
        "match time limit, min",
        "лимит времени матча, мин",
    ),
    ("fraglimit", "frag limit", "лимит фрагов"),
    ("capturelimit", "flag capture limit", "лимит захватов флага"),
    ("roundlimit", "round limit", "лимит раундов"),
    ("scorelimit", "score limit", "лимит очков"),
    (
        "g_gametype",
        "mode: 0 FFA,1 Duel,3 TDM,4 CA,5 CTF,...",
        "режим: 0 FFA,1 Duel,3 TDM,4 CA,5 CTF,...",
    ),
    ("g_instagib", "instagib (0/1)", "инстагиб (0/1)"),
    (
        "g_weaponRespawn",
        "weapon respawn time, sec",
        "время респавна оружия, сек",
    ),
    (
        "g_quadFactor",
        "Quad damage multiplier",
        "множитель урона Quad",
    ),
    ("g_startingHealth", "starting health", "стартовое здоровье"),
    ("g_startingArmor", "starting armor", "стартовая броня"),
    (
        "g_friendlyFire",
        "friendly fire (0/1)",
        "урон по своим (0/1)",
    ),
    (
        "g_doWarmup",
        "enable warmup (0/1)",
        "включить разминку (0/1)",
    ),
    (
        "g_warmup",
        "warmup duration, sec",
        "длительность разминки, сек",
    ),
    (
        "g_warmupReadyPercentage",
        "% ready to start",
        "% готовых для старта",
    ),
    (
        "g_teamForceBalance",
        "force team balance",
        "принудительный баланс команд",
    ),
    (
        "g_teamAutoJoin",
        "auto-join a team",
        "авто-присоединение к команде",
    ),
    (
        "g_allowVote",
        "allow voting (0/1)",
        "разрешить голосования (0/1)",
    ),
    (
        "g_voteFlags",
        "allowed vote flags",
        "флаги доступных голосований",
    ),
    (
        "g_inactivity",
        "idle-kick time, sec",
        "время до кика за бездействие, сек",
    ),
    ("g_motd", "message of the day", "сообщение дня"),
    ("g_overtime", "overtime", "овертайм"),
    (
        "g_redTeam",
        "red team name (arena)",
        "название красной команды (arena)",
    ),
    (
        "g_blueTeam",
        "blue team name (arena)",
        "название синей команды (arena)",
    ),
    (
        "g_spawnProtectionTime",
        "spawn protection, ms",
        "защита после спавна, мс",
    ),
    (
        "g_infiniteAmmo",
        "infinite ammo (0/1)",
        "бесконечные патроны (0/1)",
    ),
    (
        "g_loadout",
        "loadout system (0/1)",
        "система лоадаутов (0/1)",
    ),
    (
        "g_itemTimers",
        "item timers (0/1)",
        "таймеры предметов (0/1)",
    ),
    ("g_gravity", "gravity", "гравитация"),
    ("g_speed", "movement speed", "скорость движения"),
    ("g_knockback", "knockback strength", "сила отбрасывания"),
    ("dmflags", "deathmatch flags", "флаги deathmatch"),
    ("bot_enable", "enable bots (0/1)", "включить ботов (0/1)"),
    (
        "bot_minplayers",
        "fill with bots up to N players",
        "добивать ботами до N игроков",
    ),
    ("g_spSkill", "bot difficulty (1-5)", "сложность ботов (1-5)"),
    (
        "pmove_fixed",
        "fixed pmove (0/1)",
        "фиксированный pmove (0/1)",
    ),
    ("pmove_msec", "pmove step, ms", "шаг pmove, мс"),
    ("com_maxfps", "fps limit", "лимит fps"),
    (
        "mapname",
        "current map (read-only)",
        "текущая карта (read-only)",
    ),
    ("nextmap", "next map/action", "следующая карта/действие"),
    (
        "zmq_rcon_enable",
        "enable ZMQ RCON (0/1)",
        "включить ZMQ RCON (0/1)",
    ),
    ("zmq_rcon_password", "RCON password", "пароль RCON"),
    ("zmq_rcon_port", "RCON port", "порт RCON"),
    (
        "zmq_stats_enable",
        "enable ZMQ stats (0/1)",
        "включить ZMQ stats (0/1)",
    ),
    ("zmq_stats_password", "stats password", "пароль stats"),
    ("zmq_stats_port", "stats port", "порт stats"),
    (
        "disable_weapon_gauntlet",
        "disable Gauntlet",
        "отключить гантлет",
    ),
    (
        "disable_weapon_machinegun",
        "disable Machinegun",
        "отключить пулемёт",
    ),
    (
        "disable_weapon_shotgun",
        "disable Shotgun",
        "отключить дробовик",
    ),
    (
        "disable_weapon_grenadelauncher",
        "disable Grenade Launcher",
        "отключить гранатомёт",
    ),
    (
        "disable_weapon_rocketlauncher",
        "disable Rocket Launcher",
        "отключить ракетницу",
    ),
    (
        "disable_weapon_lightning",
        "disable Lightning Gun (LG)",
        "отключить молнию (LG)",
    ),
    (
        "disable_weapon_railgun",
        "disable Railgun",
        "отключить рейлган",
    ),
    (
        "disable_weapon_plasmagun",
        "disable Plasma Gun",
        "отключить плазмаган",
    ),
    ("disable_weapon_bfg", "disable BFG", "отключить BFG"),
    (
        "disable_weapon_grapplinghook",
        "disable Grappling Hook",
        "отключить крюк",
    ),
    (
        "disable_weapon_nailgun",
        "disable Nailgun",
        "отключить нейлган",
    ),
    (
        "disable_weapon_prox_launcher",
        "disable Proximity Launcher",
        "отключить минный гранатомёт",
    ),
    (
        "disable_weapon_chaingun",
        "disable Chaingun",
        "отключить чейнган",
    ),
    (
        "disable_ammo_shells",
        "disable shotgun shells",
        "отключить патроны дробовика",
    ),
    (
        "disable_ammo_bullets",
        "disable machinegun bullets",
        "отключить патроны пулемёта",
    ),
    (
        "disable_ammo_grenades",
        "disable grenades",
        "отключить гранаты",
    ),
    (
        "disable_ammo_cells",
        "disable cells (plasma)",
        "отключить ячейки (плазма)",
    ),
    (
        "disable_ammo_lightning",
        "disable lightning charges",
        "отключить заряды молнии",
    ),
    (
        "disable_ammo_rockets",
        "disable rockets",
        "отключить ракеты",
    ),
    (
        "disable_ammo_slugs",
        "disable slugs (rail)",
        "отключить слаги (рейл)",
    ),
    (
        "disable_ammo_bfg",
        "disable BFG ammo",
        "отключить заряды BFG",
    ),
    (
        "disable_ammo_nails",
        "disable nails (nailgun)",
        "отключить гвозди (нейлган)",
    ),
    ("disable_ammo_mines", "disable mines", "отключить мины"),
    (
        "disable_ammo_belt",
        "disable belt (chaingun)",
        "отключить ленту (чейнган)",
    ),
    (
        "disable_item_armor_shard",
        "disable armor shard",
        "отключить осколок брони",
    ),
    (
        "disable_item_armor_combat",
        "disable yellow armor",
        "отключить жёлтую броню",
    ),
    (
        "disable_item_armor_body",
        "disable red armor",
        "отключить красную броню",
    ),
    (
        "disable_item_health_small",
        "disable +5 HP",
        "отключить +5 HP",
    ),
    ("disable_item_health", "disable +25 HP", "отключить +25 HP"),
    (
        "disable_item_health_large",
        "disable +50 HP",
        "отключить +50 HP",
    ),
    (
        "disable_item_health_mega",
        "disable mega health",
        "отключить мегахелс",
    ),
    (
        "disable_item_quad",
        "disable Quad Damage",
        "отключить Quad Damage",
    ),
    (
        "disable_item_enviro",
        "disable Battle Suit",
        "отключить Battle Suit",
    ),
    ("disable_item_haste", "disable Haste", "отключить Haste"),
    (
        "disable_item_invis",
        "disable Invisibility",
        "отключить Invisibility",
    ),
    (
        "disable_item_regen",
        "disable Regeneration",
        "отключить Regeneration",
    ),
    ("disable_item_flight", "disable Flight", "отключить Flight"),
    (
        "disable_holdable_teleporter",
        "disable Teleporter (holdable)",
        "отключить телепорт (holdable)",
    ),
    (
        "disable_holdable_medkit",
        "disable Medkit (holdable)",
        "отключить аптечку (holdable)",
    ),
    (
        "disable_holdable_kamikaze",
        "disable Kamikaze",
        "отключить камикадзе",
    ),
    (
        "disable_holdable_portal",
        "disable Portal",
        "отключить портал",
    ),
    (
        "disable_holdable_invulnerability",
        "disable Invulnerability",
        "отключить неуязвимость",
    ),
    ("disable_item_scout", "disable Scout", "отключить Scout"),
    ("disable_item_guard", "disable Guard", "отключить Guard"),
    (
        "disable_item_doubler",
        "disable Doubler",
        "отключить Doubler",
    ),
    (
        "disable_item_ammoregen",
        "disable Ammo Regen",
        "отключить Ammo Regen",
    ),
    (
        "disable_item_redcube",
        "disable red cube (Harvester)",
        "отключить красный куб (Harvester)",
    ),
    (
        "disable_item_bluecube",
        "disable blue cube (Harvester)",
        "отключить синий куб (Harvester)",
    ),
    (
        "disable_team_CTF_redflag",
        "disable red flag (CTF)",
        "отключить красный флаг (CTF)",
    ),
    (
        "disable_team_CTF_blueflag",
        "disable blue flag (CTF)",
        "отключить синий флаг (CTF)",
    ),
    (
        "disable_team_CTF_neutralflag",
        "disable neutral flag (1FCTF)",
        "отключить нейтральный флаг (1FCTF)",
    ),
];

/// Console commands: name, English, Russian.
const COMMANDS: &[(&str, &str, &str)] = &[
    ("map", "change map: map <name>", "сменить карту: map <name>"),
    (
        "devmap",
        "map in dev mode: devmap <name>",
        "карта в dev-режиме: devmap <name>",
    ),
    (
        "map_restart",
        "restart current map",
        "перезапустить текущую карту",
    ),
    (
        "addbot",
        "add a bot: addbot <name> [skill] [team]",
        "добавить бота: addbot <name> [skill] [team]",
    ),
    (
        "kick",
        "kick a player: kick <name>",
        "кикнуть игрока: kick <name>",
    ),
    ("kickall", "kick all players", "кикнуть всех игроков"),
    (
        "clientkick",
        "kick by slot number: clientkick <num>",
        "кик по номеру слота: clientkick <num>",
    ),
    (
        "status",
        "server status and player list",
        "статус сервера и список игроков",
    ),
    ("players", "player list (QL)", "список игроков (QL)"),
    ("serverinfo", "server cvars", "серверные cvar'ы"),
    ("systeminfo", "system cvars", "системные cvar'ы"),
    (
        "dumpuser",
        "player userinfo: dumpuser <name>",
        "userinfo игрока: dumpuser <name>",
    ),
    (
        "say",
        "server message: say <text>",
        "сообщение от сервера: say <text>",
    ),
    (
        "tell",
        "private message: tell <num> <text>",
        "личное сообщение: tell <num> <text>",
    ),
    (
        "cvarlist",
        "list cvars: cvarlist [filter]",
        "список cvar'ов: cvarlist [фильтр]",
    ),
    (
        "cmdlist",
        "list commands: cmdlist [filter]",
        "список команд: cmdlist [фильтр]",
    ),
    (
        "set",
        "set a cvar: set <name> <value>",
        "задать cvar: set <name> <value>",
    ),
    (
        "seta",
        "set and archive a cvar",
        "задать и сохранить cvar (archive)",
    ),
    (
        "sets",
        "set a server cvar (serverinfo)",
        "задать серверный cvar (serverinfo)",
    ),
    ("setu", "set a userinfo cvar", "задать userinfo cvar"),
    (
        "reset",
        "reset a cvar: reset <name>",
        "сбросить cvar: reset <name>",
    ),
    (
        "exec",
        "run a config: exec <file.cfg>",
        "выполнить конфиг: exec <file.cfg>",
    ),
    (
        "vstr",
        "execute a string variable: vstr <var>",
        "выполнить строковую переменную: vstr <var>",
    ),
    (
        "echo",
        "print text: echo <text>",
        "вывести текст: echo <text>",
    ),
    ("heartbeat", "ping the master server", "пинг мастер-серверу"),
    ("killserver", "stop the server", "остановить сервер"),
    ("quit", "shut down the server", "завершить работу сервера"),
    ("shuffle", "shuffle teams (QL)", "перемешать команды (QL)"),
    (
        "allready",
        "end warmup, all ready (QL)",
        "снять разминку, все готовы (QL)",
    ),
    (
        "abort",
        "abort the current match (QL)",
        "прервать текущий матч (QL)",
    ),
    (
        "pause",
        "pause the match (QL)",
        "поставить матч на паузу (QL)",
    ),
    ("unpause", "unpause (QL)", "снять паузу (QL)"),
    (
        "lock",
        "lock a team: lock <red|blue|free>",
        "закрыть команду: lock <red|blue|free>",
    ),
    (
        "unlock",
        "unlock a team: unlock <red|blue|free>",
        "открыть команду: unlock <red|blue|free>",
    ),
    (
        "put",
        "move a player: put <id> <team>",
        "переместить игрока: put <id> <team>",
    ),
    (
        "mute",
        "mute a player: mute <id>",
        "замьютить игрока: mute <id>",
    ),
    (
        "unmute",
        "unmute a player: unmute <id>",
        "снять мьют: unmute <id>",
    ),
    (
        "tempban",
        "kick until the match ends: tempban <id>",
        "кик до конца матча: tempban <id>",
    ),
    (
        "ban",
        "ban for good: ban <id>",
        "забанить навсегда: ban <id>",
    ),
    (
        "listaccess",
        "list permissions and bans: listaccess [page from 0]",
        "права и баны: listaccess [страница с 0]",
    ),
    (
        "unban",
        "lift a ban: unban <Steam ID>",
        "снять бан: unban <Steam ID>",
    ),
    (
        "opsay",
        "message to everyone: opsay <text>",
        "сообщение всем: opsay <text>",
    ),
];

/// Values of some cvars: value, English, Russian.
const GAMETYPES: &[(&str, &str, &str)] = &[
    ("0", "FFA", "FFA"),
    ("1", "Duel", "Duel"),
    ("2", "Race", "Race"),
    ("3", "Team Deathmatch", "Team Deathmatch"),
    ("4", "Clan Arena", "Clan Arena"),
    ("5", "CTF", "CTF"),
    ("6", "One Flag CTF", "One Flag CTF"),
    ("8", "Harvester", "Harvester"),
    ("9", "Freeze Tag", "Freeze Tag"),
    ("10", "Domination", "Domination"),
    ("11", "Attack & Defend", "Attack & Defend"),
    ("12", "Red Rover", "Red Rover"),
];
const SKILLS: &[(&str, &str, &str)] = &[
    ("1", "very easy", "очень легко"),
    ("2", "easy", "легко"),
    ("3", "medium", "средне"),
    ("4", "hard", "сложно"),
    ("5", "nightmare", "кошмар"),
];
const SWITCH: &[(&str, &str, &str)] = &[("0", "off", "выкл"), ("1", "on", "вкл")];

/// Cvars that are switched on and off (and every `disable_…`).
const SWITCH_CVARS: [&str; 16] = [
    "sv_pure",
    "sv_floodProtect",
    "sv_allowDownload",
    "g_instagib",
    "g_friendlyFire",
    "g_doWarmup",
    "g_teamForceBalance",
    "g_teamAutoJoin",
    "g_allowVote",
    "g_infiniteAmmo",
    "g_loadout",
    "g_itemTimers",
    "pmove_fixed",
    "bot_enable",
    "zmq_rcon_enable",
    "zmq_stats_enable",
];

struct Entry {
    kind: Kind,
    name: &'static str,
    en: &'static str,
    ru: &'static str,
}

impl Entry {
    fn hint(&self, lang: Lang) -> &'static str {
        match lang {
            Lang::Ru => self.ru,
            _ => self.en,
        }
    }
}

/// Commands, then cvars: the curated ones, then the generated ones not
/// among them.
fn catalog() -> &'static [Entry] {
    static CATALOG: OnceLock<Vec<Entry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let curated = |kind, rows: &'static [(&'static str, &'static str, &'static str)]| {
            rows.iter()
                .map(move |&(name, en, ru)| Entry { kind, name, en, ru })
        };
        let mut entries: Vec<Entry> = Vec::new();
        let generated = include_str!("../../assets/rcon_commands.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|l| {
                let mut parts = l.splitn(3, '\t');
                let kind = match parts.next()? {
                    "c" => Kind::Command,
                    "v" => Kind::Cvar,
                    _ => return None,
                };
                let name = parts.next()?;
                let hint = parts.next().unwrap_or("");
                Some(Entry {
                    kind,
                    name,
                    en: hint,
                    ru: hint,
                })
            })
            .collect::<Vec<_>>();
        for (kind, rows) in [(Kind::Command, COMMANDS), (Kind::Cvar, CVARS)] {
            entries.extend(curated(kind, rows));
            for entry in generated.iter().filter(|e| e.kind == kind) {
                if !entries
                    .iter()
                    .any(|e| e.name.eq_ignore_ascii_case(entry.name))
                {
                    entries.push(Entry { ..*entry });
                }
            }
        }
        entries
    })
}

/// Entries of `kinds` matching `query`, best first: the name starting with
/// it, then containing it, then the hint containing it; case ignored.
fn search(query: &str, kinds: &[Kind], lang: Lang) -> Vec<Suggestion> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut ranked: [Vec<&Entry>; 3] = Default::default();
    for entry in catalog().iter().filter(|e| kinds.contains(&e.kind)) {
        let name = entry.name.to_lowercase();
        let rank = if name.starts_with(&q) {
            0
        } else if name.contains(&q) {
            1
        } else if entry.hint(lang).to_lowercase().contains(&q) {
            2
        } else {
            continue;
        };
        ranked[rank].push(entry);
    }
    ranked
        .iter()
        .flatten()
        .take(MAX_ITEMS)
        .map(|e| Suggestion {
            kind: e.kind,
            name: e.name.to_owned(),
            insert: e.name.to_owned(),
            hint: e.hint(lang).to_owned(),
        })
        .collect()
}

/// The values known for `cvar` starting with `query` (or whose hint
/// contains it).
fn values(cvar: &str, query: &str, lang: Lang) -> Vec<Suggestion> {
    let name = cvar.to_lowercase();
    let rows = match name.as_str() {
        "g_gametype" => GAMETYPES,
        "g_spskill" => SKILLS,
        _ if name.starts_with("disable_")
            || SWITCH_CVARS.iter().any(|c| c.eq_ignore_ascii_case(&name)) =>
        {
            SWITCH
        }
        _ => return Vec::new(),
    };
    let q = query.trim().to_lowercase();
    rows.iter()
        .map(|&(value, en, ru)| (value, if lang == Lang::Ru { ru } else { en }))
        .filter(|(value, hint)| {
            q.is_empty() || value.starts_with(&q) || hint.to_lowercase().contains(&q)
        })
        .take(MAX_ITEMS)
        .map(|(value, hint)| Suggestion {
            kind: Kind::Value,
            name: value.to_owned(),
            insert: value.to_owned(),
            hint: hint.to_owned(),
        })
        .collect()
}

/// The players whose name contains `query`: their names, or their slots
/// for a command that takes a number.
fn players(command: &str, query: &str, roster: &[&Player], lang: Lang) -> Vec<Suggestion> {
    let numeric = SLOT_COMMANDS.contains(&command);
    let q = query.trim().trim_matches('"').to_lowercase();
    roster
        .iter()
        .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
        .take(MAX_ITEMS)
        .map(|p| {
            let slot = match lang {
                Lang::Ru => format!("слот {}", p.slot),
                _ => format!("slot {}", p.slot),
            };
            if numeric {
                Suggestion {
                    kind: Kind::Player,
                    name: p.slot.to_string(),
                    insert: p.slot.to_string(),
                    hint: p.name.clone(),
                }
            } else {
                // The server reads one word: a name with spaces is quoted.
                let insert = if p.name.contains(char::is_whitespace) {
                    format!("\"{}\"", p.name)
                } else {
                    p.name.clone()
                };
                Suggestion {
                    kind: Kind::Player,
                    name: p.name.clone(),
                    insert,
                    hint: format!("{slot} · {}", p.steam_id),
                }
            }
        })
        .collect()
}

/// What to suggest for `line` as typed so far, `None` for nothing: the
/// command or cvar for the first word; after `set` and its kin a cvar,
/// then its value; a player after a command that takes one; the value
/// after a cvar that has known values.
pub fn complete(line: &str, roster: &[&Player], lang: Lang) -> Option<Completion> {
    if line.trim().is_empty() {
        return None;
    }
    let parts: Vec<&str> = line.split(' ').collect();
    let command = parts[0].to_lowercase();
    let last_start = line.rfind(' ').map_or(0, |i| i + 1);
    let (start, items) = match parts.len() {
        1 => (0, search(parts[0], &[Kind::Command, Kind::Cvar], lang)),
        n if SET_COMMANDS.contains(&command.as_str()) => match n {
            2 => (last_start, search(parts[1], &[Kind::Cvar], lang)),
            3 => (last_start, values(parts[1], parts[2], lang)),
            _ => return None,
        },
        // The slot is there: a team or a message follows.
        n if n > 2
            && SLOT_COMMANDS.contains(&command.as_str())
            && parts[1].parse::<u32>().is_ok() =>
        {
            return None;
        }
        _ if NAME_COMMANDS.contains(&command.as_str())
            || SLOT_COMMANDS.contains(&command.as_str()) =>
        {
            let start = line.find(' ').map_or(line.len(), |i| i + 1);
            (start, players(&command, &line[start..], roster, lang))
        }
        2 => (last_start, values(&command, parts[1], lang)),
        _ => return None,
    };
    // The best one typed in full already: Enter sends the line as it is.
    if items
        .first()
        .is_some_and(|s| s.insert.eq_ignore_ascii_case(&line[start..]))
    {
        return None;
    }
    (!items.is_empty()).then_some(Completion { start, items })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(c: &Option<Completion>) -> Vec<&str> {
        c.as_ref()
            .map(|c| c.items.iter().map(|s| s.name.as_str()).collect())
            .unwrap_or_default()
    }

    fn player(slot: u32, name: &str) -> Player {
        Player {
            slot,
            steam_id: format!("7656119800000000{slot}"),
            role: String::new(),
            name: name.into(),
        }
    }

    #[test]
    fn the_first_word_is_a_command_or_a_cvar_best_first() {
        let c = complete("ma", &[], Lang::En);
        let n = names(&c);
        // Commands starting with it, then cvars starting with it.
        assert_eq!(&n[..2], ["map", "map_restart"]);
        assert!(n.contains(&"mapname"));
        assert_eq!(c.unwrap().apply("ma", 0).unwrap(), "map ");
        // A hint matches too, in the language of the interface.
        assert!(names(&complete("гравитац", &[], Lang::Ru)).contains(&"g_gravity"));
        // The generated catalog: a minqlx cvar.
        assert!(names(&complete("qlx_svf", &[], Lang::En)).contains(&"qlx_svfps"));
        assert_eq!(complete("", &[], Lang::En), None);
        assert_eq!(complete("status", &[], Lang::En), None, "typed in full");
    }

    #[test]
    fn set_takes_a_cvar_then_its_value() {
        let c = complete("set g_gamet", &[], Lang::En);
        assert_eq!(names(&c), ["g_gametype"]);
        assert_eq!(
            c.unwrap().apply("set g_gamet", 0).unwrap(),
            "set g_gametype "
        );
        let c = complete("set g_gametype ", &[], Lang::En).unwrap();
        assert_eq!(c.items.len(), GAMETYPES.len());
        assert_eq!(c.items[4].hint, "Clan Arena");
        assert_eq!(names(&complete("g_instagib ", &[], Lang::Ru)), ["0", "1"]);
        assert_eq!(complete("g_instagib 1 x", &[], Lang::En), None);
    }

    #[test]
    fn player_commands_take_a_name_or_a_slot() {
        let a = player(2, "Player One");
        let b = player(5, "Slamsex");
        let roster = [&a, &b];
        let c = complete("kick sl", &roster, Lang::En).unwrap();
        assert_eq!(c.apply("kick sl", 0).unwrap(), "kick Slamsex ");
        let c = complete("kick play", &roster, Lang::En).unwrap();
        assert_eq!(c.apply("kick play", 0).unwrap(), "kick \"Player One\" ");
        let c = complete("clientkick ", &roster, Lang::En).unwrap();
        assert_eq!(names(&Some(c)), ["2", "5"]);
        // By the name, and nothing over the message that follows.
        let c = complete("tell player o", &roster, Lang::En).unwrap();
        assert_eq!(c.apply("tell player o", 0).unwrap(), "tell 2 ");
        assert_eq!(complete("tell 2 ", &roster, Lang::En), None);
        assert_eq!(complete("tell 2 sl", &roster, Lang::En), None);
    }
}
