//! The config editor: gpui-component's code editor with Quake Zero's syntax
//! (after the VS Code extension `Fan4Metal/qlcfg`: commands, variables, key
//! names, numbers, strings, `;` and comments), completion of the game's
//! commands, variables, key names and listed values, and the help of the name
//! under the pointer, all from [`crate::cvars`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use anyhow::Result;
use gpui_kit::component::input::{
    CompletionProvider, EditorState, FoldRange, HighlightStyleResolver, HoverProvider, InputEdit,
    InputHighlighter, Rope, RopeExt,
};
use gpui_kit::{App, AppContext as _, Context, Entity, HighlightStyle, SharedString, Task, Window};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    Documentation, Hover, HoverContents, MarkupContent, MarkupKind, TextEdit,
};

use crate::cvars::{self, Kind};

/// The editor's language name; nothing else is highlighted under it.
pub const LANGUAGE: &str = "quakezero-cfg";

/// Results offered at most, so a one-letter prefix stays quick.
const MAX_ITEMS: usize = 150;

/// What a stretch of a config is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tok {
    Comment,
    String,
    Separator,
    Number,
    Command,
    Variable,
    Key,
}

impl Tok {
    /// The theme's highlight name (the `highlight.syntax` part of theme.json).
    fn style_name(self) -> &'static str {
        match self {
            Tok::Comment => "comment",
            Tok::String => "string",
            Tok::Separator => "punctuation.delimiter",
            Tok::Number => "number",
            Tok::Command => "keyword",
            Tok::Variable => "variable",
            Tok::Key => "constant",
        }
    }
}

/// A word of a command line, as the game splits it.
#[derive(Debug, Clone, PartialEq)]
struct Word {
    range: Range<usize>,
    /// Its place in its command: 0 is the command itself.
    index: usize,
    /// The command it belongs to, lower-cased.
    command: String,
    quoted: bool,
}

fn is_number(word: &str) -> bool {
    let digits = word.strip_prefix('-').unwrap_or(word);
    !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.chars().any(|c| c.is_ascii_digit())
}

/// Splits `text` into words, comments and separators the way the game reads
/// a config: commands end at a line break or a `;` outside quotes, `//` and
/// `/* */` are comments. Inside quotes (the command of a `bind` or an
/// `alias`) the words are split again, so the names there are found too.
fn scan(text: &str) -> (Vec<Word>, Vec<(Range<usize>, Tok)>) {
    let bytes = text.as_bytes();
    let mut words = Vec::new();
    let mut marks = Vec::new();
    let mut i = 0;
    let mut index = 0;
    let mut command = String::new();
    let mut in_quote: Option<usize> = None;
    let mut quote_index = 0;
    let mut quote_command = String::new();
    while i < bytes.len() {
        let c = bytes[i];
        if in_quote.is_none() && c == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = text[i..].find('\n').map_or(text.len(), |e| i + e);
            marks.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        if in_quote.is_none() && c == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let end = text[i + 2..]
                .find("*/")
                .map_or(text.len(), |e| i + 2 + e + 2);
            marks.push((i..end, Tok::Comment));
            i = end;
            continue;
        }
        match c {
            b'\n' => {
                if let Some(open) = in_quote.take() {
                    marks.push((open..i, Tok::String));
                }
                index = 0;
                command.clear();
                i += 1;
            }
            b'"' => {
                if let Some(open) = in_quote.take() {
                    marks.push((open..i + 1, Tok::String));
                    index += 1;
                } else {
                    in_quote = Some(i);
                    quote_index = 0;
                    quote_command.clear();
                }
                i += 1;
            }
            b';' => {
                marks.push((i..i + 1, Tok::Separator));
                if in_quote.is_some() {
                    quote_index = 0;
                    quote_command.clear();
                } else {
                    index = 0;
                    command.clear();
                }
                i += 1;
            }
            c if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                let quoted = in_quote.is_some();
                // A comment ends a word outside quotes only: inside them it
                // is text, and stopping there would never move on.
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b';' | b'"')
                    && (quoted
                        || bytes[i] != b'/'
                        || !matches!(bytes.get(i + 1), Some(b'/' | b'*')))
                {
                    i += 1;
                }
                let (idx, cmd) = if quoted {
                    (&mut quote_index, &mut quote_command)
                } else {
                    (&mut index, &mut command)
                };
                if *idx == 0 {
                    *cmd = text[start..i].to_ascii_lowercase();
                }
                words.push(Word {
                    range: start..i,
                    index: *idx,
                    command: cmd.clone(),
                    quoted,
                });
                *idx += 1;
            }
        }
    }
    if let Some(open) = in_quote {
        marks.push((open..text.len(), Tok::String));
    }
    (words, marks)
}

/// What a word is, from its place and the game's names.
fn classify(word: &Word, text: &str) -> Option<Tok> {
    let s = &text[word.range.clone()];
    if is_number(s) {
        // A number in quotes is a string's text, as `seta cg_fov "110"`.
        return (!word.quoted).then_some(Tok::Number);
    }
    match word.index {
        0 => cvars::find(s).map(|e| match e.kind {
            Kind::Cmd => Tok::Command,
            Kind::Var => Tok::Variable,
        }),
        1 if cvars::TAKES_VARIABLE.contains(&word.command.as_str()) => {
            cvars::find(s).is_some().then_some(Tok::Variable)
        }
        1 if matches!(word.command.as_str(), "bind" | "unbind") => Some(Tok::Key),
        _ => None,
    }
}

/// Highlight runs over the whole text, ordered and not overlapping; strings
/// keep the colour of the names inside them.
fn highlights(text: &str) -> Vec<(Range<usize>, Tok)> {
    let (words, marks) = scan(text);
    let mut names: Vec<(Range<usize>, Tok)> = words
        .iter()
        .filter_map(|w| classify(w, text).map(|t| (w.range.clone(), t)))
        .collect();
    names.retain(|(r, _)| {
        !marks
            .iter()
            .any(|(m, t)| *t == Tok::Comment && m.start <= r.start && r.end <= m.end)
    });
    // Split the string marks around the names and separators inside them.
    let mut runs = Vec::new();
    let mut inner: Vec<(Range<usize>, Tok)> = names;
    inner.extend(marks.iter().filter(|(_, t)| *t == Tok::Separator).cloned());
    inner.sort_by_key(|(r, _)| r.start);
    let mut k = 0;
    let mut strings: Vec<&(Range<usize>, Tok)> =
        marks.iter().filter(|(_, t)| *t != Tok::Separator).collect();
    strings.sort_by_key(|(r, _)| r.start);
    for (range, tok) in strings {
        while k < inner.len() && inner[k].0.start < range.start {
            runs.push(inner[k].clone());
            k += 1;
        }
        if *tok == Tok::String {
            let mut at = range.start;
            while k < inner.len() && inner[k].0.end <= range.end {
                if inner[k].0.start > at {
                    runs.push((at..inner[k].0.start, Tok::String));
                }
                at = inner[k].0.end;
                runs.push(inner[k].clone());
                k += 1;
            }
            if at < range.end {
                runs.push((at..range.end, Tok::String));
            }
        } else {
            while k < inner.len() && inner[k].0.end <= range.end {
                k += 1;
            }
            runs.push((range.clone(), *tok));
        }
    }
    runs.extend(inner[k..].iter().cloned());
    runs
}

struct CfgHighlighter {
    runs: Vec<(Range<usize>, Tok)>,
}

impl InputHighlighter for CfgHighlighter {
    fn language(&self) -> SharedString {
        LANGUAGE.into()
    }

    fn update(
        &mut self,
        _: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        // Configs are small: scanning the whole text is quicker than keeping
        // track of what an edit changed.
        self.runs = highlights(&text.to_string());
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut out = Vec::new();
        let mut at = range.start;
        let first = self.runs.partition_point(|(r, _)| r.end <= range.start);
        for (r, tok) in &self.runs[first..] {
            if r.start >= range.end {
                break;
            }
            let start = r.start.max(range.start);
            let end = r.end.min(range.end);
            if start > at {
                out.push((at..start, HighlightStyle::default()));
            }
            if end > start {
                let style = resolver.style(tok.style_name()).unwrap_or_default();
                out.push((start..end, style));
                at = end;
            }
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

/// The word around `offset`, or the one ending there, in `text`.
fn word_at(text: &str, offset: usize) -> Option<Word> {
    let (words, _) = scan(text);
    words
        .into_iter()
        .find(|w| w.range.start <= offset && offset <= w.range.end)
}

/// Whether the caret at `offset` is inside a comment: typing there is
/// prose, nothing is completed. A `//` comment runs to the end of its line,
/// the caret there included; a `/* */` one ends before its `*/` is passed.
fn in_comment(text: &str, offset: usize) -> bool {
    let (_, marks) = scan(text);
    marks.iter().any(|(m, t)| {
        let closed = m.end - m.start >= 4
            && text[m.start..].starts_with("/*")
            && text[..m.end].ends_with("*/");
        *t == Tok::Comment && m.start < offset && (offset < m.end || offset == m.end && !closed)
    })
}

/// The Markdown of a name: its help, then its default, range and flags.
pub fn describe(entry: &cvars::Entry) -> String {
    let mut text = String::new();
    if entry.is_described() {
        text.push_str(&entry.markdown());
    } else {
        text.push_str(tr!("No description in the game.", "В игре нет описания."));
    }
    if entry.kind == Kind::Var {
        let mut facts = Vec::new();
        if !entry.default.is_empty() {
            facts.push(tr!(
                format!("Default `{}`", entry.default),
                format!("По умолчанию `{}`", entry.default)
            ));
        }
        match (entry.min.is_empty(), entry.max.is_empty()) {
            (false, false) => facts.push(tr!(
                format!("from `{}` to `{}`", entry.min, entry.max),
                format!("от `{}` до `{}`", entry.min, entry.max)
            )),
            (false, true) => facts.push(tr!(
                format!("at least `{}`", entry.min),
                format!("не меньше `{}`", entry.min)
            )),
            (true, false) => facts.push(tr!(
                format!("at most `{}`", entry.max),
                format!("не больше `{}`", entry.max)
            )),
            _ => {}
        }
        if entry.archived() {
            facts.push(tr!("saved in qzconfig.cfg", "сохраняется в qzconfig.cfg").into());
        }
        if entry.latched() {
            facts.push(
                tr!(
                    "takes effect after a restart",
                    "действует после перезапуска"
                )
                .into(),
            );
        }
        if entry.cheat() {
            facts.push(tr!("cheat-protected", "защищена от читов").into());
        }
        if entry.read_only() {
            facts.push(tr!("read-only", "только для чтения").into());
        }
        if !facts.is_empty() {
            text.push_str("\n\n");
            text.push_str(&facts.join(" · "));
        }
    }
    text
}

fn markdown(value: String) -> MarkupContent {
    MarkupContent {
        kind: MarkupKind::Markdown,
        value,
    }
}

struct CfgHover;

impl HoverProvider for CfgHover {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let source = text.to_string();
        let found = word_at(&source, offset).and_then(|w| {
            let name = &source[w.range.clone()];
            let entry = cvars::find(name)?;
            // A word after `bind` is a key, not a name, even if one is spelt so.
            (!(w.index == 1 && matches!(w.command.as_str(), "bind" | "unbind")))
                .then_some((w, entry))
        });
        let hover = found.map(|(w, entry)| Hover {
            contents: HoverContents::Markup(markdown(format!(
                "**{}**\n\n{}",
                entry.name,
                describe(entry)
            ))),
            range: Some(lsp_types::Range {
                start: text.offset_to_position(w.range.start),
                end: text.offset_to_position(w.range.end),
            }),
        });
        Task::ready(Ok(hover))
    }
}

/// The configs of the game's folder by file name, for `exec`: the app
/// fills it whenever it reads the folder.
pub type ConfigNames = Rc<RefCell<Vec<String>>>;

struct CfgCompletion {
    configs: ConfigNames,
}

impl CfgCompletion {
    fn items(text: &Rope, offset: usize, configs: &[String]) -> Vec<CompletionItem> {
        let source = text.to_string();
        if in_comment(&source, offset) {
            return Vec::new();
        }
        let (word, prefix, index, command) = match word_at(&source, offset) {
            Some(w) => (
                w.range.start..offset,
                source[w.range.start..offset].to_owned(),
                w.index,
                w.command,
            ),
            None => {
                // At a space: the next word of the command the caret is in.
                let mut probe = source[..offset].to_owned();
                probe.push('x');
                let w = word_at(&probe, offset + 1);
                let (index, command) = w.map_or((0, String::new()), |w| (w.index, w.command));
                (offset..offset, String::new(), index, command)
            }
        };
        let edit_range = lsp_types::Range {
            start: text.offset_to_position(word.start),
            end: text.offset_to_position(word.end),
        };
        let item =
            |label: String, kind, detail: Option<String>, doc: Option<String>| CompletionItem {
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range: edit_range,
                    new_text: label.clone(),
                })),
                label,
                kind: Some(kind),
                detail,
                documentation: doc.map(|d| Documentation::MarkupContent(markdown(d))),
                ..Default::default()
            };
        let names = |kinds: &[Kind]| -> Vec<CompletionItem> {
            cvars::matching(&prefix, kinds)
                .into_iter()
                .take(MAX_ITEMS)
                .map(|e| {
                    let kind = match e.kind {
                        Kind::Cmd => CompletionItemKind::FUNCTION,
                        Kind::Var => CompletionItemKind::VARIABLE,
                    };
                    let detail = (e.kind == Kind::Var && !e.default.is_empty())
                        .then(|| e.default.to_owned());
                    item(e.name.to_owned(), kind, detail, Some(describe(e)))
                })
                .collect()
        };
        match index {
            0 => names(&[Kind::Cmd, Kind::Var]),
            1 if cvars::TAKES_VARIABLE.contains(&command.as_str()) => names(&[Kind::Var]),
            1 if command.eq_ignore_ascii_case("exec") => {
                // The configs there are, without `.cfg` as the game adds it;
                // with it once the typed text has a dot.
                let needle = prefix.to_ascii_lowercase();
                configs
                    .iter()
                    .filter_map(|name| {
                        let lower = name.to_ascii_lowercase();
                        let short = lower.ends_with(".cfg") && !needle.contains('.');
                        let label = if short {
                            &name[..name.len() - 4]
                        } else {
                            name.as_str()
                        };
                        label.to_ascii_lowercase().starts_with(&needle).then(|| {
                            let detail = short.then(|| name.clone());
                            item(label.to_owned(), CompletionItemKind::FILE, detail, None)
                        })
                    })
                    .take(MAX_ITEMS)
                    .collect()
            }
            1 if matches!(command.as_str(), "bind" | "unbind") => {
                let needle = prefix.to_ascii_uppercase();
                cvars::KEYS
                    .iter()
                    .filter(|k| k.starts_with(&needle))
                    .map(|k| item((*k).to_owned(), CompletionItemKind::CONSTANT, None, None))
                    .collect()
            }
            1 => {
                // The value of a variable: those its help lists, and its default.
                let Some(entry) = cvars::find(&command).filter(|e| e.kind == Kind::Var) else {
                    return Vec::new();
                };
                let mut items: Vec<CompletionItem> = entry
                    .values()
                    .into_iter()
                    .filter(|(v, _)| v.starts_with(&prefix))
                    .map(|(v, meaning)| item(v, CompletionItemKind::VALUE, Some(meaning), None))
                    .collect();
                if !entry.default.is_empty()
                    && entry.default.starts_with(&prefix)
                    && !items.iter().any(|i| i.label == entry.default)
                {
                    items.push(item(
                        entry.default.to_owned(),
                        CompletionItemKind::VALUE,
                        Some(tr!("default", "по умолчанию").into()),
                        None,
                    ));
                }
                items
            }
            _ => Vec::new(),
        }
    }
}

impl CompletionProvider for CfgCompletion {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        Task::ready(Ok(CompletionResponse::Array(Self::items(
            text,
            offset,
            &self.configs.borrow(),
        ))))
    }

    fn is_completion_trigger(&self, _: usize, new_text: &str, _: &mut App) -> bool {
        let mut chars = new_text.chars();
        matches!((chars.next(), chars.next()), (Some(c), None)
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-' | '.'))
    }
}

/// Comments out the lines `range` touches in `text`, or uncomments them
/// when each of them (blank ones aside) is a comment, as `Ctrl+/` does in
/// code editors: `// ` goes in at the least indentation of the lines and
/// comes out with the space after it. Returns the byte range of those lines
/// and their new text.
pub fn toggle_comment(text: &str, range: Range<usize>) -> (Range<usize>, String) {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    // A selection that ends at the start of a line leaves that line out.
    let mut last = range.end.max(range.start);
    if range.end > range.start && text[..range.end].ends_with('\n') {
        last -= 1;
    }
    let end = text[last..].find('\n').map_or(text.len(), |i| last + i);
    let lines: Vec<&str> = text[start..end].split('\n').collect();
    let indent = |l: &str| l.len() - l.trim_start_matches([' ', '\t']).len();
    let blank = |l: &str| l.trim().is_empty();
    let all_blank = lines.iter().all(|l| blank(l));
    let commented = !all_blank
        && lines
            .iter()
            .filter(|l| !blank(l))
            .all(|l| l.trim_start_matches([' ', '\t']).starts_with("//"));
    let column = lines
        .iter()
        .filter(|l| all_blank || !blank(l))
        .map(|l| indent(l))
        .min()
        .unwrap_or(0);
    let new: Vec<String> = lines
        .iter()
        .map(|&l| {
            if commented {
                if blank(l) {
                    return l.to_owned();
                }
                let at = indent(l);
                let rest = &l[at + 2..];
                format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
            } else if blank(l) && !all_blank {
                l.to_owned()
            } else {
                let at = column.min(l.len());
                format!("{}// {}", &l[..at], &l[at..])
            }
        })
        .collect();
    (start..end, new.join("\n"))
}

/// The lines (from 0) that set or run each of the game's names, those inside
/// quotes too; a name only mentioned, as in a chat text, does not count.
pub fn lines_by_name(text: &str) -> HashMap<&'static str, Vec<usize>> {
    let mut names: HashMap<&'static str, Vec<usize>> = HashMap::new();
    let (mut line, mut at) = (0, 0);
    for word in scan(text).0 {
        line += text[at..word.range.start].matches('\n').count();
        at = word.range.start;
        if word.index > 1
            || word.index == 1 && !cvars::TAKES_VARIABLE.contains(&word.command.as_str())
        {
            continue;
        }
        if let Some(entry) = cvars::find(&text[word.range]) {
            let lines = names.entry(entry.name).or_default();
            if lines.last() != Some(&line) {
                lines.push(line);
            }
        }
    }
    names
}

/// A line to put into a config: `text` at the byte `at`, then `select`.
#[derive(Debug, PartialEq)]
pub struct Insertion {
    pub at: usize,
    pub text: String,
    pub select: Range<usize>,
}

/// A line with `entry` for the config `text`, under the line of `caret`, or
/// in it when it is blank. A variable gets its default, and that is what is
/// selected; a `+command` is only of use on a key, so it gets a `bind` whose
/// key is.
pub fn insertion(text: &str, caret: usize, entry: &cvars::Entry) -> Insertion {
    let name = entry.name.replace('#', "1");
    let (before, chosen, after) = match entry.kind {
        Kind::Var => {
            let set = if entry.archived() { "seta" } else { "set" };
            let value = entry.default.replace('"', "");
            (format!("{set} {name} \""), value, "\"".to_owned())
        }
        Kind::Cmd if name.starts_with('+') => {
            ("bind ".to_owned(), "KEY".to_owned(), format!(" \"{name}\""))
        }
        Kind::Cmd => (name, String::new(), String::new()),
    };
    let start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let end = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
    let blank = text[start..end].trim().is_empty();
    let lead = if blank { "" } else { "\n" };
    // The last line of a file that ended with a line break still does.
    let tail = if blank && end == text.len() && start > 0 {
        "\n"
    } else {
        ""
    };
    let from = end + lead.len() + before.len();
    Insertion {
        at: end,
        select: from..from + chosen.len(),
        text: format!("{lead}{before}{chosen}{after}{tail}"),
    }
}

/// The editor's state, with the config language, completion and help;
/// `configs` are offered after `exec`.
pub fn new(window: &mut Window, cx: &mut App, configs: ConfigNames) -> Entity<EditorState> {
    let state = cx.new(|cx| {
        EditorState::new(window, cx)
            .language(LANGUAGE)
            .line_number(true)
            .folding(false)
    });
    state.update(cx, |state, cx| {
        state.set_highlighter_factory(
            Rc::new(|language: &str| {
                (language == LANGUAGE)
                    .then(|| Box::new(CfgHighlighter { runs: Vec::new() }) as Box<_>)
            }),
            cx,
        );
        state.lsp_mut().completion_provider = Some(Rc::new(CfgCompletion { configs }));
        state.lsp_mut().hover_provider = Some(Rc::new(CfgHover));
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_comments_on_lines() {
        let toggle = |text: &str, range: Range<usize>| {
            let (lines, new) = toggle_comment(text, range);
            format!("{}{}{}", &text[..lines.start], new, &text[lines.end..])
        };
        // The caret's line only.
        assert_eq!(
            toggle("seta a 1\nseta b 2\n", 2..2),
            "// seta a 1\nseta b 2\n"
        );
        assert_eq!(toggle("// seta a 1\nseta b 2", 3..3), "seta a 1\nseta b 2");
        assert_eq!(toggle("//seta a 1", 0..0), "seta a 1");
        // A selection over two lines, ending at the start of the third.
        let text = "  a\n\n    b\nc\n";
        let lines = text.find('c').unwrap();
        assert_eq!(toggle(text, 1..lines), "  // a\n\n  //   b\nc\n");
        assert_eq!(toggle("  // a\n\n  //   b\nc\n", 0..10), text);
        // One commented line among plain ones comments them all.
        assert_eq!(toggle("// a\nb", 0..6), "// // a\n// b");
        // An empty line gets a comment to write in.
        assert_eq!(toggle("a\n\nb", 2..2), "a\n// \nb");
        // Other white space before `//` is text: no cut inside a letter.
        assert_eq!(toggle("\u{3000}// a", 0..0), "// \u{3000}// a");
        assert_eq!(toggle("\r// a", 0..0), "// \r// a");
    }

    #[test]
    fn completes_nothing_in_comments() {
        let count = |text: &str| CfgCompletion::items(&Rope::from(text), text.len(), &[]).len();
        assert_eq!(count("// se"), 0);
        assert_eq!(count("seta cg_fov 90 // wi"), 0);
        assert_eq!(count("/* se"), 0);
        assert!(count("/* a */ cg_fo") > 0);
        assert!(count("/* a */ ") > 0);
        assert!(count("// a\ncg_fo") > 0);
    }

    #[test]
    fn finds_the_lines_of_names() {
        let text = "seta cg_fov \"100\"\n// cg_fov 90\nbind x \"cg_fov 30; +zoom\"\n\n\
                    say cg_fov\nCG_FOV 110; cg_fov 120\n";
        let lines = lines_by_name(text);
        assert_eq!(lines["cg_fov"], [0, 2, 5]);
        assert_eq!(lines["bind"], [2]);
        assert_eq!(lines["+zoom"], [2]);
        assert_eq!(lines["seta"], [0]);
    }

    #[test]
    fn adds_a_line_for_a_name() {
        let add = |text: &str, caret: usize, name: &str| {
            let new = insertion(text, caret, cvars::find(name).unwrap());
            let mut out = text.to_owned();
            out.insert_str(new.at, &new.text);
            (out.clone(), out[new.select].to_owned())
        };
        let fov = "seta cg_fov \"100\"";
        let chosen = "100".to_owned();
        assert_eq!(add("", 0, "cg_fov"), (fov.to_owned(), chosen.clone()));
        // Under the caret's line, or in it when it is blank.
        assert_eq!(
            add("a\nb", 0, "cg_fov"),
            (format!("a\n{fov}\nb"), chosen.clone())
        );
        assert_eq!(
            add("a\n\nb", 2, "cg_fov"),
            (format!("a\n{fov}\nb"), chosen.clone())
        );
        // At the end of a file, with a line break there or without.
        assert_eq!(
            add("a\n", 2, "cg_fov"),
            (format!("a\n{fov}\n"), chosen.clone())
        );
        assert_eq!(add("a", 1, "cg_fov"), (format!("a\n{fov}"), chosen));
        assert_eq!(
            add("", 0, "+attack"),
            ("bind KEY \"+attack\"".to_owned(), "KEY".to_owned())
        );
        assert_eq!(add("", 0, "vid_restart").0, "vid_restart");
    }

    fn runs(text: &str) -> Vec<(&str, Tok)> {
        highlights(text)
            .into_iter()
            .map(|(r, t)| (&text[r], t))
            .collect()
    }

    #[test]
    fn colours_a_config() {
        let text = "seta cg_fov \"110\" // wide\nbind MOUSE1 \"+attack; vstr x\"\ncg_drawGun 2";
        assert_eq!(
            runs(text),
            vec![
                ("seta", Tok::Command),
                ("cg_fov", Tok::Variable),
                ("\"110\"", Tok::String),
                ("// wide", Tok::Comment),
                ("bind", Tok::Command),
                ("MOUSE1", Tok::Key),
                ("\"", Tok::String),
                ("+attack", Tok::Command),
                (";", Tok::Separator),
                (" ", Tok::String),
                ("vstr", Tok::Command),
                (" x\"", Tok::String),
                ("cg_drawGun", Tok::Variable),
                ("2", Tok::Number),
            ]
        );
    }

    #[test]
    fn comments_hide_names_and_end_commands() {
        assert_eq!(
            runs("/* bind x */ unbindall"),
            vec![("/* bind x */", Tok::Comment), ("unbindall", Tok::Command)]
        );
        assert_eq!(
            runs("// seta cg_fov 90"),
            vec![("// seta cg_fov 90", Tok::Comment)]
        );
    }

    /// Inside quotes `//` and `/*` are text; the scan used to stand still
    /// on them for ever, and the window with it.
    #[test]
    fn slashes_in_quotes_are_text() {
        assert_eq!(
            runs("say \"http://a.b/c\" // x"),
            vec![
                ("say", Tok::Command),
                ("\"http://a.b/c\"", Tok::String),
                ("// x", Tok::Comment),
            ]
        );
        let text = "echo \"// a /* b\"; cg_fov 90";
        let words: Vec<&str> = scan(text).0.into_iter().map(|w| &text[w.range]).collect();
        assert_eq!(words, ["echo", "//", "a", "/*", "b", "cg_fov", "90"]);
        // Outside them a comment still ends a word.
        assert_eq!(
            runs("cg_fov//x"),
            vec![("cg_fov", Tok::Variable), ("//x", Tok::Comment)]
        );
    }

    #[test]
    fn finds_words_with_their_commands() {
        let text = "bind f \"say hi; cg_fov 90\"";
        let w = word_at(text, text.find("90").unwrap() + 1).unwrap();
        assert_eq!((w.index, w.command.as_str(), w.quoted), (1, "cg_fov", true));
        let w = word_at(text, 6).unwrap();
        assert_eq!((w.index, w.command.as_str()), (1, "bind"));
    }

    #[test]
    fn completes_names_keys_and_values() {
        let labels = |text: &str| -> Vec<String> {
            CfgCompletion::items(&Rope::from(text), text.len(), &[])
                .into_iter()
                .map(|i| i.label)
                .collect()
        };
        assert!(labels("cg_fo").contains(&"cg_fov".to_owned()));
        assert!(labels("seta cg_drawg").contains(&"cg_drawGun".to_owned()));
        assert!(labels("seta cg_drawg").iter().all(|l| !l.starts_with('+')));
        assert_eq!(
            labels("bind MOUSE"),
            ["MOUSE1", "MOUSE2", "MOUSE3", "MOUSE4", "MOUSE5"]
        );
        assert_eq!(labels("cg_drawGun "), ["0", "1", "2", "3"]);
        assert!(labels("cg_fov ").contains(&"100".to_owned()));
        let edit = CfgCompletion::items(&Rope::from("x; cg_fo"), 8, &[])
            .remove(0)
            .text_edit;
        let Some(CompletionTextEdit::Edit(edit)) = edit else {
            panic!("no edit");
        };
        assert_eq!(
            (edit.range.start.character, edit.range.end.character),
            (3, 8)
        );
    }

    #[test]
    fn completes_the_configs_after_exec() {
        let configs = ["autoexec.cfg", "metal.cfg", "metal_gfx.cfg", "Old.CFG"].map(String::from);
        let labels = |text: &str| -> Vec<String> {
            CfgCompletion::items(&Rope::from(text), text.len(), &configs)
                .into_iter()
                .map(|i| i.label)
                .collect()
        };
        assert_eq!(labels("exec me"), ["metal", "metal_gfx"]);
        assert_eq!(labels("exec "), ["autoexec", "metal", "metal_gfx", "Old"]);
        assert_eq!(labels("EXEC o"), ["Old"]);
        assert_eq!(labels("exec metal."), ["metal.cfg"]);
        assert_eq!(labels("bind x \"exec metal_"), ["metal_gfx"]);
        // Other commands do not get them.
        assert!(labels("echo me").is_empty());
    }
}
