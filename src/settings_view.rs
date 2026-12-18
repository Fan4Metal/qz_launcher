//! The Settings dialog: the interface (language, font size, theme) and the
//! game (its folder and an extra command line), each change applied and
//! saved at once.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::i18n::LangChoice;
use crate::theme::{self, Palette, ThemePref, sc};

pub struct SettingsView {
    app: WeakEntity<QzApp>,
    args: Entity<InputState>,
    _subscription: Subscription,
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
        Self {
            app,
            args,
            _subscription: subscription,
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
    }
}
