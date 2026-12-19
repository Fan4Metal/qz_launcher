//! The text a Quake Live server prints, made readable: colour codes split
//! into coloured runs (as the server list reads them, `servers.rs`), the
//! `print "…\n"` wrappers taken off, and the few answers the app reads
//! itself (`players`, a cvar query) recognised.

use crate::servers::{color_runs, strip_colors};

/// What a run of text is coloured as. The colours themselves are the
/// console's palette (`theme::tone_color`), so a line keeps its meaning when the
/// palette changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tone {
    /// The console's text colour.
    Plain,
    /// A Quake colour code, the character after `^`.
    Quake(char),
    /// A command typed here.
    Command,
    /// Quiet notes.
    Muted,
    /// Connected.
    Good,
    /// Connecting, retrying.
    Warn,
    /// Errors.
    Bad,
}

/// A run of a line: from `start` (a byte offset) up to the next span's
/// start or the line's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub tone: Tone,
}

/// A line of the console with its colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    pub spans: Vec<Span>,
}

impl Line {
    /// `text` in one tone.
    #[cfg(test)]
    pub fn plain(tone: Tone, text: impl Into<String>) -> Self {
        let text = printable(&text.into());
        Self {
            text,
            spans: vec![Span { start: 0, tone }],
        }
    }

    /// Joins runs of different tones.
    pub fn runs<'a>(runs: impl IntoIterator<Item = (Tone, &'a str)>) -> Self {
        let mut line = Self {
            text: String::new(),
            spans: Vec::new(),
        };
        for (tone, text) in runs {
            line.push(tone, &printable(text));
        }
        line
    }

    fn push(&mut self, tone: Tone, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.spans.last().is_none_or(|s| s.tone != tone) {
            self.spans.push(Span {
                start: self.text.len() as u32,
                tone,
            });
        }
        self.text.push_str(text);
    }

    /// A line of server output: its `^N` codes become tones and are taken
    /// out of the text; before the first code it is `Plain`.
    pub fn from_quake(text: &str) -> Self {
        let mut line = Self {
            text: String::new(),
            spans: Vec::new(),
        };
        let (plain, runs) = color_runs(&printable(text));
        let mut at = 0;
        for (range, code) in runs {
            line.push(Tone::Plain, &plain[at..range.start]);
            line.push(Tone::Quake(code), &plain[range.clone()]);
            at = range.end;
        }
        line.push(Tone::Plain, &plain[at..]);
        line
    }

    /// The runs as byte ranges with their tones.
    pub fn ranges(&self) -> impl Iterator<Item = (std::ops::Range<usize>, Tone)> + '_ {
        self.spans.iter().enumerate().map(|(i, span)| {
            let end = self
                .spans
                .get(i + 1)
                .map_or(self.text.len(), |next| next.start as usize);
            (span.start as usize..end, span.tone)
        })
    }
}

/// Tabs as four spaces, other control characters (Quake embeds some around
/// names and chat) left out: they would show as boxes.
fn printable(text: &str) -> String {
    if !text.chars().any(char::is_control) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A server line without QL's `print "…\n"` wrapping. The server prints
/// `print "payload\n"` with a real line end, so the closing quote ends up
/// at the start of the next line; some lines (`broadcast`) also carry
/// literal `\n` sequences the server never turned into line ends. Leading
/// quotes, the `print "` (also after a `prefix: `), literal `\n` and `\r`,
/// trailing quotes and spaces go, and the `broadcast: ` before a `print "`,
/// the mark of what went to everyone.
pub fn clean_output_line(text: &str) -> String {
    let mut s = text.trim_start_matches('"');
    s = s
        .strip_prefix("broadcast: ")
        .filter(|s| s.starts_with("print \""))
        .unwrap_or(s);
    s = s.strip_prefix("print \"").unwrap_or(s);
    let s = s
        .replace(": print \"", ": ")
        .replace("\\n", "")
        .replace("\\r", "");
    let s = s.trim_end_matches(|c: char| c.is_whitespace() || c == '"');
    s.to_owned()
}

/// The server's echo of every RCON command: `zmq RCON command from <id>:
/// <command>`, anywhere in the line (a stray space or a merged piece may
/// come first). Gives the command.
pub fn rcon_echo(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("zmq RCON command from ")?;
    Some(
        rest.split_once(": ")
            .map_or("", |(_, command)| command.trim()),
    )
}

/// The answer to a cvar query, `"sv_hostname" is:"QL4^7" default:""`: not
/// print-wrapped, and its quotes mean something, so it is not cleaned.
pub fn is_cvar_response(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('"') else {
        return false;
    };
    let name_len = rest
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b == b'_')
        .count();
    name_len > 0 && rest[name_len..].starts_with("\" is:\"")
}

/// A player as the `players` command lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub slot: u32,
    pub steam_id: String,
    /// `M` for a moderator, `A` for an admin, `*` for the owner, or empty.
    pub role: String,
    pub name: String,
}

/// A row of `players`: ` 2 76561190000000001 A Player One`, or with no
/// role ` 3 76561190000000002   Player Two`, wrapped as the server prints
/// it. The name is without colour codes.
pub fn parse_players_line(text: &str) -> Option<Player> {
    let mut line = text.trim().trim_start_matches('"').trim();
    if let Some(rest) = line.strip_prefix("print ") {
        line = rest.trim();
    }
    let unwrapped = line.trim_matches('"').replace("\\n", "");
    let line = unwrapped.trim();

    let slot_len = line.bytes().take_while(u8::is_ascii_digit).count();
    let slot = line[..slot_len].parse().ok()?;
    let rest = &line[slot_len..];
    let after = rest.trim_start();
    if after.len() == rest.len() {
        return None;
    }
    let steam_len = after.bytes().take_while(u8::is_ascii_digit).count();
    if !(15..=18).contains(&steam_len) {
        return None;
    }
    let steam_id = &after[..steam_len];
    // One space, then the role when there is one, then spaces.
    let mut rest = after[steam_len..].strip_prefix(char::is_whitespace)?;
    let mut role = "";
    let mut chars = rest.chars();
    if let (Some(first), Some(second)) = (chars.next(), chars.next())
        && !first.is_whitespace()
        && second.is_whitespace()
    {
        role = &rest[..first.len_utf8()];
        rest = &rest[first.len_utf8()..];
    }
    let name = rest.trim_start();
    if name.len() == rest.len() || name.is_empty() {
        return None;
    }
    Some(Player {
        slot,
        steam_id: steam_id.to_owned(),
        role: role.to_owned(),
        name: strip_colors(name).trim().to_owned(),
    })
}

/// A line of the answer to `dumpvars <slot>`, the game's only command that
/// tells who is watching.
#[derive(Debug, PartialEq, Eq)]
pub enum Dump {
    /// It begins: the player's name without colour codes. Its `clientNum`
    /// is that of the player they follow, so the name is what counts.
    Name(String),
    /// Watching or not; `None` in the intermission, where all are alike.
    Watching(Option<bool>),
    Rest,
}

pub fn parse_dump_line(line: &str) -> Option<Dump> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix("Data Dump: (") {
        let name = rest.strip_suffix(')').unwrap_or(rest);
        return Some(Dump::Name(strip_colors(name).trim().to_owned()));
    }
    if let Some(value) = line.strip_prefix("pm_type: 0x") {
        // PM_SPECTATOR and PM_INTERMISSION of the game's pmtype_t.
        return Some(Dump::Watching(match u32::from_str_radix(value, 16) {
            Ok(5) | Err(_) => None,
            Ok(kind) => Some(kind == 2),
        }));
    }
    [
        "clientNum: ",
        "pm_flags: ",
        "pm_time: ",
        "eFlags: ",
        "origin: ",
    ]
    .iter()
    .any(|field| line.starts_with(field))
    .then_some(Dump::Rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_become_runs() {
        let line = Line::from_quake("broadcast: ^1BEST ^7- ^2Альцгамер^7");
        assert_eq!(line.text, "broadcast: BEST - Альцгамер");
        let runs: Vec<_> = line.ranges().map(|(r, t)| (&line.text[r], t)).collect();
        assert_eq!(
            runs,
            [
                ("broadcast: ", Tone::Plain),
                ("BEST ", Tone::Quake('1')),
                ("- ", Tone::Quake('7')),
                ("Альцгамер", Tone::Quake('2')),
            ]
        );
        // A caret without a code stays; a code at the very end goes.
        assert_eq!(Line::from_quake("a^ b^").text, "a^ b^");
        assert_eq!(Line::from_quake("end^3").text, "end");
    }

    #[test]
    fn control_characters_are_left_out() {
        assert_eq!(Line::plain(Tone::Plain, "a\u{19}b\tc").text, "ab    c");
        assert_eq!(
            Line::runs([(Tone::Muted, "x"), (Tone::Muted, "y"), (Tone::Bad, "")])
                .spans
                .len(),
            1
        );
    }

    #[test]
    fn print_wrappers_come_off() {
        assert_eq!(
            clean_output_line("print \"map: campgrounds\\n\""),
            "map: campgrounds"
        );
        assert_eq!(clean_output_line("\"print \"next\\n"), "next");
        assert_eq!(
            clean_output_line("broadcast: print \"^1RAMBO - Slamsex - 38 kill streak\\n\"\\n\\n\""),
            "^1RAMBO - Slamsex - 38 kill streak"
        );
        assert_eq!(
            clean_output_line("say: broadcast: hi"),
            "say: broadcast: hi"
        );
        assert_eq!(clean_output_line("\""), "");
        assert_eq!(clean_output_line("plain text  "), "plain text");
    }

    #[test]
    fn echo_and_cvar_answers_are_recognised() {
        assert_eq!(
            rcon_echo(" zmq RCON command from qzlauncher-ab: say a: b"),
            Some("say a: b")
        );
        assert_eq!(rcon_echo("RCON command"), None);
        assert!(is_cvar_response(
            "\"sv_hostname\" is:\"QL4^7\" default:\"\""
        ));
        assert!(!is_cvar_response("\"print \"x"));
        assert!(!is_cvar_response("\"\" is:\"\""));
    }

    #[test]
    fn dumpvars_tells_who_is_watching() {
        assert_eq!(
            parse_dump_line("Data Dump: (^1Pla^7yer (1))"),
            Some(Dump::Name("Player (1)".into()))
        );
        let watching = |line| match parse_dump_line(line) {
            Some(Dump::Watching(w)) => w,
            other => panic!("{other:?}"),
        };
        assert_eq!(watching("pm_type: 0x00000002"), Some(true));
        assert_eq!(watching("pm_type: 0x00000003"), Some(false), "dead");
        assert_eq!(watching("pm_type: 0x00000005"), None);
        assert_eq!(parse_dump_line("eFlags: 4"), Some(Dump::Rest));
        assert_eq!(parse_dump_line("say: pm_type"), None);
    }

    #[test]
    fn players_rows() {
        let p = parse_players_line("print \" 2 76561190000000001 A ^1Player^7 One\\n\"").unwrap();
        assert_eq!(
            p,
            Player {
                slot: 2,
                steam_id: "76561190000000001".into(),
                role: "A".into(),
                name: "Player One".into()
            }
        );
        let p = parse_players_line(" 3 76561190000000002   Player Two").unwrap();
        assert_eq!((p.role.as_str(), p.name.as_str()), ("", "Player Two"));
        // One letter after one space is a role; a longer word is no row.
        assert_eq!(parse_players_line(" 3 76561190000000002 Name"), None);
        assert_eq!(parse_players_line("Current players:"), None);
        assert_eq!(parse_players_line(" 1 1234 A Short"), None);
    }
}
