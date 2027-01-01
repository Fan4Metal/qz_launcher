//! The reports of the matches played in Quake Zero, which the game keeps
//! itself (`cl_matches.c`) in `%LOCALAPPDATA%\quakezero\matches`. Three files
//! a match, by its GUID: `<guid>.json` (the match and the player's own
//! numbers), `<guid>.players.json` (everybody's) and `<guid>.events.json`
//! (each kill with its second). They are only read.
//!
//! The text is not always UTF-8: a long name is cut in the middle of a letter.
//! Fields are read one by one, each absent or odd one as zero, so that a
//! report of a later version still shows.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::servers::Mode;

/// A report is up to 1 MB in the game itself.
const FILE_LIMIT: u64 = 4 * 1024 * 1024;
const PICTURE_LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Loss,
    /// Left before the end; there are no numbers of the player's own.
    #[default]
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weapon {
    Gauntlet,
    MachineGun,
    Shotgun,
    Grenade,
    Rocket,
    Lightning,
    Railgun,
    Plasma,
    HeavyMachineGun,
    Nailgun,
    Proximity,
    Chaingun,
    Bfg,
}

impl Weapon {
    /// In the order of the game's weapon bar.
    const ALL: [(Self, &'static str); 13] = [
        (Self::Gauntlet, "GAUNTLET"),
        (Self::MachineGun, "MACHINEGUN"),
        (Self::Shotgun, "SHOTGUN"),
        (Self::Grenade, "GRENADE"),
        (Self::Rocket, "ROCKET"),
        (Self::Lightning, "LIGHTNING"),
        (Self::Railgun, "RAILGUN"),
        (Self::Plasma, "PLASMA"),
        (Self::HeavyMachineGun, "HMG"),
        (Self::Nailgun, "NAILGUN"),
        (Self::Proximity, "PROXMINE"),
        (Self::Chaingun, "CHAINGUN"),
        (Self::Bfg, "BFG"),
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Gauntlet => "Gauntlet",
            Self::MachineGun => "Machine Gun",
            Self::Shotgun => "Shotgun",
            Self::Grenade => "Grenade Launcher",
            Self::Rocket => "Rocket Launcher",
            Self::Lightning => "Lightning Gun",
            Self::Railgun => "Railgun",
            Self::Plasma => "Plasma Gun",
            Self::HeavyMachineGun => "Heavy Machine Gun",
            Self::Nailgun => "Nailgun",
            Self::Proximity => "Proximity Launcher",
            Self::Chaingun => "Chaingun",
            Self::Bfg => "BFG",
        }
    }
}

/// What a player did with a weapon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeaponStats {
    pub weapon: Weapon,
    pub shots: u32,
    pub hits: u32,
    pub kills: u32,
    /// Deaths by this weapon of others.
    pub deaths: u32,
    pub dealt: u32,
}

impl WeaponStats {
    /// The share of hits; none for a weapon that counts no shots (the
    /// gauntlet) or was not fired.
    pub fn accuracy(&self) -> Option<f32> {
        (self.shots > 0).then(|| (self.hits as f32 / self.shots as f32).min(1.))
    }
}

/// What is fought for on a map: the great items and the power-ups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    MegaHealth,
    RedArmor,
    YellowArmor,
    GreenArmor,
    Quad,
    BattleSuit,
    Haste,
    Invisibility,
    Regeneration,
}

impl Item {
    pub const ALL: [(Self, &'static str); 9] = [
        (Self::MegaHealth, "MEGA_HEALTH"),
        (Self::RedArmor, "RED_ARMOR"),
        (Self::YellowArmor, "YELLOW_ARMOR"),
        (Self::GreenArmor, "GREEN_ARMOR"),
        (Self::Quad, "QUAD"),
        (Self::BattleSuit, "BATTLESUIT"),
        (Self::Haste, "HASTE"),
        (Self::Invisibility, "INVIS"),
        (Self::Regeneration, "REGEN"),
    ];

    /// As the players write it, for a column.
    pub fn short(self) -> &'static str {
        match self {
            Self::MegaHealth => "MH",
            Self::RedArmor => "RA",
            Self::YellowArmor => "YA",
            Self::GreenArmor => "GA",
            Self::Quad => "Quad",
            Self::BattleSuit => "BS",
            Self::Haste => "Haste",
            Self::Invisibility => "Invis",
            Self::Regeneration => "Regen",
        }
    }

    /// In English in both languages, as in the game.
    pub fn label(self) -> &'static str {
        match self {
            Self::MegaHealth => "Mega Health",
            Self::RedArmor => "Red Armor",
            Self::YellowArmor => "Yellow Armor",
            Self::GreenArmor => "Green Armor",
            Self::Quad => "Quad Damage",
            Self::BattleSuit => "Battle Suit",
            Self::Haste => "Haste",
            Self::Invisibility => "Invisibility",
            Self::Regeneration => "Regeneration",
        }
    }
}

/// How often an item was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemStats {
    pub item: Item,
    pub times: u32,
    /// Milliseconds between its return and the taking, on average; none where
    /// the game does not tell: it does for the mega health and the armors, and
    /// writes 0 when only those lying there from the start were taken.
    pub delay: Option<u32>,
}

/// The medals that are the score of a mode with flags.
pub const CAPTURES: &str = "Capture";
pub const DEFENDS: &str = "Defend";
pub const ASSISTS: &str = "Assist";

/// The medals, by their names in the report and in the game.
const MEDALS: [(&str, &str); 16] = [
    ("EXCELLENT", "Excellent"),
    ("IMPRESSIVE", "Impressive"),
    ("HUMILIATION", "Humiliation"),
    ("ACCURACY", "Accuracy"),
    ("MIDAIR", "Midair"),
    ("REVENGE", "Revenge"),
    ("COMBOKILL", "Combo Kill"),
    ("RAMPAGE", "Rampage"),
    ("PERFORATED", "Perforated"),
    ("PERFECT", "Perfect"),
    ("QUADGOD", "Quad God"),
    ("HEADSHOT", "Headshot"),
    ("FIRSTFRAG", "First Frag"),
    ("CAPTURES", CAPTURES),
    ("DEFENDS", DEFENDS),
    ("ASSISTS", ASSISTS),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Player {
    pub id: String,
    /// With Quake's colour codes.
    pub name: String,
    /// 1 red, 2 blue, 0 without teams and for a spectator.
    pub team: u8,
    /// 1 for the first; `None` for who left before the end.
    pub rank: Option<u32>,
    /// In a race the best time in milliseconds, see `race_time`.
    pub score: i32,
    /// Seconds in the match.
    pub played: u32,
    pub kills: u32,
    pub deaths: u32,
    pub dealt: u32,
    pub taken: u32,
    pub streak: u32,
    pub medals: Vec<(&'static str, u32)>,
    pub weapons: Vec<WeaponStats>,
    /// Those taken at least once.
    pub items: Vec<ItemStats>,
    /// Flags taken from their stands.
    pub flags: u32,
    /// Teammates thawed in Freeze Tag; counted from the events.
    pub thaws: u32,
}

impl Player {
    fn read(value: &Value) -> Self {
        let number = |path: &[&str]| number(value, path);
        let count = |path: &[&str]| count(value, path);
        let weapons = Weapon::ALL.iter().map(|&(weapon, key)| {
            let of = |field| count(&["WEAPONS", key, field]);
            WeaponStats {
                weapon,
                shots: of("S"),
                hits: of("H"),
                kills: of("K"),
                deaths: of("D"),
                dealt: of("DG"),
            }
        });
        let items = Item::ALL.iter().map(|&(item, key)| ItemStats {
            item,
            times: count(&["PICKUPS", key]),
            delay: Some(count(&["ITEM_TIMING", key])).filter(|&ms| ms > 0),
        });
        let quit = number(&["QUIT"]) != 0;
        Self {
            id: text(value, "STEAM_ID"),
            name: text(value, "NAME"),
            team: match number(&["TEAM"]) {
                1 => 1,
                2 => 2,
                _ => 0,
            },
            rank: u32::try_from(number(&["RANK"]))
                .ok()
                .filter(|&rank| rank > 0 && !quit),
            score: number(&["SCORE"]) as i32,
            played: count(&["PLAY_TIME"]),
            kills: count(&["KILLS"]),
            deaths: count(&["DEATHS"]),
            dealt: count(&["DAMAGE", "DEALT"]),
            taken: count(&["DAMAGE", "TAKEN"]),
            streak: count(&["MAX_STREAK"]),
            medals: MEDALS
                .iter()
                .map(|&(key, name)| (name, count(&["MEDALS", key])))
                .filter(|&(_, n)| n > 0)
                .collect(),
            weapons: weapons
                .filter(|w| w.shots + w.kills + w.dealt > 0)
                .collect(),
            items: items.filter(|i| i.times > 0).collect(),
            flags: ["RED", "BLUE", "NEUTRAL"]
                .iter()
                .map(|flag| count(&[&format!("{flag}_FLAG_PICKUPS")]))
                .sum(),
            thaws: 0,
        }
    }

    /// What several did together: a team, or all of the match. Only what adds
    /// up is filled in: no name, place, streak or weapons.
    pub fn sum<'a>(players: impl Iterator<Item = &'a Player>) -> Self {
        let mut all = Self::default();
        for p in players {
            all.kills += p.kills;
            all.deaths += p.deaths;
            all.dealt += p.dealt;
            all.taken += p.taken;
            all.flags += p.flags;
            all.thaws += p.thaws;
            for &(name, times) in &p.medals {
                match all.medals.iter_mut().find(|m| m.0 == name) {
                    Some(medal) => medal.1 += times,
                    None => all.medals.push((name, times)),
                }
            }
            for one in &p.items {
                let Some(sum) = all.items.iter_mut().find(|i| i.item == one.item) else {
                    all.items.push(*one);
                    continue;
                };
                // The average of the averages, by how many each stands for.
                let waited = |i: &ItemStats| u64::from(i.delay.unwrap_or(0)) * u64::from(i.times);
                let times = sum.times + one.times;
                let delay = (waited(sum) + waited(one)) / u64::from(times.max(1));
                sum.delay = u32::try_from(delay).ok().filter(|&ms| ms > 0);
                sum.times = times;
            }
        }
        all
    }

    pub fn medal(&self, name: &str) -> u32 {
        self.medals.iter().find(|m| m.0 == name).map_or(0, |m| m.1)
    }

    pub fn item(&self, item: Item) -> Option<&ItemStats> {
        self.items.iter().find(|i| i.item == item)
    }

    /// The best time of a race in milliseconds; none for who did not finish.
    pub fn race_time(&self) -> Option<u32> {
        u32::try_from(self.score)
            .ok()
            .filter(|&ms| ms > 0 && self.score != i32::MAX)
    }

    /// Kills for a death, as the game counts it.
    pub fn ratio(&self) -> f32 {
        self.kills as f32 / self.deaths.max(1) as f32
    }
}

/// A match as the list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// The name of its files.
    pub guid: String,
    pub map: String,
    pub mode: Mode,
    /// The server's name, with Quake's colour codes.
    pub server: String,
    /// Why it ended, as the game wrote it.
    pub end: String,
    /// Unix seconds of its end.
    pub at: u64,
    /// Seconds.
    pub length: u32,
    /// The red and the blue team's, in a team mode.
    pub teams: Option<(i32, i32)>,
    pub outcome: Outcome,
    pub me: Option<Player>,
}

impl Match {
    fn read(guid: &str, value: &Value) -> Option<Self> {
        let map = text(value, "MAP");
        if map.is_empty() {
            return None;
        }
        let (mode, teams) = mode(&text(value, "GAME_TYPE"));
        let me = &value["PERSONAL_STATS"];
        Some(Self {
            guid: guid.to_owned(),
            map: map.to_lowercase(),
            mode,
            server: text(value, "SERVER_TITLE"),
            end: text(value, "EXIT_MSG").trim().to_owned(),
            at: value["TIME_PLAYED"].as_u64().unwrap_or(0) / 1000,
            length: count(value, &["GAME_LENGTH"]),
            teams: teams.then(|| {
                (
                    number(value, &["TSCORE0"]) as i32,
                    number(value, &["TSCORE1"]) as i32,
                )
            }),
            outcome: match value["STATUS"].as_str() {
                Some("WIN") => Outcome::Win,
                Some("LOSE") => Outcome::Loss,
                _ => Outcome::Quit,
            },
            me: me.is_object().then(|| Player::read(me)),
        })
    }

    /// Whether it is won or lost by all of a side, not a race for places.
    pub fn has_sides(&self) -> bool {
        self.teams.is_some() || self.mode == Mode::Duel
    }

    /// Whether all the words of `search` (lower case) are in its map, mode or server.
    pub fn matches(&self, search: &str) -> bool {
        let text = self.search_text();
        search.split_whitespace().all(|word| text.contains(word))
    }

    /// What a search looks in, in lower case.
    pub fn search_text(&self) -> String {
        format!(
            "{} {} {} {}",
            self.map,
            self.mode.short(),
            self.mode.label(),
            crate::servers::strip_colors(&self.server)
        )
        .to_lowercase()
    }
}

/// The mode of a report's `GAME_TYPE`, and whether it has teams.
fn mode(name: &str) -> (Mode, bool) {
    match name.to_ascii_uppercase().as_str() {
        "FFA" => (Mode::FreeForAll, false),
        "DUEL" => (Mode::Duel, false),
        "RACE" => (Mode::Race, false),
        "RR" => (Mode::RedRover, false),
        "TDM" => (Mode::TeamDeathmatch, true),
        "CA" => (Mode::ClanArena, true),
        "CTF" => (Mode::CaptureTheFlag, true),
        "1FCTF" => (Mode::OneFlag, true),
        "HARVESTER" | "HAR" => (Mode::Harvester, true),
        "FT" => (Mode::FreezeTag, true),
        "DOM" => (Mode::Domination, true),
        "AD" => (Mode::AttackDefend, true),
        _ => (Mode::Other, false),
    }
}

/// A kill, or a death without a killer.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Kill {
    /// Seconds from the start.
    at: u32,
    killer: String,
    victim: String,
    /// By one's own hand, or by the map.
    own: bool,
    /// Of one's own team.
    friendly: bool,
    /// Those of the two at that moment: a player may change it.
    killer_team: u8,
    victim_team: u8,
}

impl Kill {
    /// Whose frags it changes (the player, the team) and by how much: a death
    /// by one's own hand or by the map takes one off, as does a teammate killed.
    fn gain(&self) -> (&str, u8, i32) {
        if self.own {
            (&self.victim, self.victim_team, -1)
        } else if self.friendly {
            (&self.killer, self.killer_team, -1)
        } else {
            (&self.killer, self.killer_team, 1)
        }
    }
}

/// Who killed whom the most.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rival {
    pub name: String,
    pub times: u32,
}

/// The kills between a player and another one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Encounter {
    pub id: String,
    pub name: String,
    /// How often the player killed the other one, and was killed by them.
    pub killed: u32,
    pub killed_by: u32,
}

/// The rest of a report, read when it is opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// By their places, those who left last.
    pub players: Vec<Player>,
    kills: Vec<Kill>,
}

impl Details {
    fn new(players: &Value, events: &Value) -> Self {
        let list = |value: &Value, key: &str| value[key].as_array().cloned().unwrap_or_default();
        let mut players: Vec<Player> = list(players, "PLYR_STATS")
            .iter()
            .map(Player::read)
            .collect();
        players.sort_by_key(|p| (p.rank.unwrap_or(u32::MAX), std::cmp::Reverse(p.score)));
        let events = list(events, "PLYR_EVENTS");
        // In Freeze Tag a teammate thawed is told in the same way as a kill.
        let thaw = |e: &Value| e["MOD"].as_str() == Some("THAW");
        for event in events.iter().filter(|e| thaw(e)) {
            let id = text(&event["KILLER"], "ID");
            // Every bot has the id 0.
            if !matches!(id.as_str(), "" | "0")
                && let Some(p) = players.iter_mut().find(|p| p.id == id)
            {
                p.thaws += 1;
            }
        }
        let kills = events
            .iter()
            .filter(|e| e["VICTIM"].is_object() && !thaw(e))
            .map(|e| {
                let (killer, victim) = (&e["KILLER"], &e["VICTIM"]);
                let team = |who: &Value| u8::try_from(number(who, &["TEAM"])).unwrap_or(0);
                let same = |key| text(killer, key) == text(victim, key);
                Kill {
                    at: count(e, &["TIME"]),
                    killer: text(killer, "ID"),
                    victim: text(victim, "ID"),
                    // Bots differ only by the name.
                    own: !killer.is_object() || (same("ID") && same("NAME")),
                    friendly: team(victim) != 0 && team(killer) == team(victim),
                    killer_team: team(killer),
                    victim_team: team(victim),
                }
            })
            .collect();
        Self { players, kills }
    }

    fn line(&self, whose: impl Fn(&str, u8) -> bool) -> Vec<(u32, i32)> {
        let mut frags = 0;
        let mut line = vec![(0, 0)];
        for kill in &self.kills {
            let (id, team, gain) = kill.gain();
            if whose(id, team) {
                frags += gain;
                line.push((kill.at, frags));
            }
        }
        line
    }

    /// The frags of the player `id` as they came: `(second, frags so far)`.
    pub fn progress(&self, id: &str) -> Vec<(u32, i32)> {
        self.line(|who, _| who == id)
    }

    /// The same of a team, 1 or 2; in Team Deathmatch that is its score.
    pub fn team_progress(&self, team: u8) -> Vec<(u32, i32)> {
        self.line(|_, of| of == team)
    }

    /// Whom the player `id` met, in the order of the table. Teammates are left
    /// out, and the bots, which all have the id 0.
    pub fn encounters(&self, id: &str) -> Vec<Encounter> {
        let mut times: HashMap<&str, (u32, u32)> = HashMap::new();
        for kill in self.kills.iter().filter(|k| !k.friendly && !k.own) {
            if kill.killer == id {
                times.entry(&kill.victim).or_default().0 += 1;
            } else if kill.victim == id {
                times.entry(&kill.killer).or_default().1 += 1;
            }
        }
        self.players
            .iter()
            .filter(|p| p.id != id && !matches!(p.id.as_str(), "" | "0"))
            .filter_map(|p| {
                let &(killed, killed_by) = times.get(p.id.as_str())?;
                Some(Encounter {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    killed,
                    killed_by,
                })
            })
            .collect()
    }

    /// Whom the player `id` killed the most, and who killed them the most.
    pub fn rivals(&self, id: &str) -> (Option<Rival>, Option<Rival>) {
        let met = self.encounters(id);
        let most = |of: fn(&Encounter) -> u32| {
            // Of equals the one higher in the table.
            let one = met.iter().rev().max_by_key(|e| of(e))?;
            (of(one) > 0).then(|| Rival {
                name: one.name.clone(),
                times: of(one),
            })
        };
        (most(|e| e.killed), most(|e| e.killed_by))
    }
}

fn number(value: &Value, path: &[&str]) -> i64 {
    let value = path.iter().fold(value, |value, key| &value[*key]);
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|n| n as i64))
        .unwrap_or(0)
}

fn count(value: &Value, path: &[&str]) -> u32 {
    u32::try_from(number(value, path)).unwrap_or(0)
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// Where the game keeps the reports, whichever its own folder is.
pub fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"quakezero\matches"))
}

fn read_json(file: &Path) -> Result<Value, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(FILE_LIMIT).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&String::from_utf8_lossy(&bytes))
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// All the matches in `dir`, the last one first.
pub fn list(dir: &Path) -> Vec<Match> {
    let mut matches: Vec<Match> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let guid = name.strip_suffix(".json").filter(|g| !g.contains('.'))?;
            let value = read_json(&entry.path())
                .inspect_err(|e| log::warn!("match report: {e}"))
                .ok()?;
            Match::read(guid, &value)
        })
        .collect();
    matches.sort_by(|a, b| (b.at, &b.guid).cmp(&(a.at, &a.guid)));
    matches
}

/// The players and the kills of the match `guid`. Without its events the
/// report shows all the same.
pub fn details(dir: &Path, guid: &str) -> Result<Details, String> {
    let players = read_json(&dir.join(format!("{guid}.players.json")))?;
    let events = read_json(&dir.join(format!("{guid}.events.json"))).unwrap_or_else(|e| {
        log::warn!("match report: {e}");
        Value::Null
    });
    Ok(Details::new(&players, &events))
}

/// Whom the player met in the match `m`; nobody when it cannot be read.
pub fn encounters(dir: &Path, m: &Match) -> Vec<Encounter> {
    let Some(me) = &m.me else {
        return Vec::new();
    };
    match details(dir, &m.guid) {
        Ok(details) => details.encounters(&me.id),
        Err(e) => {
            log::warn!("match report: {e}");
            Vec::new()
        }
    }
}

/// The picture of a map (JPEG) from Quake Live's data in `base`.
pub fn picture(base: &Path, map: &str) -> Option<Vec<u8>> {
    let file = std::fs::File::open(base.join("pak00.pk3")).ok()?;
    let mut pak = zip::ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    let mut data = Vec::new();
    pak.by_name(&format!("levelshots/{map}.jpg"))
        .ok()?
        .take(PICTURE_LIMIT)
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn player(id: &str, rank: i32, score: i32) -> Value {
        json!({
            "STEAM_ID": id, "NAME": format!("^1{id}"), "RANK": rank, "SCORE": score,
            "QUIT": i32::from(rank < 0), "KILLS": 6, "DEATHS": 4,
            "DAMAGE": {"DEALT": 900, "TAKEN": 700},
            "MEDALS": {"EXCELLENT": 2, "IMPRESSIVE": 0},
            "WEAPONS": {
                "ROCKET": {"S": 10, "H": 4, "K": 5, "D": 1, "DG": 700},
                "GAUNTLET": {"S": 0, "H": 0, "K": 1, "D": 0, "DG": 100},
                "BFG": {"S": 0, "H": 0, "K": 0, "D": 2, "DG": 0}
            }
        })
    }

    fn kill(at: u32, killer: &str, victim: &str) -> Value {
        json!({"TIME": at, "MOD": "ROCKET", "KILLER": {"ID": killer, "TEAM": 0},
               "VICTIM": {"ID": victim, "TEAM": 0}})
    }

    #[test]
    fn reads_a_match() {
        let value = json!({
            "MAP": "Aerowalk", "GAME_TYPE": "FFA", "SERVER_TITLE": "^1Red ^7server",
            "EXIT_MSG": "Fraglimit hit.", "GAME_LENGTH": 418, "TIME_PLAYED": 1_798_486_912_000_u64,
            "STATUS": "WIN", "TSCORE0": 0, "PERSONAL_STATS": player("a", 1, 50)
        });
        let m = Match::read("x", &value).unwrap();
        assert_eq!(
            (m.map.as_str(), m.mode, m.length),
            ("aerowalk", Mode::FreeForAll, 418)
        );
        assert_eq!(
            (m.at, m.outcome, m.teams),
            (1_798_486_912, Outcome::Win, None)
        );
        let me = m.me.as_ref().unwrap();
        assert_eq!((me.rank, me.score, me.ratio()), (Some(1), 50, 1.5));
        assert_eq!(me.medals, [("Excellent", 2)]);
        // The BFG only killed the player.
        let weapons: Vec<_> = me
            .weapons
            .iter()
            .map(|w| (w.weapon, w.accuracy()))
            .collect();
        assert_eq!(
            weapons,
            [(Weapon::Gauntlet, None), (Weapon::Rocket, Some(0.4))]
        );
        assert!(m.matches("aero ffa") && m.matches("red server") && !m.matches("duel"));
    }

    #[test]
    fn a_match_left_or_of_a_later_version_is_read_too() {
        let value = json!({
            "MAP": "asylum", "GAME_TYPE": "CA", "STATUS": "QUIT", "PERSONAL_STATS": null,
            "TSCORE0": 10, "TSCORE1": 7, "GAME_LENGTH": -5, "SERVER_TITLE": 3
        });
        let m = Match::read("x", &value).unwrap();
        assert_eq!((m.teams, m.outcome), (Some((10, 7)), Outcome::Quit));
        assert_eq!((m.me, m.length, m.server.as_str()), (None, 0, ""));
        assert_eq!(mode("NEW MODE"), (Mode::Other, false));
        assert_eq!(Match::read("x", &json!({"GAME_TYPE": "FFA"})), None);
        assert_eq!(Match::read("x", &json!([])), None);
    }

    #[test]
    fn follows_the_frags_and_the_rivals() {
        let players =
            json!({"PLYR_STATS": [player("gone", -1, 9), player("b", 2, 1), player("a", 1, 2)]});
        let mut thaw = kill(9, "a", "b");
        thaw["MOD"] = "THAW".into();
        let events = json!({"PLYR_EVENTS": [
            kill(3, "a", "b"), kill(5, "b", "a"), kill(5, "a", "b"), kill(8, "a", "a"),
            {"TIME": 9, "MOD": "LAVA", "VICTIM": {"ID": "b", "TEAM": 0}},
            thaw, kill(12, "a", "gone"),
        ]});
        let d = Details::new(&players, &events);
        let ids: Vec<_> = d.players.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "gone"]);
        assert_eq!(d.progress("a"), [(0, 0), (3, 1), (5, 2), (8, 1), (12, 2)]);
        assert_eq!(d.progress("b"), [(0, 0), (5, 1), (9, 0)]);
        let (victim, killer) = d.rivals("a");
        assert_eq!(victim.map(|r| (r.name, r.times)), Some(("^1b".into(), 2)));
        assert_eq!(killer.map(|r| r.times), Some(1));
        assert_eq!(d.rivals("nobody"), (None, None));
        let met: Vec<_> = d.encounters("a").into_iter().collect();
        let met: Vec<_> = met
            .iter()
            .map(|e| (&e.id[..], e.killed, e.killed_by))
            .collect();
        assert_eq!(met, [("b", 2, 1), ("gone", 1, 0)]);
    }

    #[test]
    fn a_teammate_killed_is_not_a_frag() {
        let event = |killer, victim| {
            json!({"TIME": 1, "MOD": "ROCKET", "KILLER": {"ID": "a", "TEAM": killer},
                   "VICTIM": {"ID": "b", "TEAM": victim}})
        };
        let events = json!({"PLYR_EVENTS": [event(1, 2), event(1, 1)]});
        let d = Details::new(&json!({"PLYR_STATS": [player("b", 1, 0)]}), &events);
        assert_eq!(d.progress("a"), [(0, 0), (1, 1), (1, 0)]);
        assert_eq!(d.rivals("a").0.map(|r| r.times), Some(1));
    }

    #[test]
    fn reads_the_items_and_adds_them_up() {
        let with = |id, team, mega: u32, delay: u32, captures: u32| {
            let mut p = player(id, 1, 0);
            p["TEAM"] = team;
            p["PICKUPS"] = json!({"MEGA_HEALTH": mega, "RED_ARMOR": 1, "QUAD": 0, "AMMO": 7});
            p["ITEM_TIMING"] = json!({"MEGA_HEALTH": delay, "RED_ARMOR": 0});
            p["MEDALS"]["CAPTURES"] = captures.into();
            p["RED_FLAG_PICKUPS"] = captures.into();
            Player::read(&p)
        };
        let (a, b) = (
            with("a", 1.into(), 3, 2000, 0),
            with("b", 2.into(), 1, 6000, 2),
        );
        assert_eq!((a.team, with("c", 3.into(), 0, 0, 0).team), (1, 0));
        assert_eq!(a.items.len(), 2);
        // Only the one lying there from the start: no delay to tell of.
        assert_eq!(a.item(Item::RedArmor).unwrap().delay, None);
        assert_eq!(a.item(Item::Quad), None);
        let all = Player::sum([&a, &b].into_iter());
        let mega = all.item(Item::MegaHealth).unwrap();
        assert_eq!((mega.times, mega.delay), (4, Some(3000)));
        assert_eq!((all.kills, all.dealt, all.flags), (12, 1800, 2));
        assert_eq!((all.medal(CAPTURES), all.medal("Excellent")), (2, 4));
        assert_eq!(all.medal(ASSISTS), 0);
    }

    #[test]
    fn a_race_is_read_by_its_time() {
        let time = |score| Player::read(&player("a", 1, score)).race_time();
        assert_eq!(time(62_345), Some(62_345));
        assert_eq!([time(-1), time(0), time(i32::MAX)], [None; 3]);
    }

    #[test]
    fn follows_the_teams_and_counts_the_thawed() {
        let event = |at: u32, how: &str, killer: (&str, u8), victim: (&str, u8)| {
            json!({"TIME": at, "MOD": how,
                   "KILLER": {"ID": "0", "NAME": killer.0, "TEAM": killer.1},
                   "VICTIM": {"ID": "0", "NAME": victim.0, "TEAM": victim.1}})
        };
        let mut thaw = event(4, "THAW", ("a", 1), ("c", 1));
        thaw["KILLER"]["ID"] = "a".into();
        let events = json!({"PLYR_EVENTS": [
            event(1, "ROCKET", ("bot", 1), ("other bot", 2)),
            event(2, "ROCKET", ("bot", 1), ("bot", 1)),
            event(3, "ROCKET", ("other bot", 2), ("bot", 1)),
            thaw,
            {"TIME": 5, "MOD": "LAVA", "KILLER": null,
             "VICTIM": {"ID": "a", "NAME": "a", "TEAM": 2}},
        ]});
        let d = Details::new(&json!({"PLYR_STATS": [player("a", 1, 0)]}), &events);
        assert_eq!(d.team_progress(1), [(0, 0), (1, 1), (2, 0)]);
        assert_eq!(d.team_progress(2), [(0, 0), (3, 1), (5, 0)]);
        assert_eq!(d.players[0].thaws, 1);
    }

    #[test]
    fn lists_the_folder_with_a_name_cut_in_a_letter() {
        let dir = std::env::temp_dir().join(format!("qz_launcher_matches_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
        write("old.json", br#"{"MAP":"q3dm6","TIME_PLAYED":1000}"#);
        write(
            "new.json",
            b"{\"MAP\":\"q3dm17\",\"TIME_PLAYED\":5000,\"SERVER_TITLE\":\"\xD0\x9A\xD1\"}",
        );
        write("bad.json", b"{");
        write("new.players.json", br#"{"PLYR_STATS":[{"NAME":"a"}]}"#);
        write("index.txt", b"old\nnew\n");
        let found = list(&dir);
        let guids: Vec<_> = found.iter().map(|m| m.guid.as_str()).collect();
        assert_eq!(guids, ["new", "old"]);
        assert!(found[0].server.starts_with('К'));
        // No events: the players are shown all the same.
        assert_eq!(details(&dir, "new").unwrap().players.len(), 1);
        assert!(details(&dir, "old").is_err());
        assert!(list(&dir.join("none")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reads the reports of this computer; prints how the frags counted from
    /// the events agree with the scores.
    #[test]
    #[ignore = "needs matches played on this computer"]
    fn reads_the_real_reports() {
        let dir = dir().unwrap();
        let matches = list(&dir);
        let (mut same, mut all) = (0, 0);
        for m in &matches {
            let d = details(&dir, &m.guid).unwrap();
            assert!(!d.players.is_empty());
            for p in d.players.iter().filter(|p| p.rank.is_some() && p.id != "0") {
                all += 1;
                same += usize::from(d.progress(&p.id).last().unwrap().1 == p.score);
            }
        }
        println!("{} matches, {same} of {all} scores agree", matches.len());
        assert!(!matches.is_empty());
    }
}
