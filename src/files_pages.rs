//! The Demos page (the game's demos, played with `+demo`) and the Configs
//! page (the `.cfg` files of `baseqz` with a preview, run with `+exec`).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::files::{self, ConfigRole, Entry};
use crate::theme::{Palette, sc};

/// The most of a config read for the preview.
const PREVIEW_LIMIT: usize = 512 * 1024;

impl QzApp {
    fn demo_search_text(&self, cx: &App) -> String {
        self.demo_search.read(cx).value().to_lowercase()
    }

    fn shown_demos(&self, cx: &App) -> Vec<Entry> {
        let search = self.demo_search_text(cx);
        self.demos
            .iter()
            .filter(|d| {
                search
                    .split_whitespace()
                    .all(|w| d.name.to_lowercase().contains(w))
            })
            .cloned()
            .collect()
    }

    pub fn play_demo(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        // `+demo` takes the name under demos/, with the extension (the
        // protocol is in it).
        self.play(vec!["+demo".into(), entry.name.clone()], cx);
    }

    fn ask_delete(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let name = entry.name.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            let entry = entry.clone();
            alert
                .title(tr!(
                    format!("Delete “{name}”?"),
                    format!("Удалить «{name}»?")
                ))
                .description(tr!(
                    "The file goes to the Recycle Bin.",
                    "Файл будет перемещён в корзину."
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Delete", "Удалить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(gpui_kit::component::button::ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    let path = entry.path.clone();
                    weak.update(cx, |app, cx| {
                        if let Err(e) = files::recycle(&path) {
                            app.notify_error(tr!(
                                format!("The file could not be deleted: {e}"),
                                format!("Не удалось удалить файл: {e}")
                            ));
                        }
                        app.scan_files();
                        cx.notify();
                    })
                    .ok();
                    true
                })
        });
    }

    pub fn select_config(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.selected_config.as_ref() == Some(&path) {
            return;
        }
        self.selected_config = Some(path.clone());
        self.config_text = None;
        self.config_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.work(move |tx| {
            let text = files::read_text(&path, PREVIEW_LIMIT).unwrap_or_else(|e| format!("// {e}"));
            let _ = tx.send_blocking(Msg::ConfigText(path, text));
        });
        cx.notify();
    }

    fn duplicate_config(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        let target = files::copy_name(entry);
        match std::fs::copy(&entry.path, &target) {
            Ok(_) => {
                self.selected_config = None;
                self.scan_files();
                self.select_config(target, cx);
            }
            Err(e) => self.notify_error(e.to_string()),
        }
        cx.notify();
    }

    // Rendering.

    fn empty_state(palette: &Palette, icon: IconName, title: &str, text: String) -> Div {
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .child(
                Icon::new(icon)
                    .size(px(40.))
                    .text_color(palette.ink3.opacity(0.6)),
            )
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.ink2)
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .max_w(sc(480.))
                    .text_sm()
                    .text_center()
                    .text_color(palette.ink3)
                    .child(text),
            )
    }

    pub fn render_demos(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let shown = Arc::new(self.shown_demos(cx));
        let demos_dir = self.install.as_ref().map(|i| i.demos_dir());
        let selected = self
            .selected_demo
            .as_ref()
            .and_then(|p| shown.iter().find(|d| &d.path == p).cloned());
        let total_size: u64 = self.demos.iter().map(|d| d.size).sum();

        let toolbar = h_flex()
            .p_3()
            .gap_2()
            .child(
                div().flex_1().max_w(sc(360.)).child(
                    Input::new(&self.demo_search)
                        .small()
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(px(14.))
                                .text_color(palette.ink3),
                        )
                        .cleanable(true),
                ),
            )
            .child(div().flex_1())
            .when_some(demos_dir.clone(), |d, dir| {
                d.child(
                    Button::new("open-demos")
                        .small()
                        .ghost()
                        .icon(IconName::FolderOpen)
                        .label(tr!("Folder", "Папка"))
                        .tooltip(dir.display().to_string())
                        .on_click(move |_, _, _| {
                            let _ = std::fs::create_dir_all(&dir);
                            crate::win::shell_open(&dir);
                        }),
                )
            })
            .child(
                Button::new("refresh-demos")
                    .small()
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .tooltip(tr!("Refresh (F5)", "Обновить (F5)"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.scan_files();
                        cx.notify();
                    })),
            );

        let list: AnyElement = if self.install.is_none() {
            Self::empty_state(
                palette,
                IconName::Clapperboard,
                tr!("The game's folder is not chosen", "Папка игры не выбрана"),
                tr!(
                    "Choose it in the card under the pages",
                    "Выберите её в карточке под страницами"
                )
                .into(),
            )
            .into_any_element()
        } else if shown.is_empty() {
            Self::empty_state(
                palette,
                IconName::Clapperboard,
                if self.demos.is_empty() {
                    tr!("No demos yet", "Демок пока нет")
                } else {
                    tr!("No demos match", "Подходящих демок нет")
                },
                tr!(
                    "Demos recorded in the game (record, or cl_autoRecordDemo) appear here",
                    "Здесь появятся демки, записанные в игре (record или cl_autoRecordDemo)"
                )
                .into(),
            )
            .into_any_element()
        } else {
            let rows = shown.clone();
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "demos",
                        rows.len(),
                        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                            let palette = Palette::get(cx);
                            range
                                .filter_map(|i| {
                                    rows.get(i)
                                        .cloned()
                                        .map(|d| this.render_demo_row(i, d, &palette, cx))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.demo_scroll)
                    .size_full()
                    .px_1p5(),
                )
                .child(Scrollbar::vertical(&self.demo_scroll))
                .into_any_element()
        };

        let footer = h_flex()
            .h(sc(44.))
            .px_3()
            .gap_2()
            .border_t_1()
            .border_color(palette.stroke)
            .child(div().flex_1().text_xs().text_color(palette.ink3).child(tr!(
                format!(
                    "{} demos · {}",
                    self.demos.len(),
                    files::human_size(total_size)
                ),
                format!(
                    "{} {} · {}",
                    self.demos.len(),
                    crate::i18n::ru_plural(self.demos.len() as u64, "демка", "демки", "демок"),
                    files::human_size(total_size)
                )
            )))
            .when_some(selected, |d, entry| {
                let play = entry.clone();
                let show = entry.path.clone();
                let delete = entry.clone();
                d.child(
                    Button::new("demo-delete")
                        .small()
                        .ghost()
                        .icon(IconName::Trash)
                        .tooltip(tr!("Delete…", "Удалить…"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_delete(delete.clone(), window, cx)
                        })),
                )
                .child(
                    Button::new("demo-show")
                        .small()
                        .ghost()
                        .icon(IconName::Folder)
                        .tooltip(tr!("Show in Explorer", "Показать в Проводнике"))
                        .on_click(move |_, _, _| crate::win::show_in_folder(&show)),
                )
                .child(
                    Button::new("demo-play")
                        .small()
                        .primary()
                        .icon(IconName::Play)
                        .label(tr!("Watch", "Смотреть"))
                        .on_click(cx.listener(move |this, _, _, cx| this.play_demo(&play, cx))),
                )
            });

        v_flex()
            .size_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(toolbar)
            .child(list)
            .child(footer)
    }

    fn render_demo_row(
        &mut self,
        row: usize,
        entry: Entry,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_demo.as_ref() == Some(&entry.path);
        let path = entry.path.clone();
        let play = entry.clone();
        h_flex()
            .id(("demo", row))
            .relative()
            .w_full()
            .h(sc(40.))
            .px_3()
            .gap_3()
            .rounded(px(7.))
            .cursor_pointer()
            .text_sm()
            .when(selected, |d| d.bg(palette.layer_strong))
            .when(!selected, |d| d.hover(|d| d.bg(palette.hover)))
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(11.))
                        .w(px(3.))
                        .h(px(18.))
                        .rounded_full()
                        .bg(palette.accent),
                )
            })
            .child(
                Icon::new(IconName::Film)
                    .size(px(16.))
                    .text_color(palette.ink3),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(entry.stem()),
            )
            .child(
                div()
                    .w(sc(56.))
                    .flex_none()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(entry.extension()),
            )
            .child(
                div()
                    .w(sc(130.))
                    .flex_none()
                    .text_color(palette.ink2)
                    .child(files::local_time(entry.modified)),
            )
            .child(
                div()
                    .w(sc(80.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .text_color(palette.ink3)
                    .child(files::human_size(entry.size)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    this.play_demo(&play, cx);
                } else {
                    this.selected_demo = Some(path.clone());
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    pub fn render_configs(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let selected = self
            .selected_config
            .as_ref()
            .and_then(|p| self.configs.iter().find(|c| &c.path == p).cloned());
        let rows: Vec<AnyElement> = self
            .configs
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let is_selected = self.selected_config.as_ref() == Some(&entry.path);
                let path = entry.path.clone();
                let role = files::config_role(&entry.name);
                h_flex()
                    .id(("config", i))
                    .relative()
                    .h(sc(46.))
                    .px_3()
                    .gap_2p5()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .when(is_selected, |d| d.bg(palette.layer_strong))
                    .when(!is_selected, |d| d.hover(|d| d.bg(palette.hover)))
                    .when(is_selected, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .top(px(14.))
                                .w(px(3.))
                                .h(px(18.))
                                .rounded_full()
                                .bg(palette.accent),
                        )
                    })
                    .child(Icon::new(IconName::FileCode).size(px(16.)).text_color(
                        if role == ConfigRole::Own {
                            palette.accent
                        } else {
                            palette.ink3
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .truncate()
                                    .child(entry.name.clone()),
                            )
                            .child(div().text_xs().text_color(palette.ink3).child(format!(
                                "{} · {}",
                                files::human_size(entry.size),
                                files::local_time(entry.modified)
                            ))),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_config(path.clone(), cx)),
                    )
                    .into_any_element()
            })
            .collect();

        let list = v_flex()
            .w(sc(290.))
            .flex_none()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(
                h_flex()
                    .p_3()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink2)
                            .child(tr!(
                                format!("CONFIGS · {}", self.configs.len()),
                                format!("КОНФИГИ · {}", self.configs.len())
                            )),
                    )
                    .child(
                        Button::new("refresh-configs")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .tooltip(tr!("Refresh (F5)", "Обновить (F5)"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.scan_files();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("config-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_1p5()
                    .pb_1p5()
                    .child(v_flex().gap_0p5().children(rows))
                    .when(self.configs.is_empty(), |d| {
                        d.child(div().p_3().text_sm().text_color(palette.ink3).child(
                            if self.install.is_none() {
                                tr!("The game's folder is not chosen", "Папка игры не выбрана")
                            } else {
                                tr!("No configs in baseqz", "В baseqz нет конфигов")
                            },
                        ))
                    }),
            );

        h_flex()
            .size_full()
            .gap_3()
            .child(list)
            .child(self.render_config_preview(selected, palette, cx))
    }

    fn render_config_preview(
        &mut self,
        entry: Option<Entry>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let card = v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke);
        let Some(entry) = entry else {
            return card.child(Self::empty_state(
                palette,
                IconName::FileCog,
                tr!("Choose a config", "Выберите конфиг"),
                tr!(
                    "Its text is shown here; it opens in Notepad for editing",
                    "Здесь будет его текст; для правки он открывается в Блокноте"
                )
                .into(),
            ));
        };
        let role = files::config_role(&entry.name);
        let role_text: Option<(&str, Hsla)> = match role {
            ConfigRole::Written => Some((
                tr!(
                    "The game writes this file on exit: edits made while it runs are lost",
                    "Игра перезаписывает этот файл при выходе: правки во время игры пропадут"
                ),
                palette.warn,
            )),
            ConfigRole::Autoexec => Some((
                tr!(
                    "The game runs this file at start",
                    "Игра выполняет этот файл при запуске"
                ),
                palette.good,
            )),
            ConfigRole::Mode => Some((
                tr!(
                    "Run when a server starts its game mode",
                    "Выполняется, когда сервер запускает свой режим"
                ),
                palette.ink3,
            )),
            ConfigRole::Own => None,
        };
        let lines = self
            .config_text
            .as_ref()
            .filter(|(p, _)| *p == entry.path)
            .map(|(_, l)| l.clone());
        let edit = entry.path.clone();
        let show = entry.path.clone();
        let duplicate = entry.clone();
        let exec = entry.stem();

        let preview: AnyElement = match lines {
            None => div().flex_1().into_any_element(),
            Some(lines) => {
                let count = lines.len();
                let width = count.to_string().len().max(2);
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx_3()
                    .mb_3()
                    .rounded(px(8.))
                    .bg(palette.mono_bg)
                    .child(
                        uniform_list(
                            "config-lines",
                            count,
                            cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                                let palette = Palette::get(cx);
                                range
                                    .map(|i| config_line(i, &lines[i], width, &palette))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.config_scroll)
                        .size_full()
                        .py_2(),
                    )
                    .child(Scrollbar::vertical(&self.config_scroll))
                    .into_any_element()
            }
        };

        card.child(
            v_flex()
                .p_4()
                .gap_2()
                .child(
                    h_flex()
                        .justify_between()
                        .gap_3()
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(entry.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(palette.ink3)
                                        .truncate()
                                        .child(entry.path.display().to_string()),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_none()
                                .gap_1()
                                .child(
                                    Button::new("cfg-duplicate")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Copy)
                                        .tooltip(tr!("Make a copy", "Сделать копию"))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.duplicate_config(&duplicate, cx)
                                        })),
                                )
                                .child(
                                    Button::new("cfg-show")
                                        .ghost()
                                        .small()
                                        .icon(IconName::Folder)
                                        .tooltip(tr!("Show in Explorer", "Показать в Проводнике"))
                                        .on_click(move |_, _, _| crate::win::show_in_folder(&show)),
                                )
                                .child(
                                    Button::new("cfg-edit")
                                        .outline()
                                        .small()
                                        .icon(IconName::Pencil)
                                        .label(tr!("Edit", "Изменить"))
                                        .on_click(move |_, _, _| {
                                            crate::win::open_in_notepad(&edit);
                                        }),
                                )
                                .child(
                                    Button::new("cfg-exec")
                                        .primary()
                                        .small()
                                        .icon(IconName::Play)
                                        .label(tr!("Play with it", "Играть с ним"))
                                        .tooltip(tr!(
                                            format!("Starts the game with +exec {exec}"),
                                            format!("Запускает игру с +exec {exec}")
                                        ))
                                        .on_click(cx.listener({
                                            let exec = exec.clone();
                                            move |this, _, _, cx| {
                                                this.play(vec!["+exec".into(), exec.clone()], cx)
                                            }
                                        })),
                                ),
                        ),
                )
                .when_some(role_text, |d, (text, color)| {
                    d.child(div().text_xs().text_color(color).child(text))
                }),
        )
        .child(preview)
    }
}

/// A line of a config, coloured: comments dim, the command, quoted text.
fn config_line(index: usize, line: &str, width: usize, palette: &Palette) -> AnyElement {
    let number = format!("{:>width$}", index + 1);
    let trimmed = line.trim_start();
    let comment = trimmed.starts_with("//");
    let mut highlights = Vec::new();
    if comment {
        highlights.push((
            0..line.len(),
            HighlightStyle {
                color: Some(palette.ink3),
                ..Default::default()
            },
        ));
    } else {
        // The first word (the command), then quoted strings, then a trailing comment.
        let start = line.len() - trimmed.len();
        let word_end = trimmed
            .find(char::is_whitespace)
            .map(|e| start + e)
            .unwrap_or(line.len());
        if word_end > start {
            highlights.push((
                start..word_end,
                HighlightStyle {
                    color: Some(palette.accent),
                    ..Default::default()
                },
            ));
        }
        let mut in_quote: Option<usize> = None;
        let mut comment_at = None;
        let bytes = line.as_bytes();
        let mut i = word_end;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => match in_quote.take() {
                    Some(open) => highlights.push((
                        open..i + 1,
                        HighlightStyle {
                            color: Some(palette.good),
                            ..Default::default()
                        },
                    )),
                    None => in_quote = Some(i),
                },
                b'/' if in_quote.is_none() && bytes.get(i + 1) == Some(&b'/') => {
                    comment_at = Some(i);
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        if let Some(at) = comment_at {
            highlights.push((
                at..line.len(),
                HighlightStyle {
                    color: Some(palette.ink3),
                    ..Default::default()
                },
            ));
        }
    }
    h_flex()
        .h(px(20.))
        .px_3()
        .gap_3()
        .font_family("Consolas")
        .text_size(px(13.))
        .child(
            div()
                .flex_none()
                .text_color(palette.ink3.opacity(0.7))
                .child(number),
        )
        .child(
            div()
                .min_w_0()
                .whitespace_nowrap()
                .text_color(palette.ink)
                .child(StyledText::new(line.to_owned()).with_highlights(highlights)),
        )
        .into_any_element()
}
