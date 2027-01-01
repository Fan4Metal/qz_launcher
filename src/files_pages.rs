//! The Demos page (the game's demos, played with `+demo`) and the Configs
//! page (the `.cfg` files of `baseqz` in an editor, run with `+exec`).

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Editor, Input};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Disableable, Icon, Selectable, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::files::{self, ConfigRole, Entry, Locked};
use crate::matches::Match;
use crate::matches_page::{clock, outcome_color, own_numbers, result};
use crate::servers::strip_colors;
use crate::theme::{Palette, sc};

/// The largest config edited here; a larger one is shown in part.
const EDIT_LIMIT: usize = 1024 * 1024;

/// What the second line of a demo tells of the matches in it: the map, the
/// score, the length and the server of the first one.
fn match_facts(played: &[&Match]) -> String {
    let Some(m) = played.first() else {
        return String::new();
    };
    let score = m.teams.map(|(red, blue)| format!("{red}:{blue}"));
    let more = (played.len() > 1).then(|| {
        let more = crate::i18n::count(
            played.len() as u64 - 1,
            ["match", "matches"],
            ["матч", "матча", "матчей"],
        );
        tr!(format!("and {more} more"), format!("и ещё {more}"))
    });
    let server = strip_colors(&m.server).trim().to_owned();
    [
        Some(m.map.clone()),
        score,
        Some(clock(m.length)),
        more,
        Some(server),
    ]
    .into_iter()
    .flatten()
    .filter(|fact| !fact.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

impl QzApp {
    fn demo_search_text(&self, cx: &App) -> String {
        self.demo_search.read(cx).value().to_lowercase()
    }

    fn shown_demos(&self, cx: &App) -> Vec<Entry> {
        let search = self.demo_search_text(cx);
        let words: Vec<&str> = search.split_whitespace().collect();
        self.demos
            .iter()
            .filter(|d| {
                if words.is_empty() {
                    return true;
                }
                let mut text = d.name.to_lowercase();
                for m in self.matches.demos.matches(&d.name) {
                    text.push(' ');
                    text.push_str(&m.search_text());
                }
                words.iter().all(|w| text.contains(w))
            })
            .cloned()
            .collect()
    }

    pub fn play_demo(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        // `+demo` takes the name under demos/, with the extension (the
        // protocol is in it).
        self.play_demo_file(entry.name.clone(), cx);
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
                    weak.update(cx, |app, _| {
                        app.work(move |tx| {
                            let _ = tx.send_blocking(Msg::Recycled(files::recycle(&path)));
                        });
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
        self.config_doc = None;
        self.config_pending = Some(String::new());
        self.config_dirty = false;
        self.config_editing = false;
        if self.config_history.is_some() {
            self.open_config_history(path.clone());
        }
        self.read_config_text(path);
        cx.notify();
    }

    fn read_config_text(&mut self, path: PathBuf) {
        self.config_reading += 1;
        let reading = self.config_reading;
        self.work(move |tx| {
            let text = files::read_config(&path, EDIT_LIMIT).map_err(|e| e.to_string());
            let _ = tx.send_blocking(Msg::ConfigText(reading, path, text));
        });
    }

    /// Reads the config shown again, as its file may have changed; what it
    /// shows stays until then, and edits are kept.
    pub fn reread_config(&mut self) {
        if !self.config_dirty
            && let Some((path, _)) = &self.config_doc
        {
            self.read_config_text(path.clone());
        }
    }

    /// The text of the selected config, read for the first time or again.
    pub fn take_config_text(&mut self, path: PathBuf, text: Result<files::ConfigText, String>) {
        let again = self.config_doc.is_some();
        // Edited since the reading began.
        if self.config_dirty {
            return;
        }
        if again {
            match &text {
                // Busy for a moment; a file that is gone the scan tells.
                Err(e) => {
                    log::debug!("cannot read {} again: {e}", path.display());
                    return;
                }
                Ok(_)
                    if self
                        .config_doc
                        .as_ref()
                        .is_some_and(|(_, old)| *old == text) =>
                {
                    return;
                }
                Ok(file) => self.config_editing &= file.locked.is_none(),
            }
        }
        self.config_pending = Some(match &text {
            Ok(file) => file.text.clone(),
            Err(_) => String::new(),
        });
        self.config_doc = Some((path, text));
        if again {
            self.compare_config_version();
        }
    }

    /// Another config chosen in the list: an edited one is asked about first.
    fn choose_config(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.config_dirty && self.selected_config.as_ref() != Some(&path) {
            let weak = cx.entity().downgrade();
            let then = weak.clone();
            let name = self.config_name();
            Self::ask_save_config(weak, name, window, cx, move |_, cx| {
                then.update(cx, |app, cx| app.select_config(path.clone(), cx))
                    .ok();
            });
        } else {
            self.select_config(path, cx);
        }
    }

    /// Comments out the lines of the selection in the editor, or back.
    pub fn toggle_config_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config_editor.update(cx, |editor, cx| {
            let text = editor.value().to_string();
            let selection = editor.selected_range();
            let (lines, new) = crate::config_editor::toggle_comment(&text, selection.clone());
            let grown = new.len() as isize - lines.len() as isize;
            editor.set_selected_range(lines.clone(), cx);
            editor.replace(new.clone(), window, cx);
            if selection.is_empty() {
                let caret = (selection.start as isize + grown).max(lines.start as isize) as usize;
                editor.set_selected_range(caret..caret, cx);
            } else {
                editor.set_selected_range(lines.start..lines.start + new.len(), cx);
            }
        });
    }

    /// Whether the config's text is on the screen.
    fn shows_config_text(&self) -> bool {
        self.config_history.is_none() && matches!(&self.config_doc, Some((_, Ok(_))))
    }

    /// Opens the editor's own search (with replacing, while editing), from
    /// anywhere on the page.
    pub fn find_in_config(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = self.shows_config_text();
        if shown {
            self.config_editor
                .update(cx, |editor, cx| editor.open_search(false, cx));
        }
        shown
    }

    /// Leaves editing, the text back as the file has it.
    fn stop_editing_config(&mut self, cx: &mut Context<Self>) {
        if self.config_dirty
            && let Some((_, Ok(file))) = &self.config_doc
        {
            self.config_pending = Some(file.text.clone());
        }
        self.config_dirty = false;
        self.config_editing = false;
        cx.notify();
    }

    /// The file name of the config in the editor.
    pub fn config_name(&self) -> String {
        self.config_doc
            .as_ref()
            .and_then(|(p, _)| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Asks whether to save the edited config `name`, then runs `then`
    /// unless the question is cancelled (Escape or Cancel keep the edits and
    /// stay). It is called from inside the app's own updates, so it must not
    /// read the app: GPUI panics on reading an entity while it is updated.
    pub fn ask_save_config(
        weak: WeakEntity<Self>,
        name: String,
        window: &mut Window,
        cx: &mut App,
        then: impl Fn(&mut Window, &mut App) + 'static,
    ) {
        let then = Rc::new(then);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (save, discard) = (weak.clone(), weak.clone());
            let (then_save, then_discard) = (then.clone(), then.clone());
            alert
                .title(tr!(
                    format!("Save the changes to “{name}”?"),
                    format!("Сохранить изменения в «{name}»?")
                ))
                .description(tr!("Otherwise they are lost.", "Иначе они пропадут."))
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("cfg-ask-cancel")
                                .outline()
                                .label(tr!("Cancel", "Отмена"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("cfg-ask-discard")
                                .outline()
                                .label(tr!("Don't save", "Не сохранять"))
                                .on_click(move |_, window, cx| {
                                    discard
                                        .update(cx, |app, cx| {
                                            app.config_dirty = false;
                                            cx.notify();
                                        })
                                        .ok();
                                    window.close_dialog(cx);
                                    then_discard(window, cx);
                                }),
                        )
                        .child(
                            Button::new("cfg-ask-save")
                                .primary()
                                .label(tr!("Save", "Сохранить"))
                                .on_click(move |_, window, cx| {
                                    let saved = save
                                        .update(cx, |app, cx| app.save_config(cx))
                                        .unwrap_or(false);
                                    window.close_dialog(cx);
                                    if saved {
                                        then_save(window, cx);
                                    }
                                }),
                        ),
                )
        });
    }

    /// Writes the editor's text to the selected config; false if it could
    /// not be written (the error is shown).
    pub fn save_config(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.config_dirty {
            return true;
        }
        let Some((path, Ok(file))) = &self.config_doc else {
            return false;
        };
        let text = self.config_editor.read(cx).value().to_string();
        // The file as it was (if changed outside since the last scan) and
        // as saved, into its history.
        let store = self.history_store();
        if let Some(store) = &store {
            store.snapshot_all([path.as_path()], crate::history::Source::Outside);
        }
        if let Err(e) = files::write_config(path, &text, file) {
            self.notify_error(tr!(
                format!("The config could not be saved: {e}"),
                format!("Не удалось сохранить конфиг: {e}")
            ));
            return false;
        }
        if let Some(store) = &store {
            store.snapshot_all([path.as_path()], crate::history::Source::Saved);
        }
        let path = path.clone();
        if files::config_role(&path.file_name().unwrap_or_default().to_string_lossy())
            == ConfigRole::Written
            && self.install.as_ref().is_some_and(|i| i.running())
        {
            self.notify_info(tr!(
                "Saved, but the game is running: it rewrites this file when it quits",
                "Сохранено, но игра запущена: при выходе она перезапишет этот файл"
            ));
        }
        if let Some((_, Ok(file))) = &mut self.config_doc {
            file.text = text;
        }
        // A reading begun before has the old text.
        self.config_reading += 1;
        self.config_dirty = false;
        self.scan_files();
        cx.notify();
        true
    }

    /// Makes a copy of `entry` and opens it; an edited config is asked about
    /// first, as the copy is made of the file and the editor then shows it.
    fn duplicate_config(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        if self.config_dirty {
            let weak = cx.entity().downgrade();
            let then = weak.clone();
            let name = self.config_name();
            Self::ask_save_config(weak, name, window, cx, move |_, cx| {
                then.update(cx, |app, cx| app.copy_config(&entry, cx)).ok();
            });
        } else {
            self.copy_config(&entry, cx);
        }
    }

    fn copy_config(&mut self, entry: &Entry, cx: &mut Context<Self>) {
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

    pub(crate) fn empty_state(palette: &Palette, icon: IconName, title: &str, text: String) -> Div {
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
                        this.scan_page();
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
                        cx.processor(move |this, range: std::ops::Range<usize>, window, cx| {
                            let palette = Palette::get(cx);
                            let wide = window.viewport_size().width >= sc(1080.);
                            range
                                .filter_map(|i| {
                                    rows.get(i)
                                        .cloned()
                                        .map(|d| this.render_demo_row(i, d, wide, &palette, cx))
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
                let played = self.matches.demos.matches(&entry.name).next();
                let report = played.map(|m| m.guid.clone()).map(|guid| {
                    Button::new("demo-match")
                        .small()
                        .ghost()
                        .icon(IconName::Swords)
                        .label(tr!("Match report", "Отчёт о матче"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_match(guid.clone(), window, cx)
                        }))
                });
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
                .children(report)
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
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.selected_demo.as_ref() == Some(&entry.path);
        let path = entry.path.clone();
        let play = entry.clone();
        let links = &self.matches.demos;
        let played: Vec<&Match> = links.matches(&entry.name).collect();
        h_flex()
            .id(("demo", row))
            .relative()
            .w_full()
            // All the rows of a list are of one height.
            .h(sc(if links.is_empty() { 40. } else { 52. }))
            .px_3()
            .gap_3()
            .rounded(px(7.))
            .cursor_pointer()
            .text_sm()
            .when(selected, |d| d.bg(palette.layer_strong))
            .when(!selected, |d| d.hover(|d| d.bg(palette.hover)))
            .when(selected, |d| {
                d.child(
                    h_flex()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .child(div().w(px(3.)).h(px(18.)).rounded_full().bg(palette.accent)),
                )
            })
            .child(
                Icon::new(IconName::Film)
                    .size(px(16.))
                    .text_color(palette.ink3),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(entry.stem()),
                    )
                    .children(played.first().map(|m| {
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(palette.mode(m.mode))
                                    .child(m.mode.short()),
                            )
                            .child(div().min_w_0().truncate().child(match_facts(&played)))
                    })),
            )
            .children(played.first().map(|m| {
                v_flex()
                    .flex_none()
                    .mr_2()
                    .items_end()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(outcome_color(m, palette))
                            .child(result(m)),
                    )
                    .children(
                        own_numbers(m).map(|n| div().text_xs().text_color(palette.ink3).child(n)),
                    )
            }))
            // A narrow window leaves the room to the name and the match.
            .when(wide || links.is_empty(), |d| {
                d.child(
                    div()
                        .w(sc(56.))
                        .flex_none()
                        .text_xs()
                        .text_color(palette.ink3)
                        .child(entry.extension()),
                )
            })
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        if let Some(text) = self.config_pending.take() {
            self.config_editor
                .update(cx, |editor, cx| editor.set_value(text, window, cx));
        }
        let selected = self
            .selected_config
            .as_ref()
            .and_then(|p| self.configs.iter().find(|c| &c.path == p).cloned());
        let groups = files::ConfigGroups::of(&self.configs);
        let open = self.prefs.game_configs_open;
        let mut rows: Vec<AnyElement> = Vec::new();
        match &groups.autoexec {
            Some(entry) => rows.push(self.config_row(0, entry, true, palette, cx)),
            None if self.install.is_some() => rows.push(Self::create_autoexec_row(palette, cx)),
            None => {}
        }
        if !groups.own.is_empty() {
            rows.push(Self::config_heading(
                tr!(
                    format!("MY CONFIGS · {}", groups.own.len()),
                    format!("МОИ КОНФИГИ · {}", groups.own.len())
                ),
                None,
                palette,
            ));
            for (i, entry) in groups.own.iter().enumerate() {
                rows.push(self.config_row(1 + i, entry, false, palette, cx));
            }
        }
        if !groups.game.is_empty() {
            rows.push(
                div()
                    .id("game-configs")
                    .rounded(px(6.))
                    .cursor_pointer()
                    .hover(|d| d.bg(palette.hover))
                    .child(Self::config_heading(
                        tr!(
                            format!("WRITTEN BY THE GAME · {}", groups.game.len()),
                            format!("ЗАПИСЫВАЕТ ИГРА · {}", groups.game.len())
                        ),
                        Some(open),
                        palette,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.prefs.game_configs_open = !this.prefs.game_configs_open;
                        this.prefs.save();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if open {
                let base = 1 + groups.own.len();
                for (i, entry) in groups.game.iter().enumerate() {
                    rows.push(self.config_row(base + i, entry, false, palette, cx));
                }
            }
        }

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

    /// A config in the list; `pinned` is autoexec.cfg on top.
    fn config_row(
        &self,
        id: usize,
        entry: &Entry,
        pinned: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_selected = self.selected_config.as_ref() == Some(&entry.path);
        let path = entry.path.clone();
        let role = files::config_role(&entry.name);
        let run_by = self.config_startup.get(&entry.name.to_ascii_lowercase());
        let (icon, colour) = match role {
            // Green as the files it runs; a pin read as a button to unpin it.
            ConfigRole::Autoexec => (IconName::FileCode, palette.good),
            _ if run_by.is_some() => (IconName::FileCode, palette.good),
            ConfigRole::Written => (IconName::FileCode, palette.ink3),
            ConfigRole::Mode | ConfigRole::Own => (IconName::FileCode, palette.accent),
        };
        let mut details = format!(
            "{} · {}",
            files::human_size(entry.size),
            files::local_time(entry.modified)
        );
        if let Some(parent) = run_by {
            details = tr!(
                format!("At start, from {parent} · {details}"),
                format!("При запуске, из {parent} · {details}")
            );
        }
        h_flex()
            .id(("config", id))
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
            .child(Icon::new(icon).size(px(16.)).text_color(colour))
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
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.ink3)
                            .truncate()
                            .child(if pinned {
                                tr!(
                                    format!("Runs at start · {details}"),
                                    format!("Выполняется при запуске · {details}")
                                )
                            } else {
                                details
                            }),
                    ),
            )
            .on_click(
                cx.listener(move |this, _, window, cx| {
                    this.choose_config(path.clone(), window, cx)
                }),
            )
            .into_any_element()
    }

    /// The pinned row's place when there is no autoexec.cfg: makes one.
    fn create_autoexec_row(palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .id("create-autoexec")
            .h(sc(46.))
            .px_3()
            .gap_2p5()
            .rounded(px(7.))
            .cursor_pointer()
            .text_color(palette.ink3)
            .hover(|d| d.bg(palette.hover).text_color(palette.ink2))
            .child(Icon::new(IconName::Plus).size(px(16.)))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(tr!("Create autoexec.cfg", "Создать autoexec.cfg")),
                    )
                    .child(div().text_xs().truncate().child(tr!(
                        "The game runs it at start: the place for your settings",
                        "Игра выполняет его при запуске: место для своих настроек"
                    ))),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                let Some(install) = this.install.clone() else {
                    return;
                };
                match files::create_autoexec(&install.base()) {
                    Ok(path) => {
                        this.scan_files();
                        this.choose_config(path, window, cx);
                    }
                    Err(e) => this.notify_error(tr!(
                        format!("autoexec.cfg could not be created: {e}"),
                        format!("Не удалось создать autoexec.cfg: {e}")
                    )),
                }
                cx.notify();
            }))
            .into_any_element()
    }

    /// A heading of the list; `open` adds the arrow of a group that folds.
    fn config_heading(text: String, open: Option<bool>, palette: &Palette) -> AnyElement {
        h_flex()
            .h(sc(30.))
            .px_3()
            .pt_2()
            .gap_1()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.ink3)
            .child(text)
            .when_some(open, |d, open| {
                d.child(div().flex_1()).child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(px(14.)),
                )
            })
            .into_any_element()
    }

    /// Lists the text editors, once per run.
    fn ask_editors(&mut self) {
        if std::mem::replace(&mut self.editors_asked, true) {
            return;
        }
        let tx = self.tx.clone();
        let chosen = self.prefs.editor.clone();
        crate::win::on_shell_thread(move || {
            let _ = tx.send_blocking(Msg::Editors(crate::editor::installed(&chosen)));
        });
    }

    /// Opens the config `file` in the program `exe`, at the caret's line.
    fn open_in_editor(&mut self, exe: &Path, file: &Path, cx: &mut Context<Self>) {
        let line = self.config_editor.read(cx).cursor_position().line + 1;
        if let Err(e) = crate::editor::open(exe, file, line) {
            log::error!("cannot start the editor: {e}");
            self.notify_error(tr!(
                format!("The editor did not start: {e}"),
                format!("Не удалось запустить редактор: {e}")
            ));
            cx.notify();
        }
    }

    /// Makes `exe` the editor of configs and opens `file` in it.
    fn choose_editor(&mut self, exe: PathBuf, file: &Path, cx: &mut Context<Self>) {
        crate::editor::add(&mut self.editors, &exe);
        crate::editor::set_hidden(&mut self.prefs.hidden_editors, &exe, false);
        self.open_in_editor(&exe, file, cx);
        self.prefs.editor = exe;
        self.prefs.save();
        cx.notify();
    }

    /// Takes `exe` off the menu of editors, or puts it back.
    fn hide_editor(&mut self, exe: &Path, hide: bool, cx: &mut Context<Self>) {
        crate::editor::set_hidden(&mut self.prefs.hidden_editors, exe, hide);
        self.prefs.save();
        cx.notify();
    }

    /// "Other program…" of the editors' menu.
    fn pick_editor(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("Choose", "Выбрать").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = paths.await else {
                return;
            };
            let Some(exe) = paths.pop() else { return };
            this.update(cx, |app, cx| {
                // The dialog has no filter by type.
                if exe
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    app.choose_editor(exe, &file, cx);
                } else {
                    app.notify_error(tr!(
                        "Choose a program: an .exe file",
                        "Выберите программу: файл .exe"
                    ));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The button that opens the config in the editor, with the menu of
    /// editors beside it.
    fn render_editor_button(
        &mut self,
        file: PathBuf,
        locked: Option<Locked>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        self.ask_editors();
        let editors = crate::editor::shown(&self.editors, &self.prefs.hidden_editors);
        let current = crate::editor::current(&editors, &self.prefs.editor).cloned();
        // Many editors would take an old code page for UTF-8 and spoil its
        // letters; Notepad does not. The menu still opens it in any.
        let opens = match locked {
            Some(Locked::NotUtf8) => Some(crate::editor::notepad()),
            _ => current.clone(),
        };
        let tooltip = match &opens {
            Some(e) => tr!(
                format!("Open in {}", e.name),
                format!("Открыть в программе «{}»", e.name)
            ),
            None => tr!("Open in an editor", "Открыть в редакторе").to_owned(),
        };
        // All but Notepad, each with whether the menu has it.
        let listed: Vec<_> = self
            .editors
            .iter()
            .filter(|e| crate::editor::can_hide(e))
            .map(|e| {
                let hidden = crate::editor::is_hidden(e, &self.prefs.hidden_editors);
                (e.clone(), !hidden)
            })
            .collect();
        let weak = cx.entity().downgrade();
        let path = file.clone();
        h_flex()
            .flex_none()
            .child(
                Button::new("cfg-editor")
                    .ghost()
                    .small()
                    .icon(IconName::ExternalLink)
                    .tooltip(tooltip)
                    .disabled(opens.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(editor) = &opens {
                            this.open_in_editor(&editor.exe, &path, cx);
                        }
                    })),
            )
            .child(
                Button::new("cfg-editors")
                    .ghost()
                    .small()
                    .w(sc(18.))
                    .icon(IconName::ChevronDown)
                    .tooltip(tr!("Open with…", "Открыть с помощью…"))
                    .disabled(editors.is_empty())
                    .dropdown_menu(move |mut menu, window, cx| {
                        for editor in &editors {
                            let (weak, file, exe) =
                                (weak.clone(), file.clone(), editor.exe.clone());
                            menu = menu.item(
                                PopupMenuItem::new(editor.name.clone())
                                    .checked(current.as_ref() == Some(editor))
                                    .on_click(move |_, _, cx| {
                                        weak.update(cx, |app, cx| {
                                            app.choose_editor(exe.clone(), &file, cx)
                                        })
                                        .ok();
                                    }),
                            );
                        }
                        let (app, file) = (weak.clone(), file.clone());
                        menu = menu.separator().item(
                            PopupMenuItem::new(tr!("Other program…", "Другая программа…"))
                                .on_click(move |_, _, cx| {
                                    app.update(cx, |app, cx| app.pick_editor(file.clone(), cx))
                                        .ok();
                                }),
                        );
                        if listed.is_empty() {
                            return menu;
                        }
                        let (weak, listed) = (weak.clone(), listed.clone());
                        menu.submenu(
                            tr!("Show in the list", "Показывать в списке"),
                            window,
                            cx,
                            move |mut menu, _, _| {
                                for (editor, shown) in &listed {
                                    let (weak, exe, shown) =
                                        (weak.clone(), editor.exe.clone(), *shown);
                                    menu = menu.item(
                                        PopupMenuItem::new(editor.name.clone())
                                            .checked(shown)
                                            .on_click(move |_, _, cx| {
                                                weak.update(cx, |app, cx| {
                                                    app.hide_editor(&exe, shown, cx)
                                                })
                                                .ok();
                                            }),
                                    );
                                }
                                menu
                            },
                        )
                    }),
            )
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
                    "It opens here; Edit lets you change it, with the game's commands and variables suggested and explained",
                    "Он откроется здесь; «Изменить» позволит его править, с подсказками и описаниями команд и переменных игры"
                )
                .into(),
            ));
        };
        let role = files::config_role(&entry.name);
        let run_by = self
            .config_startup
            .get(&entry.name.to_ascii_lowercase())
            .cloned();
        let role_text: Option<(String, Hsla)> = match (role, run_by) {
            (ConfigRole::Written, _) => Some((
                tr!(
                    "The game writes this file on exit: edits made while it runs are lost",
                    "Игра перезаписывает этот файл при выходе: правки во время игры пропадут"
                )
                .into(),
                palette.warn,
            )),
            (ConfigRole::Autoexec, _) => Some((
                tr!(
                    "The game runs this file at start",
                    "Игра выполняет этот файл при запуске"
                )
                .into(),
                palette.good,
            )),
            (_, Some(parent)) => Some((
                tr!(
                    format!("The game runs this file at start: {parent} runs it with exec"),
                    format!(
                        "Игра выполняет этот файл при запуске: его вызывает {parent} через exec"
                    )
                ),
                palette.good,
            )),
            (ConfigRole::Mode, None) => Some((
                tr!(
                    "Run when a server starts its game mode",
                    "Выполняется, когда сервер запускает свой режим"
                )
                .into(),
                palette.ink3,
            )),
            (ConfigRole::Own, None) => None,
        };
        let doc = self
            .config_doc
            .as_ref()
            .filter(|(p, _)| *p == entry.path)
            .map(|(_, d)| d.clone());
        let locked = match &doc {
            Some(Ok(file)) => file.locked,
            _ => None,
        };
        let lock_text = locked.map(|l| match l {
            Locked::TooLarge => tr!(
                "Larger than 1 MB: only its start is shown here; edit it in another program",
                "Больше 1 МБ: здесь показано только начало; правьте его в другой программе"
            ),
            Locked::NotUtf8 => tr!(
                "Not in UTF-8: shown here, but edited in Notepad so that its letters stay as they are",
                "Не в UTF-8: здесь только показан, а правится в Блокноте, чтобы буквы не изменились"
            ),
        });
        let dirty = self.config_dirty;
        let editing = self.config_editing && locked.is_none();
        let history = self.config_history.is_some();
        let restore = self.render_restore_button(cx);
        let can_edit = matches!(&doc, Some(Ok(_))) && locked.is_none();
        let separator_color = palette.ink3.opacity(0.35);
        let separator = move || {
            div()
                .flex_none()
                .w(px(1.))
                .h(sc(18.))
                .mx(px(4.))
                .bg(separator_color)
        };
        let editor = self.render_editor_button(entry.path.clone(), locked, cx);
        let show = entry.path.clone();
        let duplicate = entry.clone();
        let exec = entry.stem();

        let body: AnyElement = match doc {
            _ if history => self.render_config_history(palette, cx).into_any_element(),
            None => div().flex_1().into_any_element(),
            Some(Err(e)) => div()
                .flex_1()
                .p_4()
                .text_sm()
                .text_color(palette.bad)
                .child(tr!(
                    format!("The file could not be read: {e}"),
                    format!("Не удалось прочитать файл: {e}")
                ))
                .into_any_element(),
            Some(Ok(_)) => div()
                .flex_1()
                .min_h_0()
                .mx_3()
                .mb_3()
                .rounded(px(8.))
                .overflow_hidden()
                .border_1()
                .border_color(palette.stroke)
                .child(
                    Editor::new(&self.config_editor)
                        .bordered(false)
                        // The help and the completion are laid out beside the
                        // text: a gap before them narrows it, and long lines
                        // wrap anew while they are shown.
                        .gap_0()
                        .size_full()
                        .readonly(!editing),
                )
                .into_any_element(),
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
                                    h_flex()
                                        .gap_2()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(18.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .truncate()
                                                .child(entry.name.clone()),
                                        )
                                        .when(dirty, |d| {
                                            d.child(
                                                div()
                                                    .flex_none()
                                                    .size(px(8.))
                                                    .rounded_full()
                                                    .bg(palette.accent),
                                            )
                                        }),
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
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.duplicate_config(duplicate.clone(), window, cx)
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
                                .child(editor)
                                // Three groups apart: the file, its history,
                                // editing and starting.
                                .child(separator())
                                .when(!editing, |d| {
                                    d.child(
                                        Button::new("cfg-history")
                                            .small()
                                            .icon(IconName::Clock)
                                            .label(tr!("History", "История"))
                                            .tooltip(tr!(
                                                "The versions of this file: what changed, and putting one back",
                                                "Версии этого файла: что менялось, и возврат прежней"
                                            ))
                                            .selected(history)
                                            .when(history, |b| b.outline())
                                            .when(!history, |b| b.ghost())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.toggle_config_history(cx)
                                            })),
                                    )
                                    .children(restore)
                                    .when(!history, |d| d.child(separator()))
                                })
                                .when(!editing && !history, |d| {
                                    d.child(
                                        Button::new("cfg-edit")
                                            .outline()
                                            .small()
                                            .icon(IconName::Pencil)
                                            .label(tr!("Edit", "Изменить"))
                                            .disabled(!can_edit)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.config_editing = true;
                                                this.config_editor
                                                    .update(cx, |e, cx| e.focus(window, cx));
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(editing, |d| {
                                    d.child(
                                        Button::new("cfg-cancel")
                                            .ghost()
                                            .small()
                                            .label(tr!("Cancel", "Отмена"))
                                            .tooltip(tr!(
                                                "Drops the changes and stops editing",
                                                "Отменяет правки и выходит из правки"
                                            ))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.stop_editing_config(cx);
                                            })),
                                    )
                                    .child(
                                        Button::new("cfg-save")
                                            .outline()
                                            .small()
                                            .icon(IconName::Save)
                                            .label(tr!("Save", "Сохранить"))
                                            .tooltip(tr!(
                                                "Saves and stops editing (Ctrl+S saves and goes on)",
                                                "Сохраняет и выходит из правки (Ctrl+S сохраняет, не выходя)"
                                            ))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if this.save_config(cx) {
                                                    this.config_editing = false;
                                                    cx.notify();
                                                }
                                            })),
                                    )
                                })
                                // Not over the history: there the versions
                                // are looked at, and the title needs the room.
                                .when(!history, |d| {
                                    d.child(
                                    Button::new("cfg-exec")
                                        .primary()
                                        .small()
                                        .icon(IconName::Play)
                                        .label(tr!(
                                            "Launch with this config",
                                            "Запустить с этим конфигом"
                                        ))
                                        .tooltip(if dirty {
                                            tr!(
                                                format!(
                                                    "Saves it and starts the game with +exec {exec}"
                                                ),
                                                format!(
                                                    "Сохраняет его и запускает игру с +exec {exec}"
                                                )
                                            )
                                        } else {
                                            tr!(
                                                format!("Starts the game with +exec {exec}"),
                                                format!("Запускает игру с +exec {exec}")
                                            )
                                        })
                                        .on_click(cx.listener({
                                            let exec = exec.clone();
                                            move |this, _, _, cx| {
                                                if this.save_config(cx) {
                                                    this.play_config_file(exec.clone(), cx)
                                                }
                                            }
                                        })),
                                    )
                                }),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .when_some(role_text, |d, (text, color)| {
                                    d.text_color(color).child(text)
                                }),
                        )
                        .when(self.shows_config_text(), |d| {
                            d.child(
                                Button::new("cfg-find")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::Search)
                                    .label(tr!("Find", "Найти"))
                                    .tooltip(tr!(
                                        "Find in the text of this config (Ctrl+F)",
                                        "Поиск по тексту этого конфига (Ctrl+F)"
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.find_in_config(cx);
                                    })),
                            )
                            .child(
                                Button::new("cfg-commands")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::BookOpen)
                                    .label(tr!("Game commands", "Команды игры"))
                                    .tooltip(tr!(
                                        "Find a command or a variable of the game and add it here (Ctrl+Shift+F)",
                                        "Найти команду или переменную игры и добавить её сюда (Ctrl+Shift+F)"
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_command_finder(window, cx);
                                    })),
                            )
                        }),
                )
                .when_some(lock_text, |d, text| {
                    d.child(div().text_xs().text_color(palette.warn).child(text))
                }),
        )
        .child(body)
    }
}
