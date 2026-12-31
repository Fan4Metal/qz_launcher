//! The player's rating (Elo) on qlstats.net, off until turned on in Settings:
//! asking for it sends the player's SteamID there.
//!
//! `https://qlstats.net/elo/<SteamID64>` answers in JSON without a key: the
//! rating and the number of games of each mode. `/elo_b/` is the site's second
//! list of ratings, of other games. A mode never played, or an account the
//! site does not know, comes as 900 with no games, which is no rating.
//!
//! The site gives no history, so the launcher keeps its own: a point for each
//! change seen, in `qlstats.json` beside the settings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::servers::Mode;

const FILE_NAME: &str = "qlstats.json";
const SITE: &str = "https://qlstats.net";
const TIMEOUT_MS: i32 = 15_000;
/// The answer for one player is under 1 KB.
const ANSWER_LIMIT: usize = 256 * 1024;
/// The changes kept for a mode, the oldest dropped first.
const HISTORY: usize = 1000;
/// SteamID64 of the account number 0.
const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;

/// The modes the site rates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RatedMode {
    Ca,
    Duel,
    Ffa,
    Tdm,
    Ctf,
    Ft,
    Ad,
}

impl RatedMode {
    pub const ALL: [Self; 7] = [
        Self::Ca,
        Self::Duel,
        Self::Ffa,
        Self::Tdm,
        Self::Ctf,
        Self::Ft,
        Self::Ad,
    ];

    /// Its name in the site's answer.
    fn key(self) -> &'static str {
        match self {
            Self::Ca => "ca",
            Self::Duel => "duel",
            Self::Ffa => "ffa",
            Self::Tdm => "tdm",
            Self::Ctf => "ctf",
            Self::Ft => "ft",
            Self::Ad => "ad",
        }
    }

    pub fn mode(self) -> Mode {
        match self {
            Self::Ca => Mode::ClanArena,
            Self::Duel => Mode::Duel,
            Self::Ffa => Mode::FreeForAll,
            Self::Tdm => Mode::TeamDeathmatch,
            Self::Ctf => Mode::CaptureTheFlag,
            Self::Ft => Mode::FreezeTag,
            Self::Ad => Mode::AttackDefend,
        }
    }
}

/// Which of the site's two lists of ratings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RatingList {
    #[default]
    A,
    B,
}

/// How often the rating is asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RatingInterval {
    /// Only by the refresh button.
    #[serde(rename = "manual")]
    Manual,
    #[serde(rename = "15m")]
    Minutes15,
    #[default]
    #[serde(rename = "30m")]
    Minutes30,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "3h")]
    Hours3,
    #[serde(rename = "1d")]
    Day,
}

impl RatingInterval {
    pub const ALL: [Self; 6] = [
        Self::Minutes15,
        Self::Minutes30,
        Self::Hour,
        Self::Hours3,
        Self::Day,
        Self::Manual,
    ];

    fn seconds(self) -> Option<u64> {
        match self {
            Self::Manual => None,
            Self::Minutes15 => Some(15 * 60),
            Self::Minutes30 => Some(30 * 60),
            Self::Hour => Some(3600),
            Self::Hours3 => Some(3 * 3600),
            Self::Day => Some(24 * 3600),
        }
    }

    /// How long to wait at `now` after the last request, at `asked` (Unix
    /// seconds; 0: never); `None` when it is not asked for by itself.
    pub fn wait(self, asked: u64, now: u64) -> Option<Duration> {
        let interval = self.seconds()?;
        // A clock set back must not put it off for longer than the interval.
        let passed = now.checked_sub(asked).unwrap_or(interval);
        Some(Duration::from_secs(interval.saturating_sub(passed)))
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Manual => tr!("By hand only", "Только вручную"),
            Self::Minutes15 => tr!("15 minutes", "15 минут"),
            Self::Minutes30 => tr!("30 minutes", "30 минут"),
            Self::Hour => tr!("1 hour", "1 час"),
            Self::Hours3 => tr!("3 hours", "3 часа"),
            Self::Day => tr!("Once a day", "Раз в сутки"),
        }
    }
}

/// Since when the change of the rating is counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeSpan {
    /// The last change seen.
    Last,
    Day,
    #[default]
    Week,
    Month,
}

impl ChangeSpan {
    pub const ALL: [Self; 4] = [Self::Last, Self::Day, Self::Week, Self::Month];

    fn seconds(self) -> Option<u64> {
        const DAY: u64 = 24 * 3600;
        match self {
            Self::Last => None,
            Self::Day => Some(DAY),
            Self::Week => Some(7 * DAY),
            Self::Month => Some(30 * DAY),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Last => tr!("Last change", "Последнее изменение"),
            Self::Day => tr!("24 hours", "Сутки"),
            Self::Week => tr!("7 days", "7 дней"),
            Self::Month => tr!("30 days", "30 дней"),
        }
    }

    /// The same beside the change itself.
    pub fn caption(self) -> &'static str {
        match self {
            Self::Last => tr!("last change", "последнее изменение"),
            Self::Day => tr!("in 24 hours", "за сутки"),
            Self::Week => tr!("in 7 days", "за 7 дней"),
            Self::Month => tr!("in 30 days", "за 30 дней"),
        }
    }
}

/// How much of the history the large chart shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChartSpan {
    #[serde(rename = "30")]
    Last30,
    #[serde(rename = "100")]
    Last100,
    #[default]
    #[serde(rename = "all")]
    All,
}

impl ChartSpan {
    pub const ALL: [Self; 3] = [Self::Last30, Self::Last100, Self::All];

    /// The place in a history of `count` changes that the chart begins at.
    pub fn start(self, count: usize) -> usize {
        match self {
            Self::Last30 => count.saturating_sub(30),
            Self::Last100 => count.saturating_sub(100),
            Self::All => 0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Last30 => "30",
            Self::Last100 => "100",
            Self::All => tr!("All", "Все"),
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Last30 => tr!("The last 30 changes", "Последние 30 изменений"),
            Self::Last100 => tr!("The last 100 changes", "Последние 100 изменений"),
            Self::All => tr!("The whole history", "Вся история"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rating {
    pub elo: i32,
    pub games: u32,
}

/// The modes with games played; the others have no rating.
pub type Ratings = BTreeMap<RatedMode, Rating>;

/// A rating as it was seen first, at `at` (Unix seconds).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub at: u64,
    pub elo: i32,
    pub games: u32,
}

/// The lowest and the highest rating seen, each when it was reached first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extremes {
    pub low: Point,
    pub high: Point,
}

impl Extremes {
    pub fn among(points: &[Point]) -> Option<Self> {
        let (&first, rest) = points.split_first()?;
        Some(rest.iter().fold(Self::of(first), |e, &p| e.with(p)))
    }

    fn of(point: Point) -> Self {
        Self {
            low: point,
            high: point,
        }
    }

    fn with(mut self, point: Point) -> Self {
        if point.elo < self.low.elo {
            self.low = point;
        }
        if point.elo > self.high.elo {
            self.high = point;
        }
        self
    }
}

/// What is known of an account in one of the lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Record {
    /// Unix seconds of the last answer.
    pub checked: u64,
    pub now: Ratings,
    pub history: BTreeMap<RatedMode, Vec<Point>>,
    /// The extremes of a history that points have been dropped from.
    dropped: BTreeMap<RatedMode, Extremes>,
}

impl Record {
    fn take(&mut self, ratings: Ratings, now: u64, keep_history: bool) {
        self.checked = now;
        if keep_history {
            for (&mode, rating) in &ratings {
                let points = self.history.entry(mode).or_default();
                if points
                    .last()
                    .is_none_or(|p| (p.elo, p.games) != (rating.elo, rating.games))
                {
                    points.push(Point {
                        at: now,
                        elo: rating.elo,
                        games: rating.games,
                    });
                    let extra = points.len().saturating_sub(HISTORY);
                    for point in points.drain(..extra) {
                        self.dropped
                            .entry(mode)
                            .and_modify(|e| *e = e.with(point))
                            .or_insert(Extremes::of(point));
                    }
                }
            }
        }
        self.now = ratings;
    }

    pub fn points(&self, mode: RatedMode) -> &[Point] {
        self.history.get(&mode).map_or(&[], Vec::as_slice)
    }

    /// The lowest and the highest rating since the history began.
    pub fn extremes(&self, mode: RatedMode) -> Option<Extremes> {
        let dropped = self.dropped.get(&mode).copied();
        self.points(mode).iter().fold(dropped, |found, &point| {
            Some(found.map_or(Extremes::of(point), |e| e.with(point)))
        })
    }

    /// The mode shown: the one chosen, else the one with the most games.
    pub fn shown_mode(&self, chosen: Option<RatedMode>) -> Option<RatedMode> {
        chosen.or_else(|| {
            // Of equals the first, as `max_by_key` alone gives the last.
            let most = self.now.iter().rev().max_by_key(|(_, r)| r.games)?;
            Some(*most.0)
        })
    }

    /// How the rating has changed over `span` by `now`; `None` until there
    /// is something to compare with. A history shorter than the span counts
    /// from its beginning.
    pub fn change(&self, mode: RatedMode, span: ChangeSpan, now: u64) -> Option<i32> {
        let points = self.points(mode);
        let (last, earlier) = points.split_last()?;
        let from = match span.seconds() {
            None => earlier.iter().rev().find(|p| p.elo != last.elo)?,
            Some(seconds) => {
                let start = now.saturating_sub(seconds);
                let before = points.iter().rev().find(|p| p.at <= start);
                before.or_else(|| earlier.first())?
            }
        };
        Some(last.elo - from.elo)
    }
}

/// `qlstats.json`: the last answers and the history.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    /// The Steam account last found by itself, shown until it is looked for again.
    pub account: Option<u64>,
    /// By `Store::key`.
    records: BTreeMap<String, Record>,
}

impl Store {
    fn key(account: u64, list: RatingList) -> String {
        match list {
            RatingList::A => account.to_string(),
            RatingList::B => format!("{account}/b"),
        }
    }

    pub fn record(&self, account: u64, list: RatingList) -> Option<&Record> {
        self.records.get(&Self::key(account, list))
    }

    pub fn take(
        &mut self,
        account: u64,
        list: RatingList,
        ratings: Ratings,
        now: u64,
        keep_history: bool,
    ) {
        self.records
            .entry(Self::key(account, list))
            .or_default()
            .take(ratings, now, keep_history);
    }

    fn file() -> Option<PathBuf> {
        Some(crate::settings::location().dir()?.join(FILE_NAME))
    }

    pub fn load() -> Self {
        Self::file().map_or_else(Self::default, |file| Self::load_from(&file))
    }

    fn load_from(file: &Path) -> Self {
        let Ok(bytes) = std::fs::read(file) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            // Kept aside, as the next answer would replace the history.
            log::error!("{}: {e}", file.display());
            let _ = std::fs::rename(file, file.with_extension("json.broken"));
            Self::default()
        })
    }

    pub fn save(&self) {
        let Some(file) = Self::file() else {
            return;
        };
        if let Err(e) = crate::settings::write_json(&file, self) {
            log::error!("cannot save {}: {e}", file.display());
        }
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Steam is not running and nobody has played Quake Live here.
    NoAccount,
    /// The player asked the site not to keep their games.
    Untracked,
    /// The network or the site; the technical reason.
    Site(String),
}

impl Problem {
    pub fn text(&self) -> &'static str {
        match self {
            Self::NoAccount => tr!("No Steam account found", "Аккаунт Steam не найден"),
            Self::Untracked => tr!(
                "QLStats does not track this account",
                "QLStats не ведёт этот аккаунт"
            ),
            Self::Site(_) => tr!("QLStats does not answer", "QLStats не отвечает"),
        }
    }
}

/// The page of the player; the site asks to sign in through Steam there.
pub fn profile_url(account: u64) -> String {
    format!("{SITE}/player/{account}")
}

/// Asks the site. Blocks: call it off the main thread.
pub fn fetch(account: u64, list: RatingList) -> Result<Ratings, Problem> {
    let path = match list {
        RatingList::A => "elo",
        RatingList::B => "elo_b",
    };
    let (status, body) = crate::win::https_get(
        &format!("{SITE}/{path}/{account}"),
        TIMEOUT_MS,
        ANSWER_LIMIT,
    )
    .map_err(|e| Problem::Site(e.to_string()))?;
    if status != 200 {
        return Err(Problem::Site(format!("HTTP {status}")));
    }
    parse(&body, account)
}

fn parse(body: &[u8], account: u64) -> Result<Ratings, Problem> {
    let answer: serde_json::Value =
        serde_json::from_slice(body).map_err(|e| Problem::Site(e.to_string()))?;
    let players = answer["players"]
        .as_array()
        .ok_or_else(|| Problem::Site("no players in the answer".into()))?;
    let id = account.to_string();
    let player = players
        .iter()
        .find(|p| p["steamid"].as_str() == Some(&id))
        .ok_or(Problem::Untracked)?;
    let rating = |mode: RatedMode| {
        let entry = &player[mode.key()];
        let games = u32::try_from(entry["games"].as_u64()?).ok()?;
        let elo = entry["elo"].as_f64()?.round() as i32;
        (games > 0).then_some((mode, Rating { elo, games }))
    };
    Ok(RatedMode::ALL.into_iter().filter_map(rating).collect())
}

/// The Steam accounts of this computer: the one signed in now, then those
/// that have played Quake Live here, the last one first. Looks through the
/// Steam libraries (`game_data::quake_live`): not for the main thread.
///
/// Steam's own list, `loginusers.vdf`, is not to be read: that is what
/// programs stealing accounts do, and an antivirus may stop the launcher.
pub fn accounts() -> Vec<u64> {
    let played = crate::game_data::quake_live()
        .map(|game| crate::import::players(&game))
        .unwrap_or_default();
    let played = played
        .iter()
        .filter_map(|dir| steam_id(dir.file_name()?.to_str()?))
        .collect();
    // 0 while Steam is not running.
    let active = windows_registry::CURRENT_USER
        .open(r"Software\Valve\Steam\ActiveProcess")
        .and_then(|key| key.get_u32("ActiveUser"))
        .unwrap_or(0);
    in_order(played, active)
}

/// The SteamID64 in what the player has typed: the number itself or the
/// address of a profile with it (`steamcommunity.com/profiles/<number>`).
pub fn steam_id(text: &str) -> Option<u64> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|digits| digits.len() == 17)
        .find_map(|digits| digits.parse().ok().filter(|&id| id > STEAM_ID_BASE))
}

fn in_order(mut accounts: Vec<u64>, active: u32) -> Vec<u64> {
    if active != 0 {
        let id = STEAM_ID_BASE + u64::from(active);
        accounts.retain(|&account| account != id);
        accounts.insert(0, id);
    }
    accounts
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: u64 = 76561190000000001;
    const DAY: u64 = 24 * 3600;

    fn ratings(mode: RatedMode, elo: i32, games: u32) -> Ratings {
        Ratings::from([(mode, Rating { elo, games })])
    }

    #[test]
    fn reads_the_answer_of_the_site() {
        let body = br#"{"untracked": [], "players": [{"steamid": "76561190000000001",
            "duel": {"games": 2048, "elo": 1844}, "ft": {"games": 0, "elo": 900},
            "ad": {"games": 0, "elo": 900}, "tdm": {"games": 15, "elo": 1299.6},
            "ca": {"games": 866, "elo": 1646}}], "deactivated": []}"#;
        let ratings = parse(body, ID).unwrap();
        // No games: 900 is not a rating. A mode left out is no error.
        assert_eq!(
            ratings.keys().copied().collect::<Vec<_>>(),
            [RatedMode::Ca, RatedMode::Duel, RatedMode::Tdm]
        );
        assert_eq!(
            ratings[&RatedMode::Duel],
            Rating {
                elo: 1844,
                games: 2048
            }
        );
        assert_eq!(ratings[&RatedMode::Tdm].elo, 1300);
        assert_eq!(parse(body, ID + 1), Err(Problem::Untracked));
        assert!(matches!(parse(b"<html>", ID), Err(Problem::Site(_))));
        assert!(matches!(parse(b"{}", ID), Err(Problem::Site(_))));
    }

    #[test]
    fn keeps_a_point_for_each_change() {
        let mut record = Record::default();
        record.take(ratings(RatedMode::Ca, 1500, 10), 100, true);
        record.take(ratings(RatedMode::Ca, 1500, 10), 200, true);
        record.take(ratings(RatedMode::Ca, 1512, 11), 300, true);
        let seen: Vec<_> = record.points(RatedMode::Ca).iter().map(|p| p.at).collect();
        assert_eq!(seen, [100, 300]);
        // Without the history only the present rating is kept.
        record.take(ratings(RatedMode::Ca, 1520, 12), 400, false);
        assert_eq!(record.points(RatedMode::Ca).len(), 2);
        assert_eq!(record.now[&RatedMode::Ca].elo, 1520);
        assert_eq!(record.checked, 400);
        for i in 0..HISTORY as u32 + 5 {
            record.take(ratings(RatedMode::Ca, 1000, 100 + i), 500, true);
        }
        assert_eq!(record.points(RatedMode::Ca).len(), HISTORY);
    }

    #[test]
    fn remembers_the_lowest_and_the_highest() {
        let mut record = Record::default();
        assert_eq!(record.extremes(RatedMode::Ca), None);
        let seen = |r: &Record| {
            let e = r.extremes(RatedMode::Ca).unwrap();
            ((e.low.elo, e.low.at), (e.high.elo, e.high.at))
        };
        let list = [1500, 1620, 1480, 1620, 1480, 1550];
        for (i, elo) in (1..).zip(list) {
            record.take(ratings(RatedMode::Ca, elo, i), i.into(), true);
        }
        // Of equals the first.
        assert_eq!(seen(&record), ((1480, 3), (1620, 2)));
        // They outlive the points they come from.
        for i in 0..HISTORY as u32 {
            record.take(ratings(RatedMode::Ca, 1550, 100 + i), 100, true);
        }
        assert!(record.points(RatedMode::Ca).iter().all(|p| p.elo == 1550));
        assert_eq!(seen(&record), ((1480, 3), (1620, 2)));
        let text = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<Record>(&text).unwrap(), record);
        // A file from before they were kept.
        let old = r#"{"history": {"ca": [{"at": 7, "elo": 1500, "games": 1}]}}"#;
        assert_eq!(
            seen(&serde_json::from_str(old).unwrap()),
            ((1500, 7), (1500, 7))
        );
    }

    #[test]
    fn counts_the_change_over_a_span() {
        let mut record = Record::default();
        let change = |r: &Record, span, now| r.change(RatedMode::Ca, span, now);
        let start = 100 * DAY;
        assert_eq!(change(&record, ChangeSpan::Week, start), None);
        record.take(ratings(RatedMode::Ca, 1500, 1), start, true);
        // Nothing to compare with on the first day.
        assert_eq!(change(&record, ChangeSpan::Week, start), None);
        assert_eq!(change(&record, ChangeSpan::Last, start), None);
        record.take(ratings(RatedMode::Ca, 1530, 2), start + DAY, true);
        record.take(ratings(RatedMode::Ca, 1520, 3), start + 10 * DAY, true);
        // The same rating after one more game is not a change.
        record.take(ratings(RatedMode::Ca, 1520, 4), start + 10 * DAY + 1, true);
        let now = start + 10 * DAY + 2;
        assert_eq!(change(&record, ChangeSpan::Last, now), Some(-10));
        assert_eq!(change(&record, ChangeSpan::Day, now), Some(-10));
        assert_eq!(change(&record, ChangeSpan::Week, now), Some(-10));
        assert_eq!(change(&record, ChangeSpan::Month, now), Some(20));
        // Long after the last game nothing has changed.
        assert_eq!(change(&record, ChangeSpan::Week, now + 60 * DAY), Some(0));
        assert_eq!(change(&record, ChangeSpan::Last, now + 60 * DAY), Some(-10));
    }

    #[test]
    fn shows_the_mode_played_most() {
        let mut record = Record::default();
        assert_eq!(record.shown_mode(None), None);
        record.now = Ratings::from([
            (RatedMode::Ca, Rating { elo: 1, games: 5 }),
            (RatedMode::Duel, Rating { elo: 1, games: 9 }),
            (RatedMode::Ctf, Rating { elo: 1, games: 9 }),
        ]);
        assert_eq!(record.shown_mode(None), Some(RatedMode::Duel));
        assert_eq!(record.shown_mode(Some(RatedMode::Ft)), Some(RatedMode::Ft));
    }

    #[test]
    fn waits_out_the_interval() {
        let interval = RatingInterval::Minutes15;
        let seconds = |n| Some(Duration::from_secs(n));
        assert_eq!(interval.wait(0, 1_000_000), seconds(0));
        assert_eq!(interval.wait(1_000_000, 1_000_100), seconds(800));
        assert_eq!(interval.wait(1_000_000, 1_009_000), seconds(0));
        assert_eq!(interval.wait(1_000_000, 900_000), seconds(0));
        assert_eq!(RatingInterval::Manual.wait(0, 1_000_000), None);
    }

    #[test]
    fn the_account_signed_in_comes_first() {
        let id = |n: u64| STEAM_ID_BASE + n;
        assert_eq!(in_order(vec![id(1), id(2)], 0), [id(1), id(2)]);
        assert_eq!(in_order(vec![id(1), id(2)], 2), [id(2), id(1)]);
        assert_eq!(in_order(vec![id(1)], 9), [id(9), id(1)]);
        assert!(in_order(Vec::new(), 0).is_empty());
    }

    #[test]
    fn reads_a_steam_id_typed_in() {
        let id = Some(76561197960265730);
        assert_eq!(steam_id(" 76561197960265730 "), id);
        let page = "https://steamcommunity.com/profiles/76561197960265730/";
        assert_eq!(steam_id(page), id);
        for wrong in [
            "",
            "7656119796026573",
            "765611979602657300",
            "12345678901234567",
        ] {
            assert_eq!(steam_id(wrong), None, "{wrong}");
        }
        assert_eq!(steam_id("https://steamcommunity.com/id/name"), None);
    }

    #[test]
    fn the_file_keeps_the_lists_apart() {
        let mut store = Store::default();
        store.take(ID, RatingList::A, ratings(RatedMode::Ca, 1500, 1), 1, true);
        store.take(ID, RatingList::B, ratings(RatedMode::Ca, 1300, 7), 2, true);
        let text = serde_json::to_string(&store).unwrap();
        let read: Store = serde_json::from_str(&text).unwrap();
        assert_eq!(read, store);
        let elo = |list| read.record(ID, list).unwrap().now[&RatedMode::Ca].elo;
        assert_eq!((elo(RatingList::A), elo(RatingList::B)), (1500, 1300));
    }

    /// Asks the site about an account that does not exist.
    #[test]
    #[ignore = "network"]
    fn asks_qlstats() {
        assert_eq!(fetch(ID, RatingList::A), Ok(Ratings::new()));
        assert_eq!(fetch(ID, RatingList::B), Ok(Ratings::new()));
    }
}
