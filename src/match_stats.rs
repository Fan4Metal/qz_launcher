//! What many matches come to (`matches.rs`): the totals, by the mode, the map
//! and the week, the records and the rivals. Only counts, no window: the page
//! is `match_stats_page.rs`.

use std::collections::HashMap;

use crate::matches::{Encounter, Match, Outcome, Player, Weapon};
use crate::servers::Mode;

/// The weapons whose accuracy is followed, each with the shots below which it
/// says nothing.
pub const FOLLOWED: [(Weapon, u32); 3] = [
    (Weapon::Lightning, 150),
    (Weapon::Railgun, 20),
    (Weapon::Rocket, 30),
];

/// The matches a map needs to be called the best or the worst.
const ENOUGH: u32 = 3;

/// What some matches add up to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub matches: u32,
    pub wins: u32,
    /// Matches with places, and those among the first three.
    pub placed: u32,
    pub top: u32,
    pub kills: u32,
    pub deaths: u32,
    pub dealt: u64,
    pub played: u64,
    /// Hits and shots of `FOLLOWED`.
    accuracy: [(u32, u32); FOLLOWED.len()],
}

impl Tally {
    fn add(&mut self, m: &Match) {
        self.matches += 1;
        self.wins += u32::from(m.outcome == Outcome::Win);
        let Some(me) = &m.me else {
            return;
        };
        if let Some(rank) = me.rank.filter(|_| !m.has_sides()) {
            self.placed += 1;
            self.top += u32::from(rank <= 3);
        }
        self.kills += me.kills;
        self.deaths += me.deaths;
        self.dealt += u64::from(me.dealt);
        self.played += u64::from(me.played);
        for ((weapon, _), (hits, shots)) in FOLLOWED.iter().zip(&mut self.accuracy) {
            if let Some(w) = me.weapons.iter().find(|w| w.weapon == *weapon) {
                *hits += w.hits;
                *shots += w.shots;
            }
        }
    }

    /// 0–1.
    pub fn win_share(&self) -> f32 {
        self.wins as f32 / self.matches.max(1) as f32
    }

    pub fn ratio(&self) -> f32 {
        self.kills as f32 / self.deaths.max(1) as f32
    }

    fn a_minute(&self, n: f64) -> Option<f32> {
        (self.played >= 60).then(|| (n * 60. / self.played as f64) as f32)
    }

    pub fn damage_a_minute(&self) -> Option<f32> {
        self.a_minute(self.dealt as f64)
    }

    pub fn kills_a_minute(&self) -> Option<f32> {
        self.a_minute(f64::from(self.kills))
    }

    /// Of the `i`th of `FOLLOWED`, 0–1; none with too few shots.
    pub fn accuracy(&self, i: usize) -> Option<f32> {
        let (hits, shots) = self.accuracy[i];
        (shots >= FOLLOWED[i].1).then(|| hits as f32 / shots as f32)
    }
}

/// The best of a kind, and the match it was in.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub kind: RecordKind,
    pub value: f32,
    pub guid: String,
    pub map: String,
    /// Unix seconds.
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordKind {
    Kills,
    Streak,
    Damage,
    Ratio,
    Excellent,
    Impressive,
    /// Accuracy, 0–1.
    Lightning,
    Railgun,
}

impl RecordKind {
    const ALL: [Self; 8] = [
        Self::Kills,
        Self::Streak,
        Self::Damage,
        Self::Ratio,
        Self::Excellent,
        Self::Impressive,
        Self::Lightning,
        Self::Railgun,
    ];

    fn of(self, me: &Player) -> Option<f32> {
        let accuracy = |i: usize| {
            let (weapon, enough) = FOLLOWED[i];
            let w = me.weapons.iter().find(|w| w.weapon == weapon)?;
            w.accuracy().filter(|_| w.shots >= enough)
        };
        let value = match self {
            Self::Kills => me.kills as f32,
            Self::Streak => me.streak as f32,
            Self::Damage => me.dealt as f32,
            // One kill without a death is no record.
            Self::Ratio => (me.kills >= 10).then(|| me.ratio())?,
            Self::Excellent => me.medal("Excellent") as f32,
            Self::Impressive => me.medal("Impressive") as f32,
            Self::Lightning => accuracy(0)?,
            Self::Railgun => accuracy(1)?,
        };
        (value > 0.).then_some(value)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub all: Tally,
    /// The most played first.
    pub modes: Vec<(Mode, Tally)>,
    pub maps: Vec<(String, Tally)>,
    /// By the number of the week (`week_start`), the first one first; weeks
    /// without matches are not there.
    pub weeks: Vec<(u64, Tally)>,
    pub records: Vec<Record>,
}

impl Stats {
    /// Of matches from the last to the first.
    pub fn new<'a>(matches: impl Iterator<Item = &'a Match>) -> Self {
        fn at<K: PartialEq>(list: &mut Vec<(K, Tally)>, key: K) -> &mut Tally {
            let i = list.iter().position(|(k, _)| *k == key);
            let i = i.unwrap_or_else(|| {
                list.push((key, Tally::default()));
                list.len() - 1
            });
            &mut list[i].1
        }
        let mut stats = Self::default();
        let mut records: [Option<Record>; RecordKind::ALL.len()] = Default::default();
        for m in matches {
            stats.all.add(m);
            at(&mut stats.modes, m.mode).add(m);
            at(&mut stats.maps, m.map.clone()).add(m);
            at(&mut stats.weeks, week(m.at)).add(m);
            let Some(me) = &m.me else {
                continue;
            };
            for (kind, best) in RecordKind::ALL.into_iter().zip(&mut records) {
                let Some(value) = kind.of(me) else {
                    continue;
                };
                // Of equals the first one set, which comes last here.
                if best.as_ref().is_none_or(|b| value >= b.value) {
                    *best = Some(Record {
                        kind,
                        value,
                        guid: m.guid.clone(),
                        map: m.map.clone(),
                        at: m.at,
                    });
                }
            }
        }
        stats.records = records.into_iter().flatten().collect();
        stats
            .modes
            .sort_by_key(|(_, t)| std::cmp::Reverse(t.matches));
        stats
            .maps
            .sort_by(|(a, s), (b, t)| t.matches.cmp(&s.matches).then_with(|| a.cmp(b)));
        stats.weeks.sort_by_key(|&(week, _)| week);
        stats
    }

    /// The places in `maps` of the best and the worst one by the K/D; none
    /// unless two were played enough.
    pub fn best_and_worst(&self) -> Option<(usize, usize)> {
        let mut played: Vec<usize> = (0..self.maps.len())
            .filter(|&i| self.maps[i].1.matches >= ENOUGH && self.maps[i].1.kills > 0)
            .collect();
        played.sort_by(|&a, &b| self.maps[b].1.ratio().total_cmp(&self.maps[a].1.ratio()));
        match played[..] {
            [best, .., worst] => Some((best, worst)),
            _ => None,
        }
    }
}

/// The week a moment is in, from Monday to Sunday.
fn week(at: u64) -> u64 {
    // 1 January 1970 was a Thursday.
    (at / 86_400 + 3) / 7
}

/// Unix seconds of a week's Monday.
pub fn week_start(week: u64) -> u64 {
    (week * 7).saturating_sub(3) * 86_400
}

/// The encounters of several matches put together, by the last name of each;
/// `matches` go from the last to the first.
pub fn rivals<'a>(matches: impl Iterator<Item = &'a Vec<Encounter>>) -> Vec<Encounter> {
    let mut all: Vec<Encounter> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for met in matches.flatten() {
        match places.get(met.id.as_str()) {
            Some(&i) => {
                all[i].killed += met.killed;
                all[i].killed_by += met.killed_by;
            }
            None => {
                places.insert(&met.id, all.len());
                all.push(met.clone());
            }
        }
    }
    all
}

/// The first `count` by `of`, those with none left out.
pub fn most(rivals: &[Encounter], count: usize, of: fn(&Encounter) -> u32) -> Vec<&Encounter> {
    let mut list: Vec<&Encounter> = rivals.iter().filter(|e| of(e) > 0).collect();
    list.sort_by_key(|e| std::cmp::Reverse(of(e)));
    list.truncate(count);
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matches::WeaponStats;

    const MONDAY: u64 = 1_798_416_000;

    fn a_match(guid: &str, map: &str, at: u64, rank: u32, kills: u32, deaths: u32) -> Match {
        Match {
            guid: guid.into(),
            map: map.into(),
            mode: Mode::FreeForAll,
            server: String::new(),
            end: String::new(),
            at,
            length: 600,
            teams: None,
            outcome: if rank == 1 {
                Outcome::Win
            } else {
                Outcome::Loss
            },
            me: Some(Player {
                rank: Some(rank),
                kills,
                deaths,
                dealt: kills * 100,
                played: 300,
                weapons: vec![WeaponStats {
                    weapon: Weapon::Railgun,
                    shots: 15,
                    hits: kills.min(15),
                    kills: 0,
                    deaths: 0,
                    dealt: 0,
                }],
                ..Default::default()
            }),
        }
    }

    #[test]
    fn adds_matches_up() {
        let mut left = a_match("left", "q3dm6", MONDAY + 9, 1, 0, 0);
        (left.outcome, left.me) = (Outcome::Quit, None);
        let list = [
            left,
            a_match("c", "q3dm6", MONDAY + 5, 1, 12, 4),
            a_match("b", "q3dm17", MONDAY - 1, 4, 6, 12),
            a_match("a", "q3dm6", MONDAY - 2, 3, 12, 8),
        ];
        let stats = Stats::new(list.iter());
        let all = stats.all;
        assert_eq!((all.matches, all.wins, all.placed, all.top), (4, 1, 3, 2));
        assert_eq!((all.win_share(), all.ratio()), (0.25, 1.25));
        assert_eq!(all.damage_a_minute(), Some(200.));
        assert_eq!(all.kills_a_minute(), Some(2.));
        assert_eq!((all.accuracy(0), all.accuracy(1)), (None, Some(30. / 45.)));
        let maps: Vec<_> = stats
            .maps
            .iter()
            .map(|(m, t)| (&m[..], t.matches))
            .collect();
        assert_eq!(maps, [("q3dm6", 3), ("q3dm17", 1)]);
        assert_eq!(stats.modes.len(), 1);
        let weeks: Vec<_> = stats.weeks.iter().map(|(w, t)| (*w, t.matches)).collect();
        let this = week(MONDAY);
        assert_eq!(weeks, [(this - 1, 2), (this, 2)]);
        assert_eq!(week_start(this), MONDAY);
        // The first of the two with 12 kills; too few shots for an accuracy.
        let kills = &stats.records[0];
        assert_eq!((kills.kind, &kills.guid[..]), (RecordKind::Kills, "a"));
        assert!(stats.records.iter().all(|r| r.kind != RecordKind::Railgun));
        assert_eq!(Stats::new([].iter()), Stats::default());
    }

    #[test]
    fn names_the_best_and_the_worst_map() {
        let of = |map: &str, kills, times: usize| {
            let map = map.to_owned();
            (0..times).map(move |_| a_match("", &map, MONDAY, 5, kills, 10))
        };
        let mut list: Vec<Match> = of("good", 20, 3).chain(of("once", 90, 1)).collect();
        assert_eq!(Stats::new(list.iter()).best_and_worst(), None);
        list.extend(of("bad", 5, 4));
        let stats = Stats::new(list.iter());
        let (best, worst) = stats.best_and_worst().unwrap();
        assert_eq!(
            (&stats.maps[best].0[..], &stats.maps[worst].0[..]),
            ("good", "bad")
        );
    }

    #[test]
    fn puts_the_rivals_together() {
        let met = |id: &str, name: &str, killed, killed_by| Encounter {
            id: id.into(),
            name: name.into(),
            killed,
            killed_by,
        };
        let last = vec![met("1", "new name", 2, 5), met("2", "b", 4, 0)];
        let first = vec![met("1", "old name", 3, 1)];
        let all = rivals([&last, &first].into_iter());
        assert_eq!(all, [met("1", "new name", 5, 6), met("2", "b", 4, 0)]);
        assert_eq!(most(&all, 1, |e| e.killed)[0].id, "1");
        assert_eq!(most(&all, 5, |e| e.killed_by).len(), 1);
    }
}
