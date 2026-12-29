//! A server of the browser: what Steam or an A2S query told of it, the
//! game mode read from that, and the list's sorting and filtering.

use std::net::SocketAddrV4;

use crate::geo::Country;

/// Where the server came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Steam's internet list.
    Steam,
    /// A favourite queried directly (A2S).
    Direct,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    /// The game's address, the one `+connect` takes.
    pub addr: SocketAddrV4,
    /// Steam's query port (A2S), usually the game's.
    pub query_port: u16,
    pub name: String,
    pub map: String,
    /// The game's description: Quake Live gives the mode here ("Clan Arena").
    pub game: String,
    pub tags: String,
    pub players: u32,
    pub max_players: u32,
    pub bots: u32,
    pub password: bool,
    /// Round trip in milliseconds; `None` when unknown.
    pub ping: Option<u32>,
    pub source: Source,
}

impl Server {
    pub fn new(addr: SocketAddrV4, source: Source) -> Self {
        Self {
            addr,
            query_port: addr.port(),
            name: String::new(),
            map: String::new(),
            game: String::new(),
            tags: String::new(),
            players: 0,
            max_players: 0,
            bots: 0,
            password: false,
            ping: None,
            source,
        }
    }

    /// A server known only by its address, until it answers.
    pub fn placeholder(addr: SocketAddrV4) -> Self {
        Self::new(addr, Source::Direct)
    }

    /// The country of the server's address, from the built-in table.
    pub fn country(&self) -> Option<Country> {
        crate::geo::country(*self.addr.ip())
    }

    pub fn query_addr(&self) -> std::net::SocketAddr {
        SocketAddrV4::new(*self.addr.ip(), self.query_port).into()
    }

    /// Real players: Steam counts bots among them.
    pub fn humans(&self) -> u32 {
        self.players.saturating_sub(self.bots)
    }

    pub fn is_full(&self) -> bool {
        self.max_players > 0 && self.players >= self.max_players
    }

    pub fn mode(&self) -> Mode {
        Mode::detect(&self.game, &self.tags)
    }

    /// The name without Quake's colour codes (`^1`…), for sorting and search.
    pub fn plain_name(&self) -> String {
        strip_colors(&self.name)
    }

    fn instagib_base(&self) -> Mode {
        let game = self.game.to_ascii_lowercase();
        let base = game.replace("instagib", "").replace("insta", "");
        match base.trim() {
            "ca" => Mode::ClanArena,
            name => Mode::detect(name, ""),
        }
    }

    /// The mode has rounds (see `Mode::has_rounds`): InstaGib by the mode
    /// it is played in.
    pub fn has_rounds(&self) -> bool {
        match self.mode() {
            Mode::InstaGib => self.instagib_base().has_rounds(),
            mode => mode.has_rounds(),
        }
    }

    /// Fills the fields an A2S answer gives; the address and the source stay.
    pub fn apply_info(&mut self, info: &crate::a2s::Info, ping: u32) {
        self.name = info.name.clone();
        self.map = info.map.to_ascii_lowercase();
        self.game = info.game.clone();
        self.tags = info.keywords.clone();
        self.players = info.players;
        self.max_players = info.max_players;
        self.bots = info.bots;
        self.password = info.password;
        self.ping = Some(ping);
    }
}

/// Quake Live's game modes, as the servers' description names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mode {
    ClanArena,
    Duel,
    FreeForAll,
    TeamDeathmatch,
    CaptureTheFlag,
    FreezeTag,
    Race,
    InstaGib,
    Domination,
    AttackDefend,
    OneFlag,
    Harvester,
    RedRover,
    Other,
}

impl Mode {
    /// The modes offered by the filter, most played first.
    pub const FILTER: [Mode; 9] = [
        Mode::ClanArena,
        Mode::Duel,
        Mode::FreeForAll,
        Mode::TeamDeathmatch,
        Mode::CaptureTheFlag,
        Mode::FreezeTag,
        Mode::Race,
        Mode::InstaGib,
        Mode::Other,
    ];

    pub fn detect(game: &str, tags: &str) -> Mode {
        let game = game.to_ascii_lowercase();
        let has = |s: &str| game.contains(s);
        // InstaGib servers name the base mode too ("InstaGib Clan Arena"),
        // and the instagib tag; InstaGib is what a player looks for.
        if has("insta")
            || tags
                .split(',')
                .any(|t| t.trim().eq_ignore_ascii_case("instagib"))
        {
            return Mode::InstaGib;
        }
        if has("clan arena") {
            Mode::ClanArena
        } else if has("duel") || has("tourney") {
            Mode::Duel
        } else if has("free for all") || has("free-for-all") || game == "ffa" {
            Mode::FreeForAll
        } else if has("team deathmatch") || game == "tdm" {
            Mode::TeamDeathmatch
        } else if has("capture the flag") || game == "ctf" {
            Mode::CaptureTheFlag
        } else if has("freeze") {
            Mode::FreezeTag
        } else if has("race") {
            Mode::Race
        } else if has("domination") {
            Mode::Domination
        } else if has("attack") && has("defend") {
            Mode::AttackDefend
        } else if has("1-flag") || has("one flag") {
            Mode::OneFlag
        } else if has("harvester") {
            Mode::Harvester
        } else if has("red rover") {
            Mode::RedRover
        } else {
            Mode::Other
        }
    }

    /// Who is out of the round watches until the next one, like a
    /// spectator; an unknown mode may be such a one.
    fn has_rounds(self) -> bool {
        matches!(
            self,
            Mode::ClanArena
                | Mode::FreezeTag
                | Mode::AttackDefend
                | Mode::RedRover
                | Mode::InstaGib
                | Mode::Other
        )
    }

    /// The short name players use.
    pub fn short(self) -> &'static str {
        match self {
            Mode::ClanArena => "CA",
            Mode::Duel => "Duel",
            Mode::FreeForAll => "FFA",
            Mode::TeamDeathmatch => "TDM",
            Mode::CaptureTheFlag => "CTF",
            Mode::FreezeTag => "FT",
            Mode::Race => "Race",
            Mode::InstaGib => self.label(),
            Mode::Domination => "DOM",
            Mode::AttackDefend => "A&D",
            Mode::OneFlag => "1FCTF",
            Mode::Harvester => "HAR",
            Mode::RedRover => "RR",
            Mode::Other => "—",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::ClanArena => "Clan Arena",
            Mode::Duel => "Duel",
            Mode::FreeForAll => "Free For All",
            Mode::TeamDeathmatch => "Team Deathmatch",
            Mode::CaptureTheFlag => "Capture The Flag",
            Mode::FreezeTag => "Freeze Tag",
            Mode::Race => "Race",
            Mode::InstaGib => "InstaGib",
            Mode::Domination => "Domination",
            Mode::AttackDefend => "Attack & Defend",
            Mode::OneFlag => "One Flag CTF",
            Mode::Harvester => "Harvester",
            Mode::RedRover => "Red Rover",
            Mode::Other => crate::tr!("Other", "Другие"),
        }
    }

    /// The filter's group: rare modes go under "Other".
    pub fn group(self) -> Mode {
        if Mode::FILTER.contains(&self) {
            self
        } else {
            Mode::Other
        }
    }
}

/// `text` without Quake's colour codes, and `(byte range, code)` for each
/// run a code colours. Read as the game does (`Q_IsColorString`): a code is
/// `^` and an ASCII letter or digit, any other `^` is a plain character, so
/// `^^0V` is a caret and a black V.
pub fn color_runs(text: &str) -> (String, Vec<(std::ops::Range<usize>, char)>) {
    let mut out = String::with_capacity(text.len());
    let mut runs = Vec::new();
    let mut current: Option<(usize, char)> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '^'
            && let Some(code) = chars.next_if(char::is_ascii_alphanumeric)
        {
            if let Some((start, code)) = current.replace((out.len(), code))
                && out.len() > start
            {
                runs.push((start..out.len(), code));
            }
            continue;
        }
        out.push(c);
    }
    if let Some((start, code)) = current
        && out.len() > start
    {
        runs.push((start..out.len(), code));
    }
    (out, runs)
}

/// `text` without Quake's colour codes.
pub fn strip_colors(text: &str) -> String {
    color_runs(text).0
}

/// Parses `host:port` (an IPv4 address; the port 27960 when missing).
pub fn parse_addr(text: &str) -> Option<SocketAddrV4> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(addr) = text.parse::<SocketAddrV4>() {
        return Some(addr);
    }
    text.parse::<std::net::Ipv4Addr>()
        .ok()
        .map(|ip| SocketAddrV4::new(ip, 27960))
}

/// What is asked for in `text`: a `connect` command, as the game and other
/// programs give it, a `steam://connect` link, or the text itself.
fn asked_for(text: &str) -> &str {
    let text = text.trim();
    let bare = text.trim_start_matches(['/', '\\']);
    let after = |start: &str| {
        let head = bare.get(..start.len())?;
        head.eq_ignore_ascii_case(start)
            .then(|| bare[start.len()..].trim_start())
    };
    let Some(rest) = after("steam://connect/").or_else(|| after("connect ")) else {
        return text;
    };
    // A password or another command after the address.
    let end = rest.find([';', '/', ' ']).unwrap_or(rest.len());
    rest[..end].trim_matches('"')
}

/// The address typed or pasted into the search: `ip:port` or a `connect`
/// command with it.
pub fn typed_addr(text: &str) -> Option<SocketAddrV4> {
    parse_addr(asked_for(text))
}

/// The columns the list sorts by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    Name,
    Mode,
    Country,
    Map,
    #[default]
    Players,
    Ping,
}

/// Orders `servers` by `key`; players and ping put the best first
/// (most players, lowest ping) unless `reverse`.
pub fn sort(servers: &mut [Server], key: SortKey, reverse: bool) {
    let unknown = u32::MAX;
    servers.sort_by(|a, b| {
        let order = match key {
            SortKey::Name => a
                .plain_name()
                .to_lowercase()
                .cmp(&b.plain_name().to_lowercase()),
            SortKey::Mode => a.mode().cmp(&b.mode()),
            SortKey::Country => country_key(a).cmp(&country_key(b)),
            SortKey::Map => a.map.cmp(&b.map),
            SortKey::Players => b.humans().cmp(&a.humans()).then(b.players.cmp(&a.players)),
            SortKey::Ping => a.ping.unwrap_or(unknown).cmp(&b.ping.unwrap_or(unknown)),
        };
        // Ties keep a stable, useful order: busier first, then nearer.
        let order = order
            .then(b.humans().cmp(&a.humans()))
            .then(a.ping.unwrap_or(unknown).cmp(&b.ping.unwrap_or(unknown)));
        if reverse { order.reverse() } else { order }
    });
}

/// Servers of no known country after the others.
fn country_key(server: &Server) -> (bool, Option<Country>) {
    let country = server.country();
    (country.is_none(), country)
}

/// What the list shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    /// Words looked for in the name, map, address, mode and country.
    pub search: String,
    /// The modes shown; empty shows all.
    pub modes: Vec<Mode>,
    /// The countries shown; empty shows all.
    pub countries: Vec<Country>,
    pub hide_empty: bool,
    pub hide_full: bool,
    pub hide_password: bool,
    /// Inclusive limit in milliseconds. An unmeasured server cannot meet it.
    pub max_ping: Option<u32>,
}

impl Filter {
    pub const PING_RANGE: std::ops::RangeInclusive<u32> = 1..=125;

    pub fn accepts(&self, server: &Server) -> bool {
        if self.hide_empty && server.humans() == 0 {
            return false;
        }
        if self.hide_full && server.is_full() {
            return false;
        }
        if self.hide_password && server.password {
            return false;
        }
        if let Some(max) = self.max_ping
            && server.ping.is_none_or(|ping| ping > max)
        {
            return false;
        }
        if !self.modes.is_empty() && !self.modes.contains(&server.mode().group()) {
            return false;
        }
        if !self.countries.is_empty()
            && !server
                .country()
                .is_some_and(|c| self.countries.contains(&c))
        {
            return false;
        }
        let search = asked_for(&self.search).to_lowercase();
        if search.is_empty() {
            return true;
        }
        let mode = server.mode();
        let mut hay = format!(
            "{} {} {} {} {}",
            server.plain_name().to_lowercase(),
            server.map,
            server.addr,
            mode.short().to_lowercase(),
            server
                .country()
                .map(|c| c.name().to_lowercase())
                .unwrap_or_default()
        );
        if mode == Mode::InstaGib {
            let base = server.instagib_base();
            if base != Mode::Other {
                hay.push_str(" i");
                hay.push_str(&base.short().to_ascii_lowercase());
            }
        }
        search.split_whitespace().all(|word| hay.contains(word))
    }
}

/// How long a player has been on the server: "2 h 57 min", "45 min".
pub fn play_time(seconds: f32) -> String {
    play_time_in(crate::i18n::lang(), seconds)
}

fn play_time_in(lang: crate::i18n::Lang, seconds: f32) -> String {
    let minutes = (seconds.max(0.0) / 60.0) as u32;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    let (h, min) = match lang {
        crate::i18n::Lang::En => ("h", "min"),
        crate::i18n::Lang::Ru => ("ч", "мин"),
    };
    if hours > 0 {
        format!("{hours} {h} {minutes} {min}")
    } else {
        format!("{minutes} {min}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instagib_has_the_rounds_of_its_mode() {
        let mut server = Server::placeholder("1.2.3.4:27960".parse().unwrap());
        for (game, rounds) in [
            ("Clan Arena", true),
            ("Free For All", false),
            ("InstaGib Clan Arena", true),
            ("InstaGib Free For All", false),
            ("Something new", true),
        ] {
            server.game = game.into();
            assert_eq!(server.has_rounds(), rounds, "{game}");
        }
    }

    #[test]
    fn formats_the_play_time() {
        use crate::i18n::Lang;
        assert_eq!(play_time_in(Lang::En, 0.0), "0 min");
        assert_eq!(play_time_in(Lang::En, 59.0 * 60.0 + 30.0), "59 min");
        assert_eq!(play_time_in(Lang::En, 3600.0), "1 h 0 min");
        assert_eq!(play_time_in(Lang::Ru, 177.0 * 60.0), "2 ч 57 мин");
        assert_eq!(play_time_in(Lang::Ru, -5.0), "0 мин");
    }
    fn server(name: &str, players: u32, ping: Option<u32>) -> Server {
        let mut s = Server::new("1.2.3.4:27960".parse().unwrap(), Source::Steam);
        s.name = name.into();
        s.players = players;
        s.max_players = 16;
        s.ping = ping;
        s
    }

    #[test]
    fn detects_modes() {
        assert_eq!(Mode::detect("Clan Arena", ""), Mode::ClanArena);
        assert_eq!(Mode::detect("Duel", ""), Mode::Duel);
        assert_eq!(Mode::detect("Free For All", ""), Mode::FreeForAll);
        assert_eq!(Mode::detect("Freeze Tag", ""), Mode::FreezeTag);
        assert_eq!(Mode::detect("Clan Arena", "ca,instagib"), Mode::InstaGib);
        assert_eq!(Mode::detect("Domination", ""), Mode::Domination);
        assert_eq!(Mode::Domination.group(), Mode::Other);
        assert_eq!(Mode::detect("", ""), Mode::Other);
    }

    #[test]
    fn strips_colour_codes() {
        assert_eq!(strip_colors("^1Red ^7Server"), "Red Server");
        assert_eq!(strip_colors("^xLetter ^Zcodes"), "Letter codes");
        // Only a letter or a digit makes a code.
        assert_eq!(strip_colors("a^^1b"), "a^b");
        assert_eq!(strip_colors("^_^ ^я"), "^_^ ^я");
        assert_eq!(strip_colors("end^"), "end^");
    }

    #[test]
    fn colours_runs_as_the_game_does() {
        assert_eq!(
            color_runs("^^0V^1aNeK"),
            ("^VaNeK".into(), vec![(1..2, '0'), (2..6, '1')])
        );
        // A code with nothing after it colours nothing.
        assert_eq!(color_runs("a^1^2b^7"), ("ab".into(), vec![(1..2, '2')]));
    }

    #[test]
    fn parses_addresses() {
        assert_eq!(parse_addr("1.2.3.4:27961").unwrap().port(), 27961);
        assert_eq!(parse_addr(" 1.2.3.4 ").unwrap().port(), 27960);
        assert!(parse_addr("example.com:27960").is_none());
        assert!(parse_addr("").is_none());
        for text in [
            "1.2.3.4:27961",
            " connect 1.2.3.4:27961 ",
            "/connect 1.2.3.4:27961",
            "\\CONNECT  \"1.2.3.4:27961\"; password x",
            "steam://connect/1.2.3.4:27961/x",
        ] {
            assert_eq!(typed_addr(text), parse_addr("1.2.3.4:27961"), "{text}");
        }
        assert_eq!(typed_addr("connect 1.2.3.4").unwrap().port(), 27960);
        for text in ["connect", "connected 1.2.3.4", "connect me", "жжжжжжжжж"] {
            assert_eq!(typed_addr(text), None, "{text}");
        }
    }

    #[test]
    fn sorts_busy_and_near_first() {
        let mut list = vec![
            server("b", 2, Some(80)),
            server("a", 8, Some(40)),
            server("c", 8, Some(20)),
        ];
        sort(&mut list, SortKey::Players, false);
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["c", "a", "b"]);
        sort(&mut list, SortKey::Ping, false);
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["c", "a", "b"]);
        sort(&mut list, SortKey::Name, true);
        let names: Vec<_> = list.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["c", "b", "a"]);
    }

    #[test]
    fn instagib_groups_variants_but_search_distinguishes_them() {
        let mut s = server("Arena", 3, Some(30));
        let mut filter = Filter {
            modes: vec![Mode::InstaGib],
            ..Filter::default()
        };
        for (game, tags, alias) in [
            ("InstaGib Free For All", "", "iFFA"),
            ("InstaGib FFA", "", "iFFA"),
            ("Clan Arena", "ca,instagib", "iCA"),
            ("InstaGib Capture The Flag", "", "iCTF"),
        ] {
            s.game = game.into();
            s.tags = tags.into();
            assert_eq!(s.mode().short(), "InstaGib");
            filter.search = "InstaGib".into();
            assert!(filter.accepts(&s));
            for query in ["iFFA", "iCA", "iCTF"] {
                filter.search = query.into();
                assert_eq!(filter.accepts(&s), query == alias, "{game} / {query}");
            }
        }
    }

    #[test]
    fn filters_by_words_and_flags() {
        let mut s = server("^2Moscow ^7CA", 3, Some(30));
        s.map = "bloodrun".into();
        s.game = "Clan Arena".into();
        let mut f = Filter::default();
        assert!(f.accepts(&s));
        f.search = "moscow blood".into();
        assert!(f.accepts(&s));
        f.search = "duel".into();
        assert!(!f.accepts(&s));
        f.search.clear();
        f.modes = vec![Mode::Duel];
        assert!(!f.accepts(&s));
        f.modes = vec![Mode::ClanArena];
        assert!(f.accepts(&s));
        s.players = 0;
        f.hide_empty = true;
        assert!(!f.accepts(&s));
    }

    #[test]
    fn ping_limit_is_inclusive_and_requires_a_measurement() {
        assert!(!Filter::PING_RANGE.contains(&0));
        assert!(Filter::PING_RANGE.contains(&1));
        assert!(Filter::PING_RANGE.contains(&125));
        assert!(!Filter::PING_RANGE.contains(&126));
        let mut f = Filter::default();
        let mut s = server("Arena", 3, None);
        assert!(f.accepts(&s));
        f.max_ping = Some(80);
        assert!(!f.accepts(&s));
        for ping in [0, 79, 80, 81, 200] {
            s.ping = Some(ping);
            assert_eq!(f.accepts(&s), ping <= 80);
        }
        f.max_ping = None;
        assert!(f.accepts(&s));
        f.max_ping = Some(125);
        s.ping = Some(125);
        assert!(f.accepts(&s));
        f.search = "duel".into();
        assert!(!f.accepts(&s));
    }

    #[test]
    fn filters_by_country() {
        let us = Server::new("8.8.8.8:27960".parse().unwrap(), Source::Steam);
        let ru = Server::new("77.88.8.8:27960".parse().unwrap(), Source::Steam);
        let mut f = Filter::default();
        assert!(f.accepts(&us) && f.accepts(&ru));
        f.countries = vec![Country::parse("RU").unwrap()];
        assert!(!f.accepts(&us));
        assert!(f.accepts(&ru));
        f.countries.push(Country::parse("US").unwrap());
        assert!(f.accepts(&us));
    }
}
