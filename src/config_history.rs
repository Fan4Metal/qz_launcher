//! The History of a config on the Configs page: its versions (`history.rs`)
//! on the left, newest first, with what made each and its lines added and
//! removed; on the right what the chosen version changed, or what changed
//! since it, and **Restore** to put it back (itself a new version, so a
//! restore can be undone too).

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Disableable, Selectable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::history::{self, Line, Store, Version};
use crate::theme::{Palette, sc};

/// Unchanged lines shown around each group of changes.
const CONTEXT: usize = 3;

/// A version with its text, and its lines added and removed against the
/// version before it.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub version: Version,
    pub text: String,
    pub added: usize,
    pub removed: usize,
}

/// The history shown for a config.
pub struct HistoryView {
    pub path: PathBuf,
    /// Its versions once read, newest first, or why they could not be.
    pub versions: Option<Result<Vec<Loaded>, String>>,
    pub selected: usize,
    /// Changes since the chosen version (to the file now), else the changes
    /// it made (from the version before it).
    pub since: bool,
    /// The comparison shown, worked out when the choice changes.
    pub lines: Rc<Vec<Line>>,
    pub scroll: UniformListScrollHandle,
}

/// Reads the versions of the config at `path` with their texts (off the main
/// thread).
pub fn load(store: Option<Store>, path: &std::path::Path) -> Result<Vec<Loaded>, String> {
    let store = store.ok_or("there is no settings folder to keep a history in")?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let versions = store.versions(&name);
    let texts: Vec<String> = versions
        .iter()
        .map(|v| v.text().unwrap_or_default())
        .collect();
    Ok(versions
        .into_iter()
        .enumerate()
        .map(|(i, version)| {
            let older = texts.get(i + 1).map_or("", String::as_str);
            let (added, removed) = history::counts(older, &texts[i]);
            Loaded {
                version,
                text: texts[i].clone(),
                added,
                removed,
            }
        })
        .collect())
}

impl QzApp {
    pub fn history_store(&self) -> Option<Store> {
        self.install.as_ref().and_then(|i| Store::of(&i.dir))
    }

    /// Shows the history of the selected config, or hides it.
    pub fn toggle_config_history(&mut self, cx: &mut Context<Self>) {
        if self.config_history.is_some() {
            self.config_history = None;
        } else if let Some(path) = self.selected_config.clone() {
            self.open_config_history(path);
        }
        cx.notify();
    }

    /// Shows the history of the config at `path`, read anew.
    pub fn open_config_history(&mut self, path: PathBuf) {
        let keep = self
            .config_history
            .as_ref()
            .filter(|v| v.path == path)
            .map(|v| v.since);
        self.config_history = Some(HistoryView {
            path: path.clone(),
            versions: None,
            selected: 0,
            since: keep.unwrap_or(false),
            lines: Rc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
        });
        self.reload_config_history();
    }

    /// Reads the shown history again (after a save, a scan, a restore).
    pub fn reload_config_history(&mut self) {
        let Some(view) = &self.config_history else {
            return;
        };
        let path = view.path.clone();
        let store = self.history_store();
        self.work(move |tx| {
            let versions = load(store, &path);
            let _ = tx.send_blocking(Msg::History(path, versions));
        });
    }

    pub fn take_config_history(&mut self, path: PathBuf, versions: Result<Vec<Loaded>, String>) {
        let Some(view) = &mut self.config_history else {
            return;
        };
        if view.path != path {
            return;
        }
        // The same version stays chosen when the list grows.
        let chosen = match &view.versions {
            Some(Ok(list)) => list.get(view.selected).map(|l| l.version.millis),
            _ => None,
        };
        view.selected = match (&versions, chosen) {
            (Ok(list), Some(millis)) => list
                .iter()
                .position(|l| l.version.millis == millis)
                .unwrap_or(0),
            _ => 0,
        };
        view.versions = Some(versions);
        self.compare_config_version();
    }

    /// The config's text now: as the editor read it, else its newest version.
    fn current_config_text(&self) -> Option<String> {
        let view = self.config_history.as_ref()?;
        match &self.config_doc {
            Some((p, Ok(file))) if *p == view.path => Some(file.text.clone()),
            _ => match &view.versions {
                Some(Ok(list)) => list.first().map(|l| l.text.clone()),
                _ => None,
            },
        }
    }

    /// Works out the comparison of the chosen version.
    pub fn compare_config_version(&mut self) {
        let current = self.current_config_text().unwrap_or_default();
        let Some(view) = &mut self.config_history else {
            return;
        };
        let Some(Ok(list)) = &view.versions else {
            view.lines = Rc::new(Vec::new());
            return;
        };
        let Some(chosen) = list.get(view.selected) else {
            view.lines = Rc::new(Vec::new());
            return;
        };
        let lines = if view.since {
            history::compare(&chosen.text, &current, CONTEXT)
        } else {
            let older = list.get(view.selected + 1).map_or("", |l| l.text.as_str());
            history::compare(older, &chosen.text, CONTEXT)
        };
        view.lines = Rc::new(lines);
        view.scroll = UniformListScrollHandle::new();
    }

    fn choose_config_version(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.config_history {
            view.selected = index;
        }
        self.compare_config_version();
        cx.notify();
    }

    fn set_history_since(&mut self, since: bool, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.config_history {
            view.since = since;
        }
        self.compare_config_version();
        cx.notify();
    }

    /// Puts the chosen version back as the config.
    fn restore_config_version(&mut self, cx: &mut Context<Self>) {
        let Some(view) = &self.config_history else {
            return;
        };
        let Some(Ok(list)) = &view.versions else {
            return;
        };
        let Some(chosen) = list.get(view.selected) else {
            return;
        };
        let (version, path) = (chosen.version.clone(), view.path.clone());
        let Some(store) = self.history_store() else {
            return;
        };
        match store.restore(&version, &path) {
            Ok(()) => {
                let time = crate::files::local_time_seconds(version.time());
                self.notify_info(tr!(
                    format!("The version of {time} is back"),
                    format!("Возвращена версия от {time}")
                ));
                if let Some(view) = &mut self.config_history {
                    // The restored file is the newest version now.
                    view.versions = None;
                    view.since = false;
                }
                self.reread_config();
                self.reload_config_history();
                self.scan_files();
            }
            Err(e) => self.notify_error(tr!(
                format!("The version could not be restored: {e}"),
                format!("Не удалось вернуть версию: {e}")
            )),
        }
        cx.notify();
    }

    /// **Restore** for the page's header while the history is shown: off
    /// when the file is the chosen version, absent until the versions are read.
    pub fn render_restore_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let view = self.config_history.as_ref()?;
        let Some(Ok(list)) = &view.versions else {
            return None;
        };
        let chosen = list.get(view.selected)?;
        let same_as_now = self.current_config_text().as_deref() == Some(chosen.text.as_str());
        Some(
            Button::new("cfg-restore")
                .small()
                .outline()
                .icon(IconName::Undo2)
                .label(tr!("Restore this version", "Вернуть эту версию"))
                .tooltip(if same_as_now {
                    tr!("The file is this version now", "Файл сейчас такой и есть")
                } else {
                    tr!(
                        "Writes it into the file; the file as it is now stays in the history",
                        "Записывает её в файл; текущий файл остаётся в истории"
                    )
                })
                .disabled(same_as_now)
                .on_click(cx.listener(|this, _, _, cx| this.restore_config_version(cx)))
                .into_any_element(),
        )
    }

    /// The History in place of the editor.
    pub fn render_config_history(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let frame = h_flex()
            .flex_1()
            .min_h_0()
            .mx_3()
            .mb_3()
            .rounded(px(8.))
            .overflow_hidden()
            .border_1()
            .border_color(palette.stroke)
            .items_start();
        let Some(view) = &self.config_history else {
            return frame;
        };
        let list = match &view.versions {
            None => {
                return frame.child(note(
                    palette,
                    tr!("Reading the history…", "Читаем историю…"),
                ));
            }
            Some(Err(e)) => {
                return frame.child(note(
                    palette,
                    &tr!(
                        format!("The history could not be read: {e}"),
                        format!("Не удалось прочитать историю: {e}")
                    ),
                ));
            }
            Some(Ok(list)) if list.is_empty() => {
                return frame.child(note(
                    palette,
                    tr!(
                        "No versions yet: one is kept as soon as the file is seen or saved",
                        "Версий пока нет: первая сохранится, как только файл будет прочитан или сохранён"
                    ),
                ));
            }
            Some(Ok(list)) => list,
        };
        let selected = view.selected.min(list.len() - 1);
        let since = view.since;
        let lines = view.lines.clone();
        let scroll = view.scroll.clone();

        let rows: Vec<AnyElement> = list
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let on = i == selected;
                v_flex()
                    .id(("cfg-version", i))
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_0p5()
                    .cursor_pointer()
                    .border_b_1()
                    .border_color(palette.stroke)
                    .when(on, |d| d.bg(palette.tint(palette.accent)))
                    .when(!on, |d| d.hover(|d| d.bg(palette.hover)))
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(if on {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(crate::files::local_time_seconds(l.version.time())),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .text_xs()
                                    .when(l.added > 0, |d| {
                                        d.child(
                                            div()
                                                .text_color(palette.good)
                                                .child(format!("+{}", l.added)),
                                        )
                                    })
                                    .when(l.removed > 0, |d| {
                                        d.child(
                                            div()
                                                .text_color(palette.bad)
                                                .child(format!("−{}", l.removed)),
                                        )
                                    }),
                            ),
                    )
                    .child(div().text_xs().text_color(palette.ink3).child(if i == 0 {
                        tr!(
                            format!("{} · now", l.version.source.label()),
                            format!("{} · сейчас", l.version.source.label())
                        )
                    } else {
                        l.version.source.label().to_owned()
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_config_version(i, cx)))
                    .into_any_element()
            })
            .collect();

        let mode = |id: &'static str, label: &'static str, value: bool, cx: &mut Context<Self>| {
            let b = Button::new(id)
                .small()
                .label(label)
                .selected(since == value);
            let b = if since == value {
                b.outline()
            } else {
                b.ghost()
            };
            b.on_click(cx.listener(move |this, _, _, cx| this.set_history_since(value, cx)))
        };

        let diff: AnyElement = if lines.is_empty() {
            note(
                palette,
                if since {
                    tr!(
                        "Nothing changed since this version",
                        "С этой версии ничего не изменилось"
                    )
                } else {
                    tr!("No changes", "Изменений нет")
                },
            )
            .into_any_element()
        } else {
            let rows = lines.clone();
            div()
                .relative()
                .flex_1()
                .size_full()
                .min_h_0()
                .child(
                    uniform_list(
                        "cfg-diff",
                        rows.len(),
                        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            let palette = Palette::get(cx);
                            range
                                .filter_map(|i| rows.get(i).map(|l| diff_row(l, &palette)))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&scroll)
                    .size_full()
                    .py_1(),
                )
                .child(Scrollbar::vertical(&scroll))
                .into_any_element()
        };

        frame
            .child(
                div()
                    .id("cfg-versions")
                    .w(sc(250.))
                    .flex_none()
                    .h_full()
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(palette.stroke)
                    .children(rows),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        h_flex()
                            .flex_none()
                            .px_2()
                            .py_1p5()
                            .gap_1()
                            .border_b_1()
                            .border_color(palette.stroke)
                            .child(mode(
                                "cfg-diff-version",
                                tr!("Changes in this version", "Изменения в этой версии"),
                                false,
                                cx,
                            ))
                            .child(mode(
                                "cfg-diff-since",
                                tr!("Changes since it", "Изменения после неё"),
                                true,
                                cx,
                            )),
                    )
                    .child(diff),
            )
    }
}

/// A line of text in place of the history's content.
fn note(palette: &Palette, text: &str) -> Div {
    div()
        .flex_1()
        .p_4()
        .text_sm()
        .text_color(palette.ink3)
        .child(text.to_owned())
}

/// A line of the comparison: its numbers in the old and the new text, a
/// sign, the text; added lines green, removed ones red.
fn diff_row(line: &Line, palette: &Palette) -> AnyElement {
    let number = |n: Option<usize>| {
        div()
            .w(sc(38.))
            .flex_none()
            .pr_2()
            .text_right()
            .text_color(palette.ink3)
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    };
    let (old, new, sign, text, bg, ink) = match line {
        Line::Same(o, n, t) => (Some(*o), Some(*n), " ", t.as_str(), None, palette.ink2),
        Line::Removed(o, t) => (
            Some(*o),
            None,
            "−",
            t.as_str(),
            Some(palette.bad.opacity(0.12)),
            palette.ink,
        ),
        Line::Added(n, t) => (
            None,
            Some(*n),
            "+",
            t.as_str(),
            Some(palette.good.opacity(0.14)),
            palette.ink,
        ),
        Line::Gap => {
            return div()
                .w_full()
                .h(sc(22.))
                .flex()
                .items_center()
                .justify_center()
                .bg(palette.mono_bg)
                .text_xs()
                .text_color(palette.ink3)
                .child("⋯")
                .into_any_element();
        }
    };
    h_flex()
        .w_full()
        .h(sc(22.))
        .font_family("Consolas")
        .text_sm()
        .when_some(bg, |d, bg| d.bg(bg))
        .child(number(old))
        .child(number(new))
        .child(
            div()
                .w(sc(16.))
                .flex_none()
                .text_color(if sign == "+" {
                    palette.good
                } else if sign == "−" {
                    palette.bad
                } else {
                    palette.ink3
                })
                .child(sign),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_color(ink)
                .child(text.to_owned()),
        )
        .into_any_element()
}
