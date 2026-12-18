//! The Settings dialog: the interface (language, font size, theme), the
//! game (its folder and an extra command line) and the launcher's updates,
//! each change applied and saved at once.

use gpui_kit::assets::IconName;
use gpui_kit::component::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::i18n::LangChoice;
use crate::self_update::{self, Status};
use crate::theme::{self, Palette, ThemePref, sc};

pub struct SettingsView {
    app: WeakEntity<QzApp>,
    args: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        app: WeakEntity<QzApp>,
        args: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("+set r_mode -1")
                .default_value(args)
        });
        let weak = app.clone();
        let subscription = cx.subscribe(&args, move |_, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                weak.update(cx, |app, _| app.set_game_args(value)).ok();
            }
        });
        // Redrawn as the app changes (an update check answering).
        let observe = app
            .upgrade()
            .map(|app| cx.observe(&app, |_, _, cx| cx.notify()));
        Self {
            app,
            args,
            _subscriptions: std::iter::once(subscription).chain(observe).collect(),
        }
    }
}

/// One option of a segmented control.
struct Segment {
    id: SharedString,
    label: String,
    icon: Option<IconName>,
    on: bool,
}

/// A segmented control: the options side by side in one sunken track, the
/// chosen one raised in the accent. `pick(index)` is called on a click.
fn segmented(
    palette: &Palette,
    segments: Vec<Segment>,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pick = std::rc::Rc::new(pick);
    h_flex()
        .flex_none()
        .p(px(3.))
        .gap(px(2.))
        .rounded(px(8.))
        .bg(palette.mono_bg)
        .border_1()
        .border_color(palette.stroke)
        .children(segments.into_iter().enumerate().map(|(i, s)| {
            let pick = pick.clone();
            h_flex()
                .id(s.id)
                .h(sc(26.))
                .px(sc(10.))
                .gap_1p5()
                .justify_center()
                .rounded(px(6.))
                .text_sm()
                .cursor_pointer()
                .when(s.on, |d| {
                    d.bg(palette.accent)
                        .text_color(gpui_kit::white())
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!s.on, |d| {
                    d.text_color(palette.ink2)
                        .hover(|d| d.bg(palette.hover).text_color(palette.ink))
                })
                .children(s.icon.map(|icon| Icon::new(icon).size(sc(14.))))
                .child(s.label)
                .on_click(move |_, window, cx| pick(i, window, cx))
        }))
}

/// A group's heading, in small capitals as the card's "PLAYERS".
fn heading(palette: &Palette, text: &str) -> impl IntoElement {
    div()
        .pt_2()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(palette.ink3)
        .child(text.to_uppercase())
}

/// A setting: its name and a note on the left, the control on the right.
fn row(palette: &Palette, caption: &str, note: Option<String>, control: impl IntoElement) -> Div {
    h_flex()
        .w_full()
        .py_3()
        .gap_4()
        .items_start()
        .border_t_1()
        .border_color(palette.stroke)
        .child(
            v_flex()
                .w(sc(150.))
                .flex_none()
                .gap_0p5()
                .pt(px(4.))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.ink)
                        .child(caption.to_owned()),
                )
                .children(note.map(|n| div().text_xs().text_color(palette.ink3).child(n))),
        )
        .child(div().flex_1().min_w_0().flex().child(control))
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let Some(app) = self.app.upgrade() else {
            return div();
        };
        let state = app.read(cx);
        let (lang, theme_pref) = (state.prefs.lang(), state.prefs.theme());
        let folder = state.install.as_ref().map(|i| i.dir.display().to_string());
        let font = theme::font_size();
        let check_updates = state.prefs.check_updates;
        let status = state.launcher.status.clone();
        let can_install = state.launcher.can_install();
        let downloading = state.launcher.progress();

        let languages = segmented(
            &palette,
            LangChoice::ALL
                .iter()
                .map(|&choice| Segment {
                    id: SharedString::from(format!("lang-{}", choice.name())),
                    label: choice.label(),
                    icon: None,
                    on: choice == lang,
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, _, cx| {
                    app.update(cx, |app, cx| app.set_language(LangChoice::ALL[i], cx))
                        .ok();
                }
            },
        );

        let sizes = segmented(
            &palette,
            theme::FONT_SIZES
                .iter()
                .map(|&size| Segment {
                    id: SharedString::from(format!("font-{size}")),
                    label: size.to_string(),
                    icon: None,
                    on: size == font,
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, window, cx| {
                    app.update(cx, |app, cx| {
                        app.set_font_size(theme::FONT_SIZES[i], window, cx)
                    })
                    .ok();
                }
            },
        );

        const THEMES: [ThemePref; 3] = [ThemePref::System, ThemePref::Light, ThemePref::Dark];
        let themes = segmented(
            &palette,
            THEMES
                .iter()
                .map(|&pref| {
                    let (label, icon) = match pref {
                        ThemePref::System => (tr!("Windows", "Как в Windows"), IconName::Monitor),
                        ThemePref::Light => (tr!("Light", "Светлая"), IconName::Sun),
                        ThemePref::Dark => (tr!("Dark", "Тёмная"), IconName::Moon),
                    };
                    Segment {
                        id: SharedString::from(format!("theme-{}", pref.name())),
                        label: label.to_owned(),
                        icon: Some(icon),
                        on: pref == theme_pref,
                    }
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, window, cx| {
                    app.update(cx, |app, cx| app.set_theme(THEMES[i], window, cx))
                        .ok();
                }
            },
        );

        let folder_control = {
            let app = self.app.clone();
            h_flex()
                .w_full()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(if folder.is_some() {
                            palette.ink2
                        } else {
                            palette.ink3
                        })
                        .child(
                            folder
                                .clone()
                                .unwrap_or_else(|| tr!("Not found", "Не найдена").to_owned()),
                        ),
                )
                .child(
                    Button::new("settings-folder")
                        .small()
                        .outline()
                        .icon(IconName::FolderOpen)
                        .label(tr!("Change…", "Изменить…"))
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| app.choose_game_dir(cx)).ok();
                        }),
                )
        };

        let status_text = match &status {
            Status::Unknown => None,
            Status::Checking => Some((tr!("Checking…", "Проверяем…").to_owned(), palette.ink3)),
            Status::UpToDate => Some((
                tr!("This is the latest version", "Это последняя версия").to_owned(),
                palette.good,
            )),
            Status::Newer(release) => Some((
                tr!(
                    format!(
                        "Version {} is available",
                        self_update::version_of(&release.tag)
                    ),
                    format!("Доступна версия {}", self_update::version_of(&release.tag))
                ),
                palette.accent,
            )),
            Status::Failed(e) => Some((
                tr!(
                    format!("The check failed: {e}"),
                    format!("Проверка не удалась: {e}")
                ),
                palette.ink3,
            )),
        };
        let updates_control = {
            let app = self.app.clone();
            let check = self.app.clone();
            let install = self.app.clone();
            let release_page = match &status {
                Status::Newer(release) => Some(self_update::release_url(&release.tag)),
                _ => None,
            };
            v_flex()
                .w_full()
                .gap_2()
                .child(
                    Switch::new("check-updates")
                        .checked(check_updates)
                        .label(tr!(
                            "Check at start, once a day",
                            "Проверять при запуске, раз в сутки"
                        ))
                        .on_click(move |on, _, cx| {
                            app.update(cx, |app, cx| app.set_check_updates(*on, cx))
                                .ok();
                        }),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("check-now")
                                .small()
                                .outline()
                                .icon(IconName::RefreshCw)
                                .label(tr!("Check now", "Проверить сейчас"))
                                .loading(status == Status::Checking)
                                .on_click(move |_, _, cx| {
                                    check
                                        .update(cx, |app, cx| {
                                            app.check_launcher_update();
                                            cx.notify();
                                        })
                                        .ok();
                                }),
                        )
                        .when(can_install, |d| {
                            d.child(
                                Button::new("install-launcher")
                                    .small()
                                    .primary()
                                    .icon(IconName::ArrowDownToLine)
                                    .label(match downloading {
                                        Some(p) => tr!(
                                            format!("Downloading… {}%", (p * 100.0) as u32),
                                            format!("Загрузка… {}%", (p * 100.0) as u32)
                                        ),
                                        None => tr!("Install", "Установить").to_owned(),
                                    })
                                    .disabled(downloading.is_some())
                                    .on_click(move |_, _, cx| {
                                        install
                                            .update(cx, |app, cx| {
                                                app.download_launcher_update();
                                                cx.notify();
                                            })
                                            .ok();
                                    }),
                            )
                        })
                        .when_some(release_page, |d, url| {
                            d.child(
                                Button::new("release-page")
                                    .small()
                                    .ghost()
                                    .icon(IconName::ExternalLink)
                                    .label(tr!("Release page", "Страница выпуска"))
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }),
                )
                .children(
                    status_text.map(|(text, color)| div().text_xs().text_color(color).child(text)),
                )
        };
        let updates_note = if self_update::installed_copy() {
            tr!(
                "Installed from GitHub with its installer; the launcher restarts",
                "Ставится с GitHub его установщиком; лаунчер перезапустится"
            )
        } else {
            tr!(
                "This copy is not installed, so it only shows the release page",
                "Эта копия не установлена, поэтому только показывает страницу выпуска"
            )
        };

        v_flex()
            .gap_0()
            .child(heading(&palette, tr!("Interface", "Интерфейс")))
            .child(row(&palette, tr!("Language", "Язык"), None, languages))
            .child(row(
                &palette,
                tr!("Font size", "Размер шрифта"),
                Some(tr!(
                    format!(
                        "{} by default; the whole window scales",
                        theme::DEFAULT_FONT
                    ),
                    format!(
                        "По умолчанию {}; масштабируется всё окно",
                        theme::DEFAULT_FONT
                    )
                )),
                sizes,
            ))
            .child(row(&palette, tr!("Theme", "Тема"), None, themes))
            .child(div().h_3())
            .child(heading(&palette, tr!("Game", "Игра")))
            .child(row(&palette, tr!("Folder", "Папка"), None, folder_control))
            .child(row(
                &palette,
                tr!("Command line", "Командная строка"),
                Some(
                    tr!(
                        "Added to every start, before the launcher's own commands",
                        "Добавляется к каждому запуску перед командами лаунчера"
                    )
                    .to_owned(),
                ),
                Input::new(&self.args).small(),
            ))
            .child(div().h_3())
            .child(heading(&palette, tr!("Updates", "Обновления")))
            .child(row(
                &palette,
                "QZ Launcher",
                Some(updates_note.to_owned()),
                updates_control,
            ))
    }
}
