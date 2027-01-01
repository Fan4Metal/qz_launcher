//! Which demo holds which match. The game keeps that itself, in `media.txt`
//! beside the reports: a line `<file> <guid>` for each demo (and screenshot),
//! written when it is begun (`CL_MatchMedia` of `cl_matches.c`).
//!
//! That names only the match a demo began in, by the name the file had then.
//! A second match in the same demo and a demo renamed since are found by the
//! time: the match ended while the file was being written. A copied demo is
//! created after it was written, so its times say nothing and match nothing.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use crate::files::Entry;
use crate::matches::Match;

const FILE_LIMIT: u64 = 4 * 1024 * 1024;
/// Seconds after the end of a demo in which the match it holds may be
/// reported: one who leaves as it ends stops the demo first.
const SLACK: u64 = 5;

/// The GUIDs of the matches by the files' names, in lower case.
pub type Media = HashMap<String, String>;

/// What the game noted in `dir`, the folder of the reports.
pub fn media(dir: &Path) -> Media {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(dir.join("media.txt"))
        .and_then(|f| f.take(FILE_LIMIT).read_to_end(&mut bytes));
    match read {
        // Written with the first demo or screenshot.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("media.txt: {e}"),
        Ok(_) => {}
    }
    parse(&String::from_utf8_lossy(&bytes))
}

fn parse(text: &str) -> Media {
    // A name may have spaces. Of a file written again the last line counts.
    text.lines()
        .filter_map(|line| line.trim_end().rsplit_once(' '))
        .map(|(name, guid)| (name.to_lowercase(), guid.to_owned()))
        .collect()
}

#[derive(Default)]
pub struct Links {
    matches: Arc<Vec<Match>>,
    /// The places in `matches` by the demo's name, in the order played.
    in_demo: HashMap<String, Vec<usize>>,
    /// The demo's size and name by the match's GUID.
    of_match: HashMap<String, (u64, String)>,
}

impl Links {
    /// `matches` has the last one first.
    pub fn new(matches: Arc<Vec<Match>>, demos: &[Entry], media: &Media) -> Self {
        let mut links = Self::default();
        for demo in demos {
            let noted = media.get(&demo.name.to_lowercase());
            let written = demo
                .created
                .map(|created| seconds(created)..=seconds(demo.modified) + SLACK);
            let held: Vec<usize> = (0..matches.len())
                .rev()
                .filter(|&i| {
                    let m = &matches[i];
                    noted == Some(&m.guid) || written.as_ref().is_some_and(|w| w.contains(&m.at))
                })
                .collect();
            for &i in &held {
                // Of several demos of a match the largest has the most of it.
                let of = links.of_match.entry(matches[i].guid.clone()).or_default();
                if of.1.is_empty() || demo.size > of.0 {
                    *of = (demo.size, demo.name.clone());
                }
            }
            if !held.is_empty() {
                links.in_demo.insert(demo.name.clone(), held);
            }
        }
        links.matches = matches;
        links
    }

    /// Whether no demo holds a match known of.
    pub fn is_empty(&self) -> bool {
        self.in_demo.is_empty()
    }

    /// The name of the demo that holds the match `guid`.
    pub fn demo(&self, guid: &str) -> Option<&str> {
        self.of_match.get(guid).map(|(_, name)| name.as_str())
    }

    /// The matches in the demo `name`, the first one first.
    pub fn matches(&self, name: &str) -> impl Iterator<Item = &Match> {
        let held = self.in_demo.get(name).map_or(&[][..], |held| held);
        held.iter().filter_map(|&i| self.matches.get(i))
    }
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matches::Outcome;
    use crate::servers::Mode;
    use std::time::Duration;

    fn a_match(guid: &str, at: u64) -> Match {
        Match {
            guid: guid.into(),
            map: "aerowalk".into(),
            mode: Mode::Duel,
            server: String::new(),
            end: String::new(),
            at,
            length: 600,
            teams: None,
            outcome: Outcome::Win,
            me: None,
        }
    }

    fn demo(name: &str, size: u64, created: Option<u64>, modified: u64) -> Entry {
        let time = |at| SystemTime::UNIX_EPOCH + Duration::from_secs(at);
        Entry {
            path: name.into(),
            name: name.into(),
            size,
            modified: time(modified),
            created: created.map(time),
        }
    }

    fn held(links: &Links, demo: &str) -> Vec<String> {
        links.matches(demo).map(|m| m.guid.clone()).collect()
    }

    #[test]
    fn reads_what_the_game_noted() {
        let media = parse("My demo.dm_91 a-1\r\nshot.jpg b-2\nmy demo.dm_91 c-3\n\nbroken\ncut.dm");
        assert_eq!(media.len(), 2);
        assert_eq!(media["my demo.dm_91"], "c-3");
        assert_eq!(media["shot.jpg"], "b-2");
        assert!(super::media(Path::new("no such folder")).is_empty());
    }

    #[test]
    fn a_demo_has_the_match_noted_and_those_ended_in_it() {
        let matches = Arc::new(vec![
            a_match("later", 9000),
            a_match("second", 2000),
            a_match("first", 1000),
        ]);
        let media = parse("two.dm_91 first\ncopied.dm_91 later\ngone.dm_91 second\n");
        let links = Links::new(
            matches,
            &[
                demo("two.dm_91", 10, Some(400), 2025),
                // Created by the copying: only the note counts.
                demo("copied.dm_91", 10, Some(9500), 9100),
                demo("other copy.dm_91", 10, Some(9500), 2025),
                demo("warmup.dm_91", 10, Some(3000), 3100),
            ],
            &media,
        );
        assert_eq!(held(&links, "two.dm_91"), ["first", "second"]);
        assert_eq!(held(&links, "copied.dm_91"), ["later"]);
        assert!(held(&links, "other copy.dm_91").is_empty());
        assert!(held(&links, "warmup.dm_91").is_empty());
        assert_eq!(links.demo("second"), Some("two.dm_91"));
        assert_eq!(links.demo("nothing"), None);
        assert!(!links.is_empty() && Links::default().is_empty());
    }

    #[test]
    fn a_renamed_demo_is_found_and_the_largest_is_played() {
        let media = parse("old name.dm_91 a\npart.dm_91 a\nEMPTY.dm_91 b\n");
        let links = Links::new(
            Arc::new(vec![a_match("b", 5000), a_match("a", 1000)]),
            &[
                demo("part.dm_91", 5, None, 700),
                demo("best duel.dm_91", 50, Some(390), 998),
                demo("empty.dm_91", 0, None, 4000),
            ],
            &media,
        );
        assert_eq!(held(&links, "best duel.dm_91"), ["a"]);
        assert_eq!(held(&links, "part.dm_91"), ["a"]);
        assert_eq!(links.demo("a"), Some("best duel.dm_91"));
        assert_eq!(links.demo("b"), Some("empty.dm_91"));
    }

    /// Prints the demos of this computer with the matches they hold.
    #[test]
    #[ignore = "needs matches played on this computer"]
    fn links_the_real_demos() {
        let dir = crate::matches::dir().unwrap();
        let matches = Arc::new(crate::matches::list(&dir));
        let demos = crate::files::demos(&crate::game::find("").unwrap().demos_dir());
        let media = media(&dir);
        let links = Links::new(matches.clone(), &demos, &media);
        for d in &demos {
            let held: Vec<_> = links
                .matches(&d.name)
                .map(|m| format!("{} {} {}", m.map, m.at, m.guid))
                .collect();
            println!("{} {held:?}", d.name);
        }
        let with = matches.iter().filter(|m| links.demo(&m.guid).is_some());
        println!("{} of {} matches have a demo", with.count(), matches.len());
        assert!(!links.is_empty());
    }
}
