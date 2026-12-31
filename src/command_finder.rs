//! The game's commands and variables to look through (**Game commands** over
//! the config editor, `Ctrl+Shift+F`): found by their names and help, with
//! the lines of the config that have the one chosen, and a button that adds
//! it there.

use std::cmp::Ordering;
use std::collections::HashMap;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::config_editor;
use crate::cvars::{self, Entry, Kind};
use crate::releases;
use crate::theme::{Palette, sc};

const WIDTH: f32 = 860.;
const HEIGHT: f32 = 520.;
/// The lines of the config offered for one name.
const MAX_LINES: usize = 6;

pub struct CommandFinder {
    app: WeakEntity<QzApp>,
    input: Entity<InputState>,
    found: Vec<&'static Entry>,
    chosen: usize,
    scroll: UniformListScrollHandle,
    help: Entity<TextViewState>,
    /// The lines (from 0) of the config by the names in them; the dialog
    /// lies over the editor, so they stay true while it is open.
    lines: HashMap<&'static str, Vec<usize>>,
    /// The config names can be added to.
    config: Option<String>,
    _search: Subscription,
}

impl CommandFinder {
    fn new(
        app: WeakEntity<QzApp>,
        lines: HashMap<&'static str, Vec<usize>>,
        config: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!(
                "A name or words of its description",
                "Название или слова из описания (на английском)"
            ))
        });
        let search = cx.subscribe_in(
            &input,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    this.found = cvars::search(&input.read(cx).value());
                    this.choose(0, cx);
                }
                InputEvent::PressEnter { .. } => this.enter(window, cx),
                _ => {}
            },
        );
        let help = cx.new(|cx| TextViewState::markdown("", cx));
        let mut this = Self {
            app,
            input,
            found: cvars::search(""),
            chosen: 0,
            scroll: UniformListScrollHandle::new(),
            help,
            lines,
            config,
            _search: search,
        };
        this.choose(0, cx);
        this
    }

    fn entry(&self) -> Option<&'static Entry> {
        self.found.get(self.chosen).copied()
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.chosen = index.min(self.found.len().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.chosen, ScrollStrategy::Nearest);
        if let Some(entry) = self.entry() {
            let text = config_editor::describe(entry);
            self.help.update(cx, |help, cx| help.set_text(&text, cx));
        }
        cx.notify();
    }

    fn step(&mut self, up: bool, cx: &mut Context<Self>) {
        let index = if up {
            self.chosen.saturating_sub(1)
        } else {
            self.chosen + 1
        };
        self.choose(index, cx);
    }

    /// Goes to the name chosen in the config, or adds it when it is not there.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entry() else {
            return;
        };
        match self.lines.get(entry.name) {
            Some(lines) => self.go_to(lines[0], window, cx),
            None => self.add(entry, window, cx),
        }
    }

    fn go_to(&self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(window, cx, move |app, window, cx| {
            app.show_config_line(line, window, cx)
        });
    }

    fn add(&self, entry: &'static Entry, window: &mut Window, cx: &mut Context<Self>) {
        if self.config.is_some() && entry.can_be_set() {
            self.leave(window, cx, move |app, window, cx| {
                app.add_to_config(entry, window, cx)
            });
        }
    }

    /// Closes the dialog, then runs `then`: the closing gives the focus back
    /// to what had it.
    fn leave(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut QzApp, &mut Window, &mut Context<QzApp>) + 'static,
    ) {
        window.close_dialog(cx);
        let app = self.app.clone();
        window.defer(cx, move |window, cx| {
            app.update(cx, |app, cx| then(app, window, cx)).ok();
        });
    }

    fn row(&self, index: usize, palette: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let entry = *self.found.get(index)?;
        let chosen = index == self.chosen;
        let row = h_flex()
            .id(("command", index))
            .w_full()
            .h(sc(44.))
            .px_3()
            .gap_2()
            .rounded(px(7.))
            .cursor_pointer()
            .when(chosen, |d| d.bg(palette.layer_strong))
            .when(!chosen, |d| d.hover(|d| d.bg(palette.hover)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_family(cx.theme().mono_font_family.clone())
                            .truncate()
                            .child(entry.name),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.ink3)
                            .truncate()
                            .child(entry.summary()),
                    ),
            )
            .when(self.lines.contains_key(entry.name), |d| {
                d.child(
                    Icon::new(IconName::FileCode)
                        .size(px(14.))
                        .flex_none()
                        .text_color(palette.good),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| this.choose(index, cx)));
        Some(row.into_any_element())
    }

    fn details(&self, entry: &'static Entry, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let kind = match entry.kind {
            Kind::Cmd => tr!("command", "команда"),
            Kind::Var => tr!("variable", "переменная"),
        };
        let lines = self.lines.get(entry.name);
        let mut foot = h_flex().flex_none().flex_wrap().gap_1p5().items_center();
        if let Some(lines) = lines {
            foot = foot
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.ink2)
                        .child(tr!("In this config, line", "В этом конфиге, строка")),
                )
                .children(lines.iter().take(MAX_LINES).enumerate().map(|(i, &line)| {
                    Button::new(("command-line", i))
                        .outline()
                        .xsmall()
                        .label((line + 1).to_string())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.go_to(line, window, cx);
                        }))
                }))
                .when(lines.len() > MAX_LINES, |d| {
                    d.child(div().text_xs().text_color(palette.ink3).child(tr!(
                        format!("and {} more", lines.len() - MAX_LINES),
                        format!("и ещё {}", lines.len() - MAX_LINES)
                    )))
                });
        }
        let add = Button::new("command-add")
            .small()
            .icon(IconName::Plus)
            .label(tr!("Add to the config", "Добавить в конфиг"))
            .disabled(self.config.is_none() || !entry.can_be_set())
            .when_some(self.config.clone(), |b, name| {
                b.tooltip(tr!(
                    format!("Puts a line with it into {name}; nothing is saved yet"),
                    format!("Вставляет строку с ней в {name}; файл пока не сохраняется")
                ))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.add(entry, window, cx)));
        // What Enter does stands out.
        let add = if lines.is_none() {
            add.primary()
        } else {
            add.outline()
        };

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_4()
            .gap_2()
            .child(
                h_flex()
                    .flex_none()
                    .gap_2()
                    .items_baseline()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(cx.theme().mono_font_family.clone())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(entry.name),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(kind),
                    ),
            )
            .child(
                div().flex_1().min_h_0().text_sm().child(
                    TextView::new(&self.help)
                        .scrollable(true)
                        .selectable(true)
                        .size_full(),
                ),
            )
            .child(foot)
            .child(h_flex().flex_none().child(add))
    }
}

/// What version of the game the list is of, and whether it lags behind the
/// one `installed`.
fn list_version(list: &str, installed: Option<&str>) -> (String, bool) {
    let order = installed
        .filter(|v| releases::parse_version(v).is_some())
        .map(|v| (v, releases::compare(list, v)));
    let text = match order {
        None => tr!(
            format!("The list is of version {list}"),
            format!("Список из версии {list}")
        ),
        Some((_, Ordering::Equal)) => tr!(
            format!("The list is of version {list}, the same as your game"),
            format!("Список из версии {list}, как и ваша игра")
        ),
        Some((game, Ordering::Less)) => tr!(
            format!(
                "The list is of version {list} and lags behind your game ({game}): what is new in it may be missing here"
            ),
            format!(
                "Список из версии {list} и отстаёт от вашей игры ({game}): нового в ней здесь может не быть"
            )
        ),
        Some((game, Ordering::Greater)) => tr!(
            format!(
                "The list is of version {list}, newer than your game ({game}): it may lack some of these"
            ),
            format!(
                "Список из версии {list}, новее вашей игры ({game}): чего-то из него в ней может не быть"
            )
        ),
    };
    (text, matches!(order, Some((_, Ordering::Less))))
}

impl Render for CommandFinder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let height = sc(HEIGHT).min(window.viewport_size().height - px(170.));
        let count = self.found.len();
        let details = self.entry().map(|entry| self.details(entry, &palette, cx));
        let nothing = details.is_none();
        let app = self.app.upgrade();
        let installed = app.and_then(|app| app.read(cx).installed_version.clone());
        let (version, lags) = list_version(cvars::version(), installed.as_deref());

        v_flex()
            .h(height)
            .gap_3()
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.step(true, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.step(false, cx);
                cx.stop_propagation();
            }))
            .child(
                h_flex()
                    .flex_none()
                    .gap_3()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.input)
                                .prefix(Icon::new(IconName::Search).size(px(14.)))
                                .cleanable(true),
                        ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(tr!(format!("Found: {count}"), format!("Найдено: {count}"))),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(palette.stroke)
                    .overflow_hidden()
                    .when(nothing, |d| {
                        d.child(
                            div()
                                .size_full()
                                .p_4()
                                .text_sm()
                                .text_color(palette.ink3)
                                .child(tr!(
                                    "The game has no such command or variable",
                                    "Такой команды или переменной в игре нет"
                                )),
                        )
                    })
                    .when_some(details, |d, details| {
                        d.child(
                            div()
                                .relative()
                                .w(sc(340.))
                                .flex_none()
                                .h_full()
                                .border_r_1()
                                .border_color(palette.stroke)
                                .child(
                                    uniform_list(
                                        "commands",
                                        count,
                                        cx.processor(
                                            |this, range: std::ops::Range<usize>, _, cx| {
                                                let palette = Palette::get(cx);
                                                range
                                                    .filter_map(|i| this.row(i, &palette, cx))
                                                    .collect::<Vec<_>>()
                                            },
                                        ),
                                    )
                                    .track_scroll(&self.scroll)
                                    .size_full()
                                    .p_1p5(),
                                )
                                .child(Scrollbar::vertical(&self.scroll)),
                        )
                        .child(details)
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(if lags { palette.warn } else { palette.ink3 })
                    .child(version),
            )
    }
}

impl QzApp {
    pub fn open_command_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.has_active_dialog(cx) {
            return;
        }
        // Over the history the text is not seen: a list to read only.
        let doc = match &self.config_doc {
            Some((_, Ok(file))) if self.config_history.is_none() => Some(file),
            _ => None,
        };
        let lines = doc
            .map(|_| config_editor::lines_by_name(&self.config_editor.read(cx).value()))
            .unwrap_or_default();
        let config = doc
            .filter(|file| file.locked.is_none())
            .map(|_| self.config_name());
        let weak = cx.entity().downgrade();
        let view = cx.new(|cx| CommandFinder::new(weak, lines, config, window, cx));
        let input = view.read(cx).input.clone();
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr!("Game commands", "Команды игры"))
                .width(sc(WIDTH))
                // Enter is the view's: it may have nothing to do.
                .on_ok(|_, _, _| false)
                .child(view.clone())
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn show_config_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.config_editor.update(cx, |editor, cx| {
            let text = editor.value();
            let start: usize = text.split_inclusive('\n').take(line).map(str::len).sum();
            let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
            editor.set_selected_range(start..end, cx);
            editor.focus(window, cx);
        });
    }

    /// Puts a line with `entry` under the caret's, or at the end of a config
    /// that was only being read, its value selected; the config is then
    /// being edited.
    fn add_to_config(&mut self, entry: &Entry, window: &mut Window, cx: &mut Context<Self>) {
        let editing = std::mem::replace(&mut self.config_editing, true);
        self.config_editor.update(cx, |editor, cx| {
            let text = editor.value().to_string();
            let caret = if editing { editor.cursor() } else { text.len() };
            let new = config_editor::insertion(&text, caret, entry);
            editor.set_selected_range(new.at..new.at, cx);
            editor.replace(new.text, window, cx);
            editor.set_selected_range(new.select, cx);
            editor.focus(window, cx);
        });
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::list_version;

    #[test]
    fn tells_whether_the_list_lags() {
        let list = "4.2.0-preview-1";
        let lags = |installed| list_version(list, installed).1;
        assert!(lags(Some("4.2.0-preview-2")) && lags(Some("4.2.0")));
        assert!(!lags(Some(list)) && !lags(Some("4.1.0")));
        // Nothing to compare with.
        for installed in [None, Some("unknown")] {
            let (text, lags) = list_version(list, installed);
            assert!(text.ends_with(list) && !lags);
        }
    }
}
