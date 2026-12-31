//! The game's variables and commands, for the config editor: their help,
//! defaults, ranges and flags, from `assets/cvars.txt` (made from the game's
//! source by `tools/cvars.py`, whose docstring describes the layout). The
//! table is parsed on first use, in well under a millisecond.

use std::sync::LazyLock;

const TABLE: &str = include_str!("../assets/cvars.txt");

/// The game's version the table was made from; empty if it does not say.
pub fn version() -> &'static str {
    TABLE
        .lines()
        .take_while(|l| l.starts_with('#'))
        .find_map(|l| l.strip_prefix("# Version: "))
        .map_or("", str::trim)
}

/// The game's colour marks inside help texts (see `tools/cvars.py`).
const MARK_CVAR: char = '\x01';
const MARK_CMD: char = '\x02';
const MARK_VAL: char = '\x03';
const MARK_END: char = '\x04';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Var,
    Cmd,
}

#[derive(Debug)]
pub struct Entry {
    pub kind: Kind,
    /// As the game spells it; a name ending in `#` stands for a family.
    pub name: &'static str,
    pub default: &'static str,
    pub min: &'static str,
    pub max: &'static str,
    flags: &'static str,
    /// With line breaks and the colour marks.
    help: String,
    /// The help in lower case without the marks, for [`search`].
    searched: String,
}

static ENTRIES: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    let mut entries: Vec<Entry> = TABLE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let mut f = line.splitn(7, '\t');
            let kind = match f.next()? {
                "v" => Kind::Var,
                "c" => Kind::Cmd,
                _ => return None,
            };
            let (name, default, min, max, flags) =
                (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
            let help = unescape(f.next().unwrap_or(""));
            Some(Entry {
                kind,
                name,
                default,
                min,
                max,
                flags,
                searched: plain(&help).to_lowercase(),
                help,
            })
        })
        .collect();
    entries.sort_by_cached_key(|e| e.name.to_ascii_lowercase());
    entries
});

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn all() -> &'static [Entry] {
    &ENTRIES
}

fn exact(name: &str) -> Option<&'static Entry> {
    let entries = all();
    entries
        .binary_search_by(|e| cmp_ignore_case(e.name, name))
        .ok()
        .map(|i| &entries[i])
}

fn cmp_ignore_case(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

/// The entry of `name`, case ignored as the game does; `server3` finds the
/// family `server#`.
pub fn find(name: &str) -> Option<&'static Entry> {
    if name.is_empty() {
        return None;
    }
    exact(name).or_else(|| {
        let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
        if stem.len() == name.len() || stem.is_empty() {
            return None;
        }
        exact(&format!("{stem}#"))
    })
}

/// Entries whose names start with `prefix`, then those that contain it,
/// each group in alphabetical order; families are left out.
pub fn matching(prefix: &str, kinds: &[Kind]) -> Vec<&'static Entry> {
    let needle = prefix.to_ascii_lowercase();
    let wanted = |e: &&Entry| kinds.contains(&e.kind) && !e.name.ends_with('#');
    let mut starts: Vec<&Entry> = Vec::new();
    let mut contains: Vec<&Entry> = Vec::new();
    for e in all().iter().filter(wanted) {
        let name = e.name.to_ascii_lowercase();
        if name.starts_with(&needle) {
            starts.push(e);
        } else if needle.len() >= 2 && name.contains(&needle) {
            contains.push(e);
        }
    }
    starts.extend(contains);
    starts
}

/// The entries that have every word of `query` in the name or the help: the
/// name itself first, then names that start with the query, then those with
/// the words in the name, each group in alphabetical order. All of them for
/// an empty query.
pub fn search(query: &str) -> Vec<&'static Entry> {
    let query = query.trim().to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(u8, &Entry)> = all()
        .iter()
        .filter_map(|e| {
            let name = e.name.to_ascii_lowercase();
            let rank = if name == query {
                0
            } else if name.starts_with(&query) {
                1
            } else if words.iter().all(|w| name.contains(w)) {
                2
            } else if words
                .iter()
                .all(|w| name.contains(w) || e.searched.contains(w))
            {
                3
            } else {
                return None;
            };
            Some((rank, e))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, e)| e).collect()
}

/// The key names `bind` takes (Quake 3's, which Quake Zero keeps).
pub const KEYS: &[&str] = &[
    "TAB",
    "ENTER",
    "ESCAPE",
    "SPACE",
    "BACKSPACE",
    "UPARROW",
    "DOWNARROW",
    "LEFTARROW",
    "RIGHTARROW",
    "ALT",
    "CTRL",
    "SHIFT",
    "CAPSLOCK",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "INS",
    "DEL",
    "PGDN",
    "PGUP",
    "HOME",
    "END",
    "PAUSE",
    "SEMICOLON",
    "MOUSE1",
    "MOUSE2",
    "MOUSE3",
    "MOUSE4",
    "MOUSE5",
    "MWHEELUP",
    "MWHEELDOWN",
    "KP_HOME",
    "KP_UPARROW",
    "KP_PGUP",
    "KP_LEFTARROW",
    "KP_5",
    "KP_RIGHTARROW",
    "KP_END",
    "KP_DOWNARROW",
    "KP_PGDN",
    "KP_ENTER",
    "KP_INS",
    "KP_DEL",
    "KP_SLASH",
    "KP_MINUS",
    "KP_PLUS",
    "KP_NUMLOCK",
    "KP_STAR",
    "KP_EQUALS",
];

/// Commands whose first argument is a variable's name.
pub const TAKES_VARIABLE: &[&str] = &[
    "set",
    "seta",
    "sets",
    "setu",
    "reset",
    "toggle",
    "cvaradd",
    "cvarmult",
    "cvar_restart",
    "clearcvar",
    "vstr",
    "unset",
];

impl Entry {
    pub fn is_described(&self) -> bool {
        !self.help.is_empty()
    }

    /// The values the help lists (`0 = Hidden` lines), with their meanings.
    pub fn values(&self) -> Vec<(String, String)> {
        self.help
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix(MARK_VAL)?;
                let (value, meaning) = rest.split_once(MARK_END)?;
                let meaning = meaning.trim_start().strip_prefix('=').unwrap_or(meaning);
                Some((value.trim().to_owned(), plain(meaning.trim())))
            })
            .filter(|(v, _)| !v.is_empty())
            .collect()
    }

    pub fn archived(&self) -> bool {
        self.flags.contains('a')
    }
    pub fn latched(&self) -> bool {
        self.flags.contains('l')
    }
    pub fn cheat(&self) -> bool {
        self.flags.contains('c')
    }
    pub fn read_only(&self) -> bool {
        self.flags.contains('r')
    }

    /// Whether a config can set it or run it: not a variable the game only
    /// shows, or takes from its command line.
    pub fn can_be_set(&self) -> bool {
        !self.read_only() && !self.flags.contains('i')
    }

    /// The first line of the help, without the marks.
    pub fn summary(&self) -> String {
        capitalise(plain(self.help.lines().next().unwrap_or("")).trim())
    }

    /// The help as Markdown, for the editor's hover and completion popups:
    /// names and values in code spans, the value lists as lists.
    pub fn markdown(&self) -> String {
        let mut out = String::new();
        for line in self.help.lines() {
            if let Some(rest) = line.strip_prefix(MARK_VAL)
                && let Some((value, meaning)) = rest.split_once(MARK_END)
            {
                let meaning = meaning.trim_start().strip_prefix('=').unwrap_or(meaning);
                out.push_str(&format!(
                    "- `{}` — {}\n",
                    value.trim(),
                    marked(meaning.trim())
                ));
            } else {
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push_str(if out.ends_with('\n') { "\n" } else { "\n\n" });
                }
                out.push_str(&capitalise(&marked(line.trim())));
                out.push('\n');
            }
        }
        out.trim_end().to_owned()
    }
}

/// Help text without the marks.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| ![MARK_CVAR, MARK_CMD, MARK_VAL, MARK_END].contains(c))
        .collect()
}

/// Help text with each marked name or value in a code span; a mark runs to
/// the end mark, or to the end of the line.
fn marked(text: &str) -> String {
    let mut out = String::new();
    let mut code = String::new();
    let mut in_code = false;
    let flush = |out: &mut String, code: &mut String| {
        let trimmed = code.trim();
        if !trimmed.is_empty() {
            let lead = &code[..code.len() - code.trim_start().len()];
            let tail = &code[code.trim_end().len()..];
            out.push_str(lead);
            out.push('`');
            out.push_str(trimmed);
            out.push('`');
            out.push_str(tail);
        }
        code.clear();
    };
    for c in text.chars() {
        match c {
            MARK_CVAR | MARK_CMD | MARK_VAL => {
                if in_code {
                    flush(&mut out, &mut code);
                }
                in_code = true;
            }
            MARK_END => {
                flush(&mut out, &mut code);
                in_code = false;
            }
            '`' | '*' | '_' | '<' | '>' | '[' | ']' | '\\' if !in_code => {
                out.push('\\');
                out.push(c);
            }
            c if in_code => code.push(c),
            c => out.push(c),
        }
    }
    if in_code {
        flush(&mut out, &mut code);
    }
    out
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => first.to_uppercase().chain(chars).collect(),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_tells_its_version() {
        assert!(crate::releases::installable(version()), "{}", version());
    }

    #[test]
    fn finds_names_case_ignored_and_families() {
        let fov = find("CG_FOV").expect("cg_fov");
        assert_eq!(fov.kind, Kind::Var);
        assert_eq!(fov.default, "100");
        assert_eq!((fov.min, fov.max), ("10", "130"));
        assert!(fov.archived());
        assert_eq!(find("bind").map(|e| e.kind), Some(Kind::Cmd));
        assert_eq!(find("+forward").map(|e| e.kind), Some(Kind::Cmd));
        assert_eq!(find("server3").map(|e| e.name), Some("server#"));
        assert!(find("no_such_thing").is_none());
        assert!(find("").is_none());
    }

    #[test]
    fn lists_values_and_writes_markdown() {
        let gun = find("cg_drawGun").unwrap();
        let values = gun.values();
        assert_eq!(values.len(), 4);
        assert_eq!(values[0], ("0".to_owned(), "Hidden".to_owned()));
        let md = gun.markdown();
        assert!(md.starts_with("The weapon in your hand"), "{md}");
        assert!(md.contains("- `3` — Transparent"), "{md}");
        let mode = find("r_mode").unwrap().markdown();
        assert!(mode.contains("`r_customwidth`"), "{mode}");
        assert!(!mode.contains(['\x01', '\x02', '\x03', '\x04']), "{mode}");
    }

    #[test]
    fn matches_prefixes_before_substrings() {
        let found = matching("fov", &[Kind::Var]);
        assert!(found.iter().any(|e| e.name == "cg_fov"));
        let found = matching("cg_fo", &[Kind::Var]);
        assert!(found[0].name.to_ascii_lowercase().starts_with("cg_fo"));
        assert!(
            matching("bi", &[Kind::Cmd])
                .iter()
                .any(|e| e.name == "bind")
        );
    }

    #[test]
    fn searches_names_then_help() {
        assert_eq!(search("").len(), all().len());
        assert_eq!(search(" CG_FOV ")[0].name, "cg_fov");
        // Words in any order, in the name before the help.
        let found = search("gun draw");
        let at = |name: &str| found.iter().position(|e| e.name == name);
        assert!(at("cg_drawGun").is_some());
        let named = |e: &&Entry| {
            let name = e.name.to_lowercase();
            name.contains("gun") && name.contains("draw")
        };
        assert!(found.iter().skip_while(|e| named(e)).all(|e| !named(e)));
        // By the help alone.
        assert!(search("multithreaded").is_empty());
        assert!(search("separate thread").iter().any(|e| e.name == "r_smp"));
        assert!(search("no such thing at all").is_empty());
    }

    #[test]
    fn summaries_are_plain_text() {
        for e in all() {
            assert!(!e.summary().contains(['\x01', '\x02', '\x03', '\x04', '\n']));
        }
        assert!(find("cg_fov").unwrap().can_be_set());
        assert!(!find("cl_streamerClients").unwrap().can_be_set());
    }

    #[test]
    fn most_names_are_described() {
        let described = all().iter().filter(|e| e.is_described()).count();
        assert!(all().len() > 1500 && described * 10 > all().len() * 8);
    }
}
