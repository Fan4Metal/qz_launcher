//! Matches in the displayed text, independent of Quake colours and wrapping.

use std::collections::VecDeque;
use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::rcon::Scrollback;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub seq: u64,
    pub range: Range<usize>,
}

#[derive(Default)]
pub(super) struct Matches {
    pattern: Option<Regex>,
    hits: VecDeque<Hit>,
    current: usize,
    /// First sequence number not yet searched.
    next: u64,
}

impl Matches {
    pub fn new(query: &str) -> Self {
        let pattern = if query.is_empty() {
            None
        } else {
            RegexBuilder::new(&regex::escape(query))
                .case_insensitive(true)
                .build()
                .ok()
        };
        Self {
            pattern,
            ..Self::default()
        }
    }

    pub fn sync(&mut self, lines: &Scrollback) {
        let Some(pattern) = &self.pattern else { return };
        let first = lines.first_seq();
        let gone = self.hits.partition_point(|hit| hit.seq < first);
        self.hits.drain(..gone);
        self.current = self.current.saturating_sub(gone);
        let end = first + lines.len() as u64;
        for seq in self.next.max(first)..end {
            if let Some(line) = lines.line((seq - first) as usize) {
                self.hits.extend(pattern.find_iter(&line.text).map(|m| Hit {
                    seq,
                    range: m.range(),
                }));
            }
        }
        self.next = end;
    }

    pub fn current(&self) -> Option<&Hit> {
        self.hits.get(self.current)
    }

    pub fn counter(&self) -> (usize, usize) {
        (
            self.current().map_or(0, |_| self.current + 1),
            self.hits.len(),
        )
    }

    pub fn step(&mut self, back: bool) {
        let n = self.hits.len();
        if n > 0 {
            self.current = (self.current + if back { n - 1 } else { 1 }) % n;
        }
    }

    pub fn in_line(&self, seq: u64) -> impl Iterator<Item = (&Range<usize>, bool)> {
        let start = self.hits.partition_point(|hit| hit.seq < seq);
        self.hits
            .range(start..)
            .take_while(move |hit| hit.seq == seq)
            .enumerate()
            .map(move |(i, hit)| (&hit.range, start + i == self.current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rcon::text::Line;

    #[test]
    fn literal_matches_keep_original_byte_offsets_across_colour_changes() {
        let mut lines = Scrollback::new(4);
        lines.push(Line::from_quake("K [Иг^1рОк] [игрок]"));
        let mut found = Matches::new("[игрок]");
        found.sync(&lines);
        assert_eq!(found.counter(), (1, 2));
        let text = &lines.line(0).unwrap().text;
        assert_eq!(
            found
                .in_line(0)
                .map(|(r, on)| (&text[r.clone()], on))
                .collect::<Vec<_>>(),
            [("[ИгрОк]", true), ("[игрок]", false)]
        );
        found.step(true);
        assert_eq!(found.counter(), (2, 2));
        found.step(false);
        assert_eq!(found.counter(), (1, 2));
        let mut k = Matches::new("k");
        k.sync(&lines);
        assert_eq!(k.current().unwrap().range, 0.."K".len());
    }

    #[test]
    fn new_output_keeps_the_current_hit_until_evicted() {
        let mut lines = Scrollback::new(2);
        let mut found = Matches::new("a");
        for s in ["aa", "a"] {
            lines.push(Line::from_quake(s));
        }
        found.sync(&lines);
        found.step(true);
        lines.push(Line::from_quake("aaa"));
        found.sync(&lines);
        found.sync(&lines);
        assert_eq!(found.counter(), (1, 4));
        assert_eq!(found.current().unwrap().seq, 1);
        lines.push(Line::from_quake("b"));
        found.sync(&lines);
        assert_eq!(found.current().unwrap().seq, 2);
        lines.clear();
        found.sync(&lines);
        found.step(true);
        assert_eq!(found.counter(), (0, 0));
        lines.push(Line::from_quake("a"));
        found.sync(&lines);
        assert_eq!(found.current().unwrap().seq, 4);
        let mut empty = Matches::new("");
        empty.sync(&lines);
        assert_eq!(empty.current(), None);
    }
}
