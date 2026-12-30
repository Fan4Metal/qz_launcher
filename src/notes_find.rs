//! The text of the release notes and the search in it (`Ctrl+F` on the
//! Updates page): the matches in the notes shown are marked and gone
//! through, and the releases whose notes have none are dimmed in the list.

use std::collections::HashSet;
use std::ops::Range;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::text::{RangeHighlight, RenderedText, TextViewState};
use gpui_kit::*;
use regex::{Regex, RegexBuilder};

use crate::app::QzApp;
use crate::find_bar::find_bar;
use crate::i18n::Lang;
use crate::releases;
use crate::theme::Palette;

/// The notes on the screen.
pub struct NotesView {
    /// The release's tag and the language.
    key: (String, Lang),
    state: Entity<TextViewState>,
    /// The text last searched: a long one is there only once it is parsed,
    /// and it changes when newer notes arrive.
    searched: Option<RenderedText>,
    _watch: Subscription,
}

pub struct NotesFind {
    input: Entity<InputState>,
    _watch: Subscription,
    pattern: Option<Regex>,
    /// In the rendered text of the notes shown.
    hits: Vec<Range<usize>>,
    current: usize,
    /// The tags of the releases without a match.
    without: HashSet<String>,
}

impl NotesFind {
    pub fn is_without(&self, tag: &str) -> bool {
        self.without.contains(tag)
    }

    fn counter(&self) -> (usize, usize) {
        let index = self.hits.get(self.current).map_or(0, |_| self.current + 1);
        (index, self.hits.len())
    }
}

/// `query` regardless of case; a space in it is also a line's end.
fn pattern(query: &str) -> Option<Regex> {
    let words: Vec<_> = query.split_whitespace().map(regex::escape).collect();
    if words.is_empty() {
        return None;
    }
    RegexBuilder::new(&words.join(r"\s+"))
        .case_insensitive(true)
        .build()
        .ok()
}

/// About what the Markdown `source` shows: without the addresses of links
/// and the marks of emphasis and code, which may stand inside a phrase.
fn plain(source: &str) -> String {
    let mut text = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("](") {
        text.push_str(&rest[..at]);
        rest = rest[at..].find(')').map_or("", |end| &rest[at + end + 1..]);
    }
    text.push_str(rest);
    text.retain(|c| !matches!(c, '*' | '`' | '[' | '\\'));
    text
}

fn mark(current: bool) -> Hsla {
    // Under the text of the light and of the dark themes alike.
    rgba(if current { 0xffb02099 } else { 0xd19b404d }).into()
}

impl QzApp {
    /// The view of the notes `key`, whose Markdown is `text`.
    pub fn notes_state(
        &mut self,
        key: &(String, Lang),
        text: &str,
        cx: &mut Context<Self>,
    ) -> Entity<TextViewState> {
        if let Some(view) = &self.notes_view
            && view.key == *key
        {
            let state = view.state.clone();
            state.update(cx, |state, cx| state.set_text(text, cx));
            return state;
        }
        let state = cx.new(|cx| TextViewState::markdown(text, cx));
        self.notes_view = Some(NotesView {
            key: key.clone(),
            state: state.clone(),
            searched: None,
            _watch: cx.observe(&state, |this, _, cx| this.search_notes(false, cx)),
        });
        self.search_notes(true, cx);
        state
    }

    /// There are no notes to show, so none to search.
    pub fn drop_notes_state(&mut self) {
        self.notes_view = None;
        if let Some(find) = &mut self.notes_find {
            find.hits.clear();
        }
    }

    pub fn open_notes_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes_find.is_none() {
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(tr!("Find in the notes", "Поиск в заметках"))
            });
            let watch = cx.subscribe(&input, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(find) = &mut this.notes_find
                {
                    find.pattern = pattern(&input.read(cx).value());
                    this.search_notes(true, cx);
                    this.search_releases();
                    cx.notify();
                }
            });
            self.notes_find = Some(NotesFind {
                input,
                _watch: watch,
                pattern: None,
                hits: Vec::new(),
                current: 0,
                without: HashSet::new(),
            });
            self.load_all_notes();
        }
        if let Some(find) = &self.notes_find {
            find.input.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            });
        }
        cx.notify();
    }

    pub fn close_notes_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notes_find = None;
        if let Some(view) = &mut self.notes_view {
            view.searched = None;
            view.state
                .update(cx, |state, cx| state.clear_range_highlights(cx));
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn step_notes_find(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &mut self.notes_find else {
            return;
        };
        let n = find.hits.len();
        if n > 0 {
            find.current = (find.current + if back { n - 1 } else { 1 }) % n;
        }
        find.input.update(cx, |input, cx| input.focus(window, cx));
        self.mark_notes(true, cx);
        cx.notify();
    }

    /// Finds the matches in the notes shown: from the first one again, or
    /// only if the text has changed since.
    fn search_notes(&mut self, again: bool, cx: &mut Context<Self>) {
        let (Some(view), Some(find)) = (&mut self.notes_view, &mut self.notes_find) else {
            return;
        };
        let text = view.state.read(cx).rendered_text();
        if !again && view.searched.as_ref() == Some(&text) {
            return;
        }
        find.hits = find.pattern.as_ref().map_or_else(Vec::new, |pattern| {
            let found = pattern.find_iter(text.as_str());
            found.map(|m| m.range()).collect()
        });
        // Newer notes do not scroll what is being read.
        let first = again || view.searched.as_ref().is_none_or(RenderedText::is_empty);
        find.current = if first {
            0
        } else {
            find.current.min(find.hits.len().saturating_sub(1))
        };
        view.searched = Some(text);
        self.mark_notes(first, cx);
        cx.notify();
    }

    fn mark_notes(&self, reveal: bool, cx: &mut Context<Self>) {
        let (Some(view), Some(find)) = (&self.notes_view, &self.notes_find) else {
            return;
        };
        let marks = find.hits.iter().enumerate();
        let marks = marks.map(|(i, hit)| RangeHighlight::new(hit.clone(), mark(i == find.current)));
        let current = find.hits.get(find.current).filter(|_| reveal);
        view.state.update(cx, |state, cx| {
            let marked = state.set_range_highlights(marks, cx);
            let shown = current.map_or(Ok(()), |hit| state.reveal_range(hit.clone(), cx));
            if let Err(e) = marked.and(shown) {
                log::warn!("the matches in the notes: {e}");
            }
        });
    }

    /// The notes of all the releases, for the search to go through. Most are
    /// in the list itself; the others are taken from the cache or asked for.
    fn load_all_notes(&mut self) {
        let lang = crate::i18n::lang();
        for release in self.releases.clone() {
            let key = (release.tag.clone(), lang);
            if self.notes.contains_key(&key) {
                continue;
            }
            if !release.has_notes_file(lang) {
                self.notes.insert(key, Ok(release.body_notes()));
            } else if let Some(text) = releases::load_cached_notes(&release.tag, lang) {
                self.notes.insert(key, Ok(text));
            } else {
                self.load_notes(&release.tag);
            }
        }
    }

    /// Finds the releases to dim. One whose notes are not known is not.
    pub fn search_releases(&mut self) {
        let Some(find) = &mut self.notes_find else {
            return;
        };
        find.without.clear();
        let Some(pattern) = &find.pattern else {
            return;
        };
        let lang = crate::i18n::lang();
        for ((tag, of), notes) in &self.notes {
            if *of == lang
                && let Ok(text) = notes
                && !pattern.is_match(&plain(text))
            {
                find.without.insert(tag.clone());
            }
        }
    }

    /// The notes are now shown in another language.
    pub fn notes_language_changed(&mut self) {
        if self.notes_find.is_some() {
            self.load_all_notes();
            self.search_releases();
        }
    }

    pub fn render_notes_find(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let find = self.notes_find.as_ref()?;
        Some(find_bar(
            "notes-find",
            &find.input,
            find.counter(),
            Self::step_notes_find,
            Self::close_notes_find,
            palette,
            cx,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{pattern, plain};

    #[test]
    fn a_query_is_literal_and_any_space_matches_a_line_end() {
        let find = |query: &str, text: &str| {
            let found = pattern(query).unwrap().find(text);
            found.map(|m| m.as_str().to_owned())
        };
        assert_eq!(find("ДЕМКИ", "Новые демки"), Some("демки".into()));
        assert_eq!(find("r_mode -1", "r_mode\n-1"), Some("r_mode\n-1".into()));
        // Typed up to its space.
        assert_eq!(find("new ", "a new"), Some("new".into()));
        assert_eq!(find("cl.*", "cl_maxfps"), None);
        assert!(pattern("").is_none() && pattern("  ").is_none());
    }

    #[test]
    fn markdown_is_searched_as_it_reads() {
        let source = "- **Vulkan** `r_mode`: see [the *guide*](https://example.com/opengl).";
        assert_eq!(plain(source), "- Vulkan r_mode: see the guide.");
        assert_eq!(plain("a [b](c"), "a b");
        assert_eq!(plain("no links"), "no links");
    }
}
