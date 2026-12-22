//! Matches in the displayed text, independent of Quake colours and wrapping.

use std::collections::VecDeque;
use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::rcon::Scrollback;

/// A paint-only overlay keeps the scrollbar's original hit area and drag behaviour.
pub(super) fn marker_strip(
    markers: Vec<(f32, bool)>,
    scroll: super::OutputScroll,
) -> impl gpui_kit::IntoElement {
    use gpui_kit::component::scroll::ScrollbarHandle;
    use gpui_kit::*;

    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if scroll.content_size().height <= scroll.viewport_bounds().size.height {
                return;
            }
            let mut last = None;
            let mut active = None;
            for (position, current) in markers {
                let y = bounds.top() + ((bounds.size.height - px(4.)) * position).round();
                if current {
                    active = Some(y);
                } else if last != Some(y) {
                    // Keep the thumb visible even for very dense results.
                    let mark = Bounds::new(point(bounds.left(), y + px(1.)), size(px(6.), px(2.)));
                    window.paint_quad(fill(mark, rgb(0xd19b40)));
                    last = Some(y);
                }
            }
            if let Some(y) = active {
                let mark = Bounds::new(point(bounds.left(), y), size(bounds.size.width, px(4.)));
                window.paint_quad(fill(mark, rgb(0xffcf61)));
            }
        },
    )
    .absolute()
    .top(px(3.))
    .bottom(px(3.))
    .right(px(1.))
    .w(px(12.))
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Hit {
    pub seq: u64,
    pub range: Range<usize>,
}

#[derive(Default)]
pub(super) struct Matches {
    pattern: Option<Regex>,
    hits: VecDeque<Hit>,
    /// One marker per logical line, even for thousands of matches in it.
    rows: VecDeque<u64>,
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
        self.rows
            .drain(..self.rows.partition_point(|&seq| seq < first));
        self.current = self.current.saturating_sub(gone);
        let end = first + lines.len() as u64;
        for seq in self.next.max(first)..end {
            if let Some(line) = lines.line((seq - first) as usize) {
                let before = self.hits.len();
                self.hits.extend(pattern.find_iter(&line.text).map(|m| Hit {
                    seq,
                    range: m.range(),
                }));
                if self.hits.len() > before {
                    self.rows.push_back(seq);
                }
            }
        }
        self.next = end;
    }

    pub fn current(&self) -> Option<&Hit> {
        self.hits.get(self.current)
    }

    /// Centres of the matching rows along the scrollbar, oldest at the top.
    pub fn markers(&self, first: u64) -> impl Iterator<Item = (f32, bool)> + '_ {
        let current = self.current().map(|hit| hit.seq);
        self.rows.iter().map(move |&seq| {
            let position = ((seq - first) as f32 + 0.5) / (self.next - first) as f32;
            (position, Some(seq) == current)
        })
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
    fn markers_follow_rows_not_occurrences_and_survive_eviction() {
        let mut lines = Scrollback::new(4);
        let mut found = Matches::new("x");
        for s in ["xx", "a", "b", "x"] {
            lines.push(Line::from_quake(s));
        }
        found.sync(&lines);
        let marks = |m: &Matches, l: &Scrollback| m.markers(l.first_seq()).collect::<Vec<_>>();
        assert_eq!(marks(&found, &lines), [(0.125, true), (0.875, false)]);
        found.step(true);
        assert_eq!(marks(&found, &lines), [(0.125, false), (0.875, true)]);
        lines.push(Line::from_quake("xx"));
        found.sync(&lines);
        assert_eq!(marks(&found, &lines), [(0.625, true), (0.875, false)]);
        lines.clear();
        found.sync(&lines);
        assert!(marks(&found, &lines).is_empty());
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
