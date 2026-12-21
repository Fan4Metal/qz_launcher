//! The lines of a console, the oldest dropped past a number of them.

use std::collections::VecDeque;

use super::text::Line;

struct Entry {
    line: Line,
    /// Kept separate so selection, copying and search use the original text.
    time: [u16; 3],
}

impl Entry {
    fn timestamp(&self) -> String {
        let [h, m, s] = self.time;
        format!("{h:02}:{m:02}:{s:02}")
    }
}

pub struct Scrollback {
    lines: VecDeque<Entry>,
    /// The sequence number of `lines[0]`; numbers never repeat.
    first: u64,
    cap: usize,
}

impl Scrollback {
    pub fn new(cap: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            first: 0,
            cap,
        }
    }

    pub fn push(&mut self, line: Line) {
        self.push_at(line, crate::win::local_hms());
    }

    fn push_at(&mut self, line: Line, time: [u16; 3]) {
        self.lines.push_back(Entry { line, time });
        while self.lines.len() > self.cap {
            self.lines.pop_front();
            self.first += 1;
        }
    }

    pub fn clear(&mut self) {
        self.first += self.lines.len() as u64;
        self.lines.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// The sequence number of the oldest line kept; it grows as lines are
    /// evicted or cleared, so a view can tell what went and what came.
    pub fn first_seq(&self) -> u64 {
        self.first
    }

    /// Line `i` of those kept, the oldest first.
    pub fn line(&self, i: usize) -> Option<&Line> {
        Some(&self.lines.get(i)?.line)
    }

    pub fn timestamp(&self, i: usize) -> Option<String> {
        self.lines.get(i).map(Entry::timestamp)
    }

    /// The retained output in display order, independent of wrapping and selection.
    pub fn log_text(&self, timestamps: bool) -> String {
        let mut text = String::new();
        for entry in &self.lines {
            if timestamps {
                text.push_str(&entry.timestamp());
                text.push(' ');
            }
            text.push_str(&entry.line.text);
            text.push_str("\r\n");
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::Tone;
    use super::*;

    #[test]
    fn log_contains_only_retained_messages_with_optional_times() {
        let mut sb = Scrollback::new(2);
        sb.push_at(Line::from_quake("old"), [12, 0, 0]);
        sb.push_at(Line::from_quake("^2Игрок ^7вошёл"), [12, 0, 1]);
        sb.push_at(Line::plain(Tone::Command, "› status"), [12, 0, 2]);
        assert_eq!(sb.log_text(false), "Игрок вошёл\r\n› status\r\n");
        let snapshot = sb.log_text(true);
        sb.clear();
        assert_eq!(snapshot, "12:00:01 Игрок вошёл\r\n12:00:02 › status\r\n");
        assert!(sb.log_text(true).is_empty());
    }

    #[test]
    fn times_stay_with_their_lines_and_out_of_the_text() {
        let mut sb = Scrollback::new(2);
        sb.push_at(Line::plain(Tone::Plain, "gone"), [23, 59, 58]);
        sb.push_at(Line::from_quake("^1red"), [23, 59, 59]);
        sb.push_at(Line::plain(Tone::Plain, "next day"), [0, 1, 2]);
        assert_eq!(sb.timestamp(0).as_deref(), Some("23:59:59"));
        assert_eq!(sb.timestamp(1).as_deref(), Some("00:01:02"));
        assert_eq!(sb.line(0).unwrap().text, "red");
        sb.clear();
        assert_eq!(sb.timestamp(0), None);
    }

    #[test]
    fn the_numbers_follow_evictions_and_clearing() {
        let mut sb = Scrollback::new(2);
        for text in ["a", "b", "c"] {
            sb.push(Line::plain(Tone::Plain, text));
        }
        assert_eq!((sb.first_seq(), sb.len()), (1, 2));
        assert_eq!(sb.line(0).map(|l| l.text.as_str()), Some("b"));
        sb.clear();
        assert!(sb.is_empty());
        sb.push(Line::plain(Tone::Plain, "d"));
        assert_eq!((sb.first_seq(), sb.len()), (3, 1));
    }
}
