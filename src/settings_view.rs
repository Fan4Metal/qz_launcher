//! The Settings window, laid out as MetalMPV's: one surface without inner
//! frames, the categories in a darker column on the left with Reset and
//! Close under them, the page of the chosen category on the right, its
//! title and a line on what it holds over cards of rows (the name and a
//! hint on the left, the control on the right). Each change is applied and
//! saved at once; the category chosen is kept (`Prefs::settings_page`).

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::alert_sound::{FULL_VOLUME, Sound, VOLUMES, Voice};
use crate::app::QzApp;
use crate::i18n::LangChoice;
use crate::qlstats::{ChangeSpan, RatedMode, RatingInterval, RatingList};
use crate::scheme::Scheme;
use crate::self_update::{self, Status};
use crate::settings::{Prefs, Renderer, SettingsPage, WatchInterval};
use crate::theme::{self, Palette, ThemePref, sc};

/// The window's size at the font size of 14 (`sc`).
pub const WIDTH: f32 = 860.;
const HEIGHT: f32 = 560.;
/// The width of the category column.
const SIDEBAR_WIDTH: f32 = 200.;

impl SettingsPage {
    fn title(self) -> &'static str {
        match self {
            SettingsPage::Interface => tr!("Interface", "Интерфейс"),
            SettingsPage::Notifications => tr!("Notifications", "Уведомления"),
            SettingsPage::Game => tr!("Game", "Игра"),
            SettingsPage::Rating => tr!("Rating", "Рейтинг"),
            SettingsPage::Updates => tr!("Updates", "Обновления"),
        }
    }

    /// The line under the page's title.
    fn summary(self) -> &'static str {
        match self {
            SettingsPage::Interface => tr!(
                "The language of the launcher, the size of its text, its colours and the server list.",
                "Язык лаунчера, размер текста, цвета и список серверов."
            ),
            SettingsPage::Notifications => tr!(
                "Windows notifications for watched servers, even when the launcher is open.",
                "Уведомления Windows об отслеживаемых серверах, даже когда лаунчер открыт."
            ),
            SettingsPage::Game => tr!(
                "Where Quake Zero is and how the launcher starts it.",
                "Где находится Quake Zero и как лаунчер её запускает."
            ),
            SettingsPage::Rating => tr!(
                "Your Elo from qlstats.net, on a card above the game's.",
                "Ваш Elo с сайта qlstats.net на карточке над карточкой игры."
            ),
            SettingsPage::Updates => tr!(
                "New versions of the launcher, from GitHub, and which versions of the game are offered.",
                "Новые версии лаунчера с GitHub и какие версии игры предлагаются."
            ),
        }
    }

    fn icon(self) -> IconName {
        match self {
            SettingsPage::Interface => IconName::Palette,
            SettingsPage::Notifications => IconName::Bell,
            SettingsPage::Game => IconName::Gamepad2,
            SettingsPage::Rating => IconName::TrendingUp,
            SettingsPage::Updates => IconName::RefreshCw,
        }
    }
}

pub struct SettingsView {
    app: WeakEntity<QzApp>,
    font_size: Entity<SliderState>,
    console_size: Entity<SliderState>,
    volume: Entity<SliderState>,
    args: Entity<InputState>,
    demo_args: Entity<InputState>,
    steam_id: Entity<InputState>,
    /// The category list's focus: the dialog gives the focus to its first
    /// stop, which would otherwise be Reset, pressed by a stray Enter.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    pub fn new(
        app: WeakEntity<QzApp>,
        prefs: &Prefs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let font_size = cx.new(|_| size_state(theme::FONT_SIZES, theme::font_size()));
        let console_size =
            cx.new(|_| size_state(theme::CONSOLE_FONT_SIZES, prefs.console_font_size));
        // Keep the track still under the pointer. Preview the number during
        // a drag, then resize and save once on release or each keyboard step.
        let font = cx.subscribe_in(
            &font_size,
            window,
            |this, _, event: &SliderEvent, window, cx| {
                if let SliderEvent::Release(value) = event {
                    let size = value.end() as u32;
                    if size != theme::font_size() {
                        this.app
                            .update(cx, |app, cx| app.set_font_size(size, window, cx))
                            .ok();
                    }
                }
                cx.notify();
            },
        );
        let console = cx.subscribe(&console_size, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Release(value) = event {
                this.app
                    .update(cx, |app, cx| {
                        app.set_console_font_size(value.end() as u32, cx)
                    })
                    .ok();
            }
            cx.notify();
        });
        let volume = cx.new(|_| {
            SliderState::new()
                .min(f32::from(*VOLUMES.start()))
                .max(f32::from(*VOLUMES.end()))
                .step(5.)
                .default_value(f32::from(prefs.watch_volume))
        });
        // Heard at once on release, as there is no other way to judge it.
        let loudness = cx.subscribe(&volume, |this, _, event: &SliderEvent, cx| {
            if let SliderEvent::Release(value) = event {
                this.app
                    .update(cx, |app, _| {
                        app.prefs.watch_volume = value.end().round() as u8;
                        app.prefs.save();
                        app.play_watch_sound(true);
                    })
                    .ok();
            }
            cx.notify();
        });
        let args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("+set r_mode -1")
                .default_value(prefs.game_args.clone())
        });
        let demo_args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("+exec demo.cfg")
                .default_value(prefs.demo_args.clone())
        });
        let weak = app.clone();
        let game = cx.subscribe(&args, move |_, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                weak.update(cx, |app, _| app.set_game_args(value)).ok();
            }
        });
        let weak = app.clone();
        let demo = cx.subscribe(&demo_args, move |_, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                weak.update(cx, |app, _| app.set_demo_args(value)).ok();
            }
        });
        let steam_id = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("SteamID64 or profile link", "SteamID64 или ссылка"))
                .default_value(prefs.elo_account.clone())
        });
        let rating = cx.subscribe(&steam_id, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let text = input.read(cx).value().to_string();
                let id = crate::qlstats::steam_id(&text);
                // What is not a SteamID yet is told of and changes nothing.
                if id.is_some() || text.trim().is_empty() {
                    this.app
                        .update(cx, |app, cx| app.set_rating_account(id, cx))
                        .ok();
                }
                cx.notify();
            }
        });
        // Redrawn as the app changes (an update check answering).
        let observe = app
            .upgrade()
            .map(|app| cx.observe(&app, |_, _, cx| cx.notify()));
        Self {
            app,
            font_size,
            console_size,
            volume,
            args,
            demo_args,
            steam_id,
            focus: cx.focus_handle().tab_stop(true),
            _subscriptions: [font, console, loudness, game, demo, rating]
                .into_iter()
                .chain(observe)
                .collect(),
        }
    }

    /// Reset: the defaults back, the command lines' fields emptied too.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app
            .update(cx, |app, cx| app.reset_settings(window, cx))
            .ok();
        self.font_size.update(cx, |slider, cx| {
            slider.set_value(theme::font_size() as f32, window, cx);
        });
        self.console_size.update(cx, |slider, cx| {
            slider.set_value(theme::DEFAULT_CONSOLE_SIZE as f32, window, cx);
        });
        self.volume.update(cx, |slider, cx| {
            slider.set_value(f32::from(FULL_VOLUME), window, cx);
        });
        for input in [&self.args, &self.demo_args, &self.steam_id] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        cx.notify();
    }
}

fn size_state(range: std::ops::RangeInclusive<u32>, size: u32) -> SliderState {
    SliderState::new()
        .min(*range.start() as f32)
        .max(*range.end() as f32)
        .step(1.)
        .default_value(size as f32)
}

fn size_slider(
    state: &Entity<SliderState>,
    label: &'static str,
    palette: &Palette,
    cx: &App,
) -> Div {
    h_flex()
        .gap_2()
        .text_color(palette.ink2)
        .child(div().text_size(sc(12.)).child("A"))
        .child(slider(state, label))
        .child(div().text_size(sc(18.)).child("A"))
        .child(slider_value(state, 32., "", palette, cx))
}

fn volume_slider(
    state: &Entity<SliderState>,
    label: &'static str,
    palette: &Palette,
    cx: &App,
) -> Div {
    let icon = |name| Icon::new(name).size(sc(16.));
    h_flex()
        .gap_2()
        .text_color(palette.ink2)
        .child(icon(IconName::Volume1))
        .child(slider(state, label))
        .child(icon(IconName::Volume2))
        .child(slider_value(state, 48., "%", palette, cx))
}

fn slider(state: &Entity<SliderState>, label: &'static str) -> Div {
    div()
        .mx_2()
        .w(sc(132.))
        .child(Slider::new(state).horizontal().accessibility_label(label))
}

/// The number beside a slider, live during a drag.
fn slider_value(
    state: &Entity<SliderState>,
    width: f32,
    unit: &str,
    palette: &Palette,
    cx: &App,
) -> Div {
    let value = state.read(cx).value().end().round() as u32;
    h_flex()
        .w(sc(width))
        .h(sc(24.))
        .justify_center()
        .rounded(px(6.))
        .bg(palette.layer_strong)
        .text_color(palette.ink)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .child(format!("{value}{unit}"))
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
) -> AnyElement {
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
                        .text_color(palette.on_accent)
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
        .into_any_element()
}

/// A hint under a row's name.
pub fn hint(palette: &Palette, text: impl Into<SharedString>) -> AnyElement {
    div()
        .text_xs()
        .text_color(palette.ink3)
        .child(text.into())
        .into_any_element()
}

/// A row of a card: the name with an optional hint under it on the left,
/// the control on the right, centred vertically.
pub fn row(
    palette: &Palette,
    title: &str,
    hint: Option<AnyElement>,
    control: impl IntoElement,
) -> Div {
    h_flex()
        .w_full()
        .py(sc(10.))
        .gap_4()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .text_color(palette.ink)
                        .child(title.to_owned()),
                )
                .children(hint),
        )
        .child(div().flex_none().child(control))
}

/// A titled group of settings: the title over a card of rows, a line
/// between the rows.
pub fn section(palette: &Palette, title: &str, rows: Vec<Div>) -> Div {
    v_flex()
        .pt(sc(16.))
        .gap(sc(6.))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink)
                .child(title.to_owned()),
        )
        .child(
            v_flex()
                .px(sc(16.))
                .py(sc(2.))
                .rounded(px(8.))
                .bg(palette.layer)
                .border_1()
                .border_color(palette.stroke)
                .children(
                    rows.into_iter().enumerate().map(|(i, r)| {
                        r.when(i > 0, |r| r.border_t_1().border_color(palette.stroke))
                    }),
                ),
        )
}

/// A remark under a card.
fn note(palette: &Palette, text: &str) -> Div {
    div()
        .pt(sc(6.))
        .text_xs()
        .text_color(palette.ink3)
        .child(text.to_owned())
}

/// The language: a list, as more are to come.
pub fn language_picker(app: &WeakEntity<QzApp>, chosen: LangChoice) -> impl IntoElement + use<> {
    let app = app.clone();
    Button::new("settings-language")
        .outline()
        .small()
        .min_w(sc(200.))
        .label(chosen.label())
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, _| {
            LangChoice::ALL.iter().fold(menu, |menu, &choice| {
                let app = app.clone();
                menu.item(
                    PopupMenuItem::new(choice.label())
                        .checked(choice == chosen)
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| app.set_language(choice, cx)).ok();
                        }),
                )
            })
        })
}

/// Light, dark or as in Windows.
pub fn mode_picker(app: &WeakEntity<QzApp>, palette: &Palette, chosen: ThemePref) -> AnyElement {
    const THEMES: [ThemePref; 3] = [ThemePref::System, ThemePref::Light, ThemePref::Dark];
    segmented(
        palette,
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
                    on: pref == chosen,
                }
            })
            .collect(),
        {
            let app = app.clone();
            move |i, window, cx| {
                app.update(cx, |app, cx| app.set_theme(THEMES[i], window, cx))
                    .ok();
            }
        },
    )
}

/// The colour themes of `chosen`'s mode: a sample of each, in rows of
/// `SCHEMES_IN_ROW`.
pub fn schemes(app: &WeakEntity<QzApp>, palette: &Palette, title: &str, chosen: Scheme) -> Div {
    const SCHEMES_IN_ROW: usize = 4;
    let sample = |&scheme: &Scheme| {
        let own = Palette::of(scheme);
        let on = scheme == chosen;
        let app = app.clone();
        let bar = |width: f32, color: Hsla| div().w(sc(width)).h(sc(5.)).rounded_full().bg(color);
        v_flex()
            .id(SharedString::from(format!("scheme-{scheme:?}")))
            .flex_1()
            .min_w_0()
            .gap(sc(8.))
            .px(sc(10.))
            .py(sc(9.))
            .rounded(px(7.))
            .cursor_pointer()
            .bg(rgb(scheme.colors().ground))
            // As wide either way, or the sample would move when chosen.
            .border_2()
            .border_color(if on { palette.accent } else { palette.stroke })
            .when(!on, |d| d.hover(|d| d.border_color(palette.ink3)))
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(own.ink)
                            .child(scheme.label()),
                    )
                    .when(on, |d| {
                        d.child(
                            Icon::new(IconName::Check)
                                .size(sc(12.))
                                .text_color(own.accent),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap(sc(4.))
                    .child(bar(34., own.accent))
                    .child(bar(22., own.ink2))
                    .child(bar(12., own.ink3)),
            )
            .on_click(move |_, window, cx| {
                app.update(cx, |app, cx| app.set_scheme(scheme, window, cx))
                    .ok();
            })
    };
    let rows = Scheme::of_mode(chosen.is_dark())
        .chunks(SCHEMES_IN_ROW)
        .map(|schemes| {
            // Empty places keep a short row's samples as wide as the others.
            let empty = SCHEMES_IN_ROW - schemes.len();
            h_flex()
                .w_full()
                .gap(sc(8.))
                .children(schemes.iter().map(sample))
                .children((0..empty).map(|_| div().flex_1().min_w_0().px(sc(10.)).border_2()))
        });
    v_flex()
        .w_full()
        .py(sc(10.))
        .gap(sc(8.))
        .child(
            div()
                .text_sm()
                .text_color(palette.ink)
                .child(title.to_owned()),
        )
        .children(rows)
}

impl SettingsView {
    /// The category column: the window's title, the categories, Reset and
    /// Close at the bottom.
    fn sidebar(&self, palette: &Palette, page: SettingsPage, cx: &mut Context<Self>) -> Div {
        // Rounded as the dialog's corners, inside its border.
        let radius = (cx.theme().radius_lg - px(1.)).max(px(0.));
        let categories = SettingsPage::ALL.iter().map(|&p| {
            let selected = p == page;
            let app = self.app.clone();
            h_flex()
                .id(SharedString::from(format!("settings-page-{}", p.title())))
                .relative()
                .h(sc(34.))
                .px(sc(14.))
                .gap(sc(10.))
                .rounded(px(6.))
                .cursor_pointer()
                .text_sm()
                .text_color(if selected { palette.ink } else { palette.ink2 })
                .when(selected, |d| {
                    d.bg(palette.layer_strong)
                        .font_weight(FontWeight::MEDIUM)
                        .child(
                            // A short accent bar at the left edge marks the page.
                            div()
                                .absolute()
                                .left_0()
                                .top(sc(9.))
                                .w(px(3.))
                                .h(sc(16.))
                                .rounded_full()
                                .bg(palette.accent),
                        )
                })
                .when(!selected, |d| {
                    d.hover(|d| d.bg(palette.hover).text_color(palette.ink))
                })
                .child(Icon::new(p.icon()).size(sc(15.)).text_color(if selected {
                    palette.accent
                } else {
                    palette.ink3
                }))
                .child(p.title())
                .on_click(move |_, _, cx| {
                    app.update(cx, |app, cx| app.set_settings_page(p, cx)).ok();
                })
        });
        v_flex()
            .w(sc(SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .rounded_l(radius)
            .bg(palette.mono_bg)
            .border_r_1()
            .border_color(palette.stroke)
            .child(
                div()
                    .px(sc(20.))
                    .pt(sc(20.))
                    .pb(sc(16.))
                    .text_size(sc(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.ink)
                    .child(tr!("Settings", "Настройки")),
            )
            .child(
                v_flex()
                    .id("settings-categories")
                    .track_focus(&self.focus)
                    // The arrow keys go through the categories.
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                        let i = SettingsPage::ALL.iter().position(|&p| p == page).unwrap_or(0);
                        let next = match event.keystroke.key.as_str() {
                            "up" => i.checked_sub(1),
                            "down" => Some(i + 1).filter(|&n| n < SettingsPage::ALL.len()),
                            _ => return,
                        };
                        if let Some(n) = next {
                            this.app
                                .update(cx, |app, cx| {
                                    app.set_settings_page(SettingsPage::ALL[n], cx)
                                })
                                .ok();
                        }
                        cx.stop_propagation();
                    }))
                    .flex_1()
                    .min_h_0()
                    .px(sc(10.))
                    .gap(px(2.))
                    .overflow_y_scroll()
                    .children(categories),
            )
            .child(
                v_flex()
                    .p(sc(12.))
                    .pb(sc(14.))
                    .gap_2()
                    .child(
                        Button::new("settings-reset")
                            .outline()
                            .w_full()
                            .icon(IconName::RotateCcw)
                            .label(tr!("Reset", "Сбросить"))
                            .tooltip(tr!(
                                "Puts the settings of this window back to their defaults; the game's folder stays",
                                "Возвращает настройкам этого окна значения по умолчанию; папка игры остаётся"
                            ))
                            .on_click(cx.listener(|this, _, window, cx| this.reset(window, cx))),
                    )
                    .child(
                        Button::new("settings-close")
                            .outline()
                            .w_full()
                            .label(tr!("Close", "Закрыть"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }

    fn interface_page(&self, palette: &Palette, state: &QzApp, cx: &App) -> Vec<Div> {
        let (lang, theme_pref) = (state.prefs.lang(), state.prefs.theme());

        let languages = language_picker(&self.app, lang);

        let font_label = tr!("Font size", "Размер шрифта");
        let console_label = tr!("Console font size", "Размер шрифта консоли");

        let console_font = {
            let app = self.app.clone();
            let current = state.prefs.console_font.clone();
            Button::new("settings-console-font")
                .outline()
                .small()
                .min_w(sc(200.))
                .child(div().max_w(sc(220.)).truncate().child(current.clone()))
                .dropdown_caret(true)
                .dropdown_menu(move |menu, _, cx| {
                    let mut menu = menu.scrollable(true).max_h(sc(300.));
                    for family in cx.text_system().all_font_names() {
                        if !crate::console::is_console_font(&family, cx) {
                            continue;
                        }
                        let app = app.clone();
                        let sample = SharedString::from(family.clone());
                        menu = menu.item(
                            PopupMenuItem::element(move |_, _| {
                                div().font_family(sample.clone()).child(sample.clone())
                            })
                            .accessibility_label(family.clone())
                            .checked(family == current)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |app, cx| app.set_console_font(&family, cx))
                                    .ok();
                            }),
                        );
                    }
                    menu
                })
        };

        let themes = mode_picker(&self.app, palette, theme_pref);

        let app = self.app.clone();
        let scan_at_start = Switch::new("scan-at-start")
            .checked(state.prefs.scan_at_start)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_scan_at_start(*on, cx))
                    .ok();
            });
        let (mine, recent) = (state.prefs.show_my_servers, state.prefs.show_recent_servers);
        let app = self.app.clone();
        let show_mine = Switch::new("show-my-servers")
            .checked(mine)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_server_tabs(*on, recent, cx))
                    .ok();
            });
        let app = self.app.clone();
        let show_recent =
            Switch::new("show-recent-servers")
                .checked(recent)
                .on_click(move |on, _, cx| {
                    app.update(cx, |app, cx| app.set_server_tabs(mine, *on, cx))
                        .ok();
                });

        let (to_tray, only) = (state.prefs.close_to_tray, state.prefs.tray_only);
        let app = self.app.clone();
        let close_to_tray =
            Switch::new("close-to-tray")
                .checked(to_tray)
                .on_click(move |on, _, cx| {
                    app.update(cx, |app, cx| app.set_tray(*on, only, cx)).ok();
                });
        let app = self.app.clone();
        let tray_only = Switch::new("tray-only")
            .checked(only)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_tray(to_tray, *on, cx))
                    .ok();
            });

        vec![
            section(
                palette,
                tr!("Language and text", "Язык и текст"),
                vec![
                    row(
                        palette,
                        tr!("Language", "Язык"),
                        Some(hint(
                            palette,
                            tr!(
                                "“As in Windows” follows the system's language",
                                "«Как в Windows» — по языку системы"
                            ),
                        )),
                        languages,
                    ),
                    row(
                        palette,
                        font_label,
                        Some(hint(
                            palette,
                            tr!(
                                format!(
                                    "{} by default; the whole window scales",
                                    theme::DEFAULT_FONT
                                ),
                                format!(
                                    "По умолчанию {}; масштабируется всё окно",
                                    theme::DEFAULT_FONT
                                )
                            ),
                        )),
                        size_slider(&self.font_size, font_label, palette, cx),
                    ),
                    row(
                        palette,
                        tr!("RCON console font", "Шрифт консоли RCON"),
                        None,
                        console_font,
                    ),
                    row(
                        palette,
                        console_label,
                        Some(
                            div()
                                .font_family(state.prefs.console_font.clone())
                                .text_size(px(self.console_size.read(cx).value().end()))
                                .line_height(px(28.))
                                .truncate()
                                .text_color(palette.ink2)
                                .child(tr!("12:34  Player 01  0O 1lI", "12:34  Игрок 01  0O 1lI"))
                                .into_any_element(),
                        ),
                        size_slider(&self.console_size, console_label, palette, cx),
                    ),
                ],
            ),
            section(
                palette,
                tr!("Look", "Оформление"),
                vec![
                    row(
                        palette,
                        tr!("Mode", "Режим"),
                        Some(hint(
                            palette,
                            tr!(
                                "“Windows” follows its light or dark mode",
                                "«Как в Windows» — по режиму системы"
                            ),
                        )),
                        themes,
                    ),
                    schemes(
                        &self.app,
                        palette,
                        tr!("Dark theme", "Тёмная тема"),
                        state.prefs.look().dark,
                    ),
                    schemes(
                        &self.app,
                        palette,
                        tr!("Light theme", "Светлая тема"),
                        state.prefs.look().light,
                    ),
                ],
            ),
            section(
                palette,
                tr!("Servers", "Серверы"),
                vec![
                    row(
                        palette,
                        tr!(
                            "Load all servers at start",
                            "Загружать все серверы при запуске"
                        ),
                        Some(hint(
                            palette,
                            tr!(
                                "When off, only saved servers are queried until you refresh the All tab (F5)",
                                "Если выключено, до обновления вкладки «Все» (F5) опрашиваются только сохранённые серверы"
                            ),
                        )),
                        scan_at_start,
                    ),
                    row(
                        palette,
                        tr!("My servers tab", "Вкладка «Мои серверы»"),
                        Some(hint(
                            palette,
                            tr!(
                                "Hidden, the servers and their consoles stay available from the server's menu",
                                "Если скрыта, серверы и их консоли остаются доступны из меню сервера"
                            ),
                        )),
                        show_mine,
                    ),
                    row(
                        palette,
                        tr!("Recent servers tab", "Вкладка недавних серверов"),
                        Some(hint(
                            palette,
                            tr!(
                                "The clock: the last 20 servers you connected to. Hidden, the list is still kept",
                                "Вкладка с часами: последние 20 серверов, к которым вы подключались. Если скрыта, список всё равно ведётся"
                            ),
                        )),
                        show_recent,
                    ),
                ],
            ),
            section(
                palette,
                tr!("Tray", "Трей"),
                vec![
                    row(
                        palette,
                        tr!("Close to the tray", "Сворачивать в трей при закрытии"),
                        Some(hint(
                            palette,
                            tr!(
                                "The close button leaves the launcher by the clock, where it goes on watching servers. Exit is in the icon's menu",
                                "Кнопка закрытия убирает лаунчер в значок у часов, и он продолжает следить за серверами. Выход — в меню значка"
                            ),
                        )),
                        close_to_tray,
                    ),
                    row(
                        palette,
                        tr!("Only in the tray", "Только в трее"),
                        Some(hint(
                            palette,
                            tr!(
                                "No button on the taskbar, even while the window is open. Minimized, the window goes to the tray",
                                "Без кнопки на панели задач, даже когда окно открыто. Свёрнутое окно уходит в трей"
                            ),
                        )),
                        tray_only,
                    ),
                ],
            ),
        ]
    }

    fn notification_page(&self, palette: &Palette, state: &QzApp, cx: &App) -> Vec<Div> {
        let sound = state.prefs.watch_sound;
        let voice = state.prefs.watch_voice;
        let app = self.app.clone();
        let listen = Button::new("preview-watch-sound")
            .outline()
            .small()
            .icon(IconName::Play)
            .label(tr!("Listen", "Прослушать"))
            .disabled(sound == Sound::Silent)
            .on_click(move |_, _, cx| {
                if let Some(app) = app.upgrade() {
                    app.read(cx).play_watch_sound(true);
                }
            });
        let app = self.app.clone();
        let test = Button::new("test-notification")
            .primary()
            .small()
            .icon(IconName::Bell)
            .label(tr!("Test notification", "Проверить уведомление"))
            .on_click(move |_, window, cx| {
                app.update(cx, |app, cx| {
                    window.push_notification(
                        Notification::info(tr!(
                            "This is how alerts from watched servers appear.",
                            "Так выглядят уведомления от отслеживаемых серверов."
                        ))
                        .title(tr!("Test notification", "Пробное уведомление"))
                        .system(),
                        cx,
                    );
                    app.play_watch_sound(true);
                })
                .ok();
            });
        let mut rows = vec![row(
            palette,
            tr!("Notification sound", "Звук уведомления"),
            Some(hint(
                palette,
                tr!(
                    "Choose a Quake Zero line, a Windows sound or silence.",
                    "Реплика из Quake Zero, системный звук или без звука."
                ),
            )),
            h_flex().gap_2().child(listen).child(self.choice(
                "watch-sound",
                sound,
                &Sound::ALL,
                Sound::label,
                |app, s, _| app.prefs.watch_sound = s,
            )),
        )];
        if sound.clip().is_some() {
            rows.push(row(
                palette,
                tr!("Announcer voice", "Голос анонсера"),
                Some(hint(
                    palette,
                    tr!(
                        "If the clip is missing, the Windows sound plays instead.",
                        "Если в игре нет записи, прозвучит системный сигнал."
                    ),
                )),
                self.choice(
                    "watch-voice",
                    voice,
                    &Voice::ALL,
                    Voice::label,
                    |app, v, _| app.prefs.watch_voice = v,
                ),
            ));
            let label = tr!("Announcer volume", "Громкость анонсера");
            rows.push(row(
                palette,
                label,
                Some(hint(
                    palette,
                    tr!(
                        "The Windows sound follows the volume of Windows.",
                        "Громкость системного звука задаётся в Windows."
                    ),
                )),
                volume_slider(&self.volume, label, palette, cx),
            ));
        }
        rows.push(row(
            palette,
            tr!("Check interval", "Интервал проверки"),
            Some(hint(palette, tr!(
                "Applies to all watched servers. Short visits between checks can be missed.",
                "Для всех отслеживаемых серверов. Короткий визит между проверками можно пропустить."
            ))),
            self.choice(
                "watch-interval",
                state.prefs.watch_interval,
                &WatchInterval::ALL,
                WatchInterval::label,
                |app, interval, _| app.set_watch_interval(interval),
            ),
        ));
        let names = state.prefs.friends.iter().enumerate().map(|(i, name)| {
            let app = self.app.clone();
            let friend = name.clone();
            h_flex()
                .flex_none()
                .pl_2()
                .pr_0p5()
                .gap_1()
                .rounded_full()
                .bg(palette.hover)
                .text_sm()
                .text_color(palette.ink)
                .child(name.clone())
                .child(
                    Button::new(("remove-friend", i))
                        .ghost()
                        .xsmall()
                        .icon(IconName::X)
                        .tooltip(tr!("Remove from friends", "Убрать из знакомых"))
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| app.toggle_friend(&friend, cx))
                                .ok();
                        }),
                )
        });
        let friends = v_flex()
            .w_full()
            .py_3()
            .gap_2()
            .child(hint(
                palette,
                tr!(
                    "You are told when one of them joins a watched server, whatever its rule. Click the star beside a player in a server's card or in a match report. Players are known by the nickname.",
                    "Лаунчер сообщит, когда кто-то из них зайдёт на отслеживаемый сервер, при любом его правиле. Нажмите на звёздочку рядом с игроком в карточке сервера или в отчёте о матче. Игрок узнаётся по нику."
                ),
            ))
            .when(!state.prefs.friends.is_empty(), |d| {
                d.child(h_flex().w_full().flex_wrap().gap_1p5().children(names))
            });
        vec![
            section(
                palette,
                tr!("Watched servers", "Отслеживаемые серверы"),
                rows,
            ),
            section(palette, tr!("Friends", "Знакомые"), vec![friends]),
            h_flex().pt(sc(14.)).child(test),
            note(
                palette,
                tr!(
                    "To watch a server, click the bell on its card and choose every join or a player count.",
                    "Чтобы отслеживать сервер, нажмите на колокольчик в его карточке и выберите «Каждый вход» или порог числа игроков."
                ),
            ),
        ]
    }

    fn choice<T: Copy + Eq + 'static>(
        &self,
        id: &'static str,
        current: T,
        choices: &'static [T],
        label: fn(T) -> &'static str,
        set: fn(&mut QzApp, T, &mut Context<QzApp>),
    ) -> impl IntoElement + use<T> {
        let app = self.app.clone();
        Button::new(id)
            .outline()
            .small()
            .min_w(sc(200.))
            .label(label(current))
            .dropdown_caret(true)
            .dropdown_menu(move |menu, _, _| {
                choices.iter().fold(menu, |menu, &choice| {
                    let app = app.clone();
                    menu.item(
                        PopupMenuItem::new(label(choice))
                            .checked(current == choice)
                            .on_click(move |_, _, cx| {
                                app.update(cx, |app, cx| {
                                    set(app, choice, cx);
                                    app.prefs.save();
                                    cx.notify();
                                })
                                .ok();
                            }),
                    )
                })
            })
    }

    fn rating_page(&self, palette: &Palette, state: &QzApp, cx: &App) -> Vec<Div> {
        let prefs = &state.prefs;
        let app = self.app.clone();
        let show = Switch::new("elo")
            .checked(prefs.elo)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_rating_shown(*on, cx)).ok();
            });
        let mut page = vec![section(
            palette,
            "QLStats",
            vec![row(
                palette,
                tr!("Show my rating", "Показывать мой рейтинг"),
                Some(hint(
                    palette,
                    tr!(
                        "Your SteamID is sent to qlstats.net to ask for it. Off, the site is never asked",
                        "Для запроса на qlstats.net отправляется ваш SteamID. Если выключено, запросов к сайту нет"
                    ),
                )),
                show,
            )],
        )];
        if !prefs.elo {
            return page;
        }

        const MODES: [Option<RatedMode>; 8] = [
            None,
            Some(RatedMode::Ca),
            Some(RatedMode::Duel),
            Some(RatedMode::Ffa),
            Some(RatedMode::Tdm),
            Some(RatedMode::Ctf),
            Some(RatedMode::Ft),
            Some(RatedMode::Ad),
        ];
        let modes = self.choice(
            "elo-mode",
            prefs.elo_mode,
            &MODES,
            crate::rating::mode_label,
            |app, mode, _| app.prefs.elo_mode = mode,
        );
        const LISTS: [RatingList; 2] = [RatingList::A, RatingList::B];
        let lists = segmented(
            palette,
            LISTS
                .iter()
                .map(|&list| Segment {
                    id: SharedString::from(format!("elo-list-{list:?}")),
                    label: format!("{list:?}"),
                    icon: None,
                    on: list == prefs.elo_list,
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, _, cx| {
                    app.update(cx, |app, cx| app.set_rating_list(LISTS[i], cx))
                        .ok();
                }
            },
        );
        page.push(section(
            palette,
            tr!("Card", "Карточка"),
            vec![
                row(
                    palette,
                    tr!("Mode", "Режим"),
                    Some(hint(
                        palette,
                        tr!(
                            "Also chosen on the card; a click on the rating shows all modes",
                            "Выбирается и на карточке; щелчок по рейтингу показывает все режимы"
                        ),
                    )),
                    modes,
                ),
                row(
                    palette,
                    tr!("Rating list", "Список рейтинга"),
                    Some(hint(
                        palette,
                        tr!(
                            "QLStats keeps two, each with its own games. Take the one with more of yours",
                            "На QLStats их два, у каждого свои игры. Выберите тот, где ваших больше"
                        ),
                    )),
                    lists,
                ),
            ],
        ));

        let typed = self.steam_id.read(cx).value();
        let wrong = !typed.trim().is_empty() && crate::qlstats::steam_id(&typed).is_none();
        let account_hint = if wrong {
            div()
                .text_xs()
                .text_color(palette.bad)
                .child(tr!(
                    "Not a SteamID64: 17 digits, beginning with 7656119",
                    "Это не SteamID64: нужны 17 цифр, начиная с 7656119"
                ))
                .into_any_element()
        } else {
            hint(
                palette,
                tr!(
                    "Empty: the account signed in to Steam, or the last to play Quake Live",
                    "Пусто — аккаунт, вошедший в Steam, или последний игравший в Quake Live"
                ),
            )
        };
        page.push(section(
            palette,
            tr!("Account", "Аккаунт"),
            vec![row(
                palette,
                "SteamID",
                Some(account_hint),
                h_flex()
                    .gap_2()
                    .child(div().w(sc(210.)).child(Input::new(&self.steam_id).small()))
                    .child(self.account_menu(state)),
            )],
        ));

        page.push(section(
            palette,
            tr!("Update", "Обновление"),
            vec![row(
                palette,
                tr!("How often", "Как часто"),
                Some(hint(
                    palette,
                    tr!(
                        "Also after a game started from the launcher, unless by hand only",
                        "А также после игры, запущенной из лаунчера, если выбрано не «Только вручную»"
                    ),
                )),
                self.choice(
                    "elo-interval",
                    prefs.elo_interval,
                    &RatingInterval::ALL,
                    RatingInterval::label,
                    QzApp::set_rating_interval,
                ),
            )],
        ));

        let app = self.app.clone();
        let history = Switch::new("elo-history")
            .checked(prefs.elo_history)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_rating_history(*on, cx))
                    .ok();
            });
        let mut rows = vec![row(
            palette,
            tr!("Keep the history", "Вести историю"),
            Some(hint(
                palette,
                tr!(
                    "The chart and the change of the rating, counted from the first answer. Kept on this computer",
                    "График и изменение рейтинга, начиная с первого ответа сайта. Хранится на этом компьютере"
                ),
            )),
            history,
        )];
        if prefs.elo_history {
            rows.push(row(
                palette,
                tr!("Change shown", "Какое изменение показывать"),
                None,
                self.choice(
                    "elo-change",
                    prefs.elo_change,
                    &ChangeSpan::ALL,
                    ChangeSpan::label,
                    |app, span, _| app.prefs.elo_change = span,
                ),
            ));
        }
        page.push(section(palette, tr!("History", "История"), rows));
        page
    }

    /// The accounts of Steam on this computer beside the SteamID's field.
    fn account_menu(&self, state: &QzApp) -> impl IntoElement + use<> {
        let chosen = state.prefs.elo_account.clone();
        let accounts = state.rating.accounts.clone();
        let (app, input) = (self.app.clone(), self.steam_id.clone());
        Button::new("elo-accounts")
            .outline()
            .small()
            .icon(IconName::Users)
            .tooltip(tr!(
                "Accounts of Steam on this computer",
                "Аккаунты Steam на этом компьютере"
            ))
            .dropdown_menu(move |menu, _, _| {
                let item = |label: String, id: String| {
                    let (app, input) = (app.clone(), input.clone());
                    PopupMenuItem::new(label).checked(id == chosen).on_click(
                        move |_, window, cx| {
                            input.update(cx, |input, cx| input.set_value(id.clone(), window, cx));
                            let id = crate::qlstats::steam_id(&id);
                            app.update(cx, |app, cx| app.set_rating_account(id, cx))
                                .ok();
                        },
                    )
                };
                let auto = item(tr!("Automatic", "Автоматически").into(), String::new());
                accounts.iter().fold(menu.item(auto), |menu, id| {
                    menu.item(item(id.to_string(), id.to_string()))
                })
            })
    }

    fn game_page(&self, palette: &Palette, state: &QzApp) -> Vec<Div> {
        let folder = state.install.as_ref().map(|i| i.dir.clone());
        let renderer = state.prefs.renderer;

        let folder_hint = match &folder {
            Some(dir) => div()
                .text_xs()
                .text_color(palette.ink2)
                .child(dir.display().to_string())
                .into_any_element(),
            None => hint(palette, tr!("Not found", "Не найдена")),
        };
        let folder_buttons = {
            let app = self.app.clone();
            h_flex()
                .gap_2()
                .when_some(folder, |d, dir| {
                    d.child(
                        Button::new("settings-open-folder")
                            .small()
                            .ghost()
                            .icon(IconName::FolderOpen)
                            .label(tr!("Open", "Открыть"))
                            .on_click(move |_, _, _| {
                                crate::win::shell_open(&dir);
                            }),
                    )
                })
                .child(
                    Button::new("settings-folder")
                        .small()
                        .outline()
                        .label(tr!("Change…", "Изменить…"))
                        .on_click(move |_, _, cx| {
                            app.update(cx, |app, cx| app.choose_game_dir(cx)).ok();
                        }),
                )
        };

        const RENDERERS: [Renderer; 2] = [Renderer::Vulkan, Renderer::OpenGl];
        let renderers = segmented(
            palette,
            RENDERERS
                .iter()
                .map(|&r| Segment {
                    id: SharedString::from(format!("renderer-{r:?}")),
                    label: match r {
                        Renderer::Vulkan => "Vulkan",
                        Renderer::OpenGl => "OpenGL",
                    }
                    .to_owned(),
                    icon: None,
                    on: r == renderer,
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, _, cx| {
                    app.update(cx, |app, cx| app.set_renderer(RENDERERS[i], cx))
                        .ok();
                }
            },
        );

        const DEMO_RENDERERS: [Option<Renderer>; 3] =
            [None, Some(Renderer::Vulkan), Some(Renderer::OpenGl)];
        let demo_renderer = state.prefs.demo_renderer;
        let demo_renderers = segmented(
            palette,
            DEMO_RENDERERS
                .iter()
                .map(|&r| Segment {
                    id: SharedString::from(format!("demo-renderer-{r:?}")),
                    label: match r {
                        None => tr!("As the game", "Как у игры"),
                        Some(Renderer::Vulkan) => "Vulkan",
                        Some(Renderer::OpenGl) => "OpenGL",
                    }
                    .to_owned(),
                    icon: None,
                    on: r == demo_renderer,
                })
                .collect(),
            {
                let app = self.app.clone();
                move |i, _, cx| {
                    app.update(cx, |app, cx| app.set_demo_renderer(DEMO_RENDERERS[i], cx))
                        .ok();
                }
            },
        );
        let app = self.app.clone();
        let demo_window = Switch::new("demo-window")
            .checked(state.prefs.demo_window)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_demo_window(*on, cx)).ok();
            });

        vec![
            section(
                palette,
                tr!("Installation", "Установка"),
                vec![row(
                    palette,
                    tr!("Game folder", "Папка игры"),
                    Some(folder_hint),
                    folder_buttons,
                )],
            ),
            section(
                palette,
                tr!("Start", "Запуск"),
                vec![
                    row(
                        palette,
                        tr!("Renderer", "Рендерер"),
                        Some(hint(
                            palette,
                            tr!(
                                "The same game drawn through another graphics API; also on the game's card",
                                "Та же игра через другой графический API; также на карточке игры"
                            ),
                        )),
                        renderers,
                    ),
                    row(
                        palette,
                        tr!("Command line", "Командная строка"),
                        Some(hint(
                            palette,
                            tr!(
                                "Added to every start, before the launcher's own commands",
                                "Добавляется к каждому запуску перед командами лаунчера"
                            ),
                        )),
                        div().w(sc(280.)).child(Input::new(&self.args).small()),
                    ),
                ],
            ),
            section(
                palette,
                tr!("Demos", "Демки"),
                vec![
                    row(
                        palette,
                        tr!("In a window", "В окне"),
                        Some(hint(
                            palette,
                            tr!(
                                "Demos play in a window rather than full screen",
                                "Демки играют в окне, а не на весь экран"
                            ),
                        )),
                        demo_window,
                    ),
                    row(palette, tr!("Renderer", "Рендерер"), None, demo_renderers),
                    row(
                        palette,
                        tr!("Command line", "Командная строка"),
                        Some(hint(
                            palette,
                            tr!(
                                "Added after the game's, for demos only",
                                "Добавляется после игровой, только для демок"
                            ),
                        )),
                        div().w(sc(280.)).child(Input::new(&self.demo_args).small()),
                    ),
                ],
            ),
            note(
                palette,
                tr!(
                    "With any of these, the launcher puts qzconfig.cfg and repconfig.cfg back after the demo, or the game would keep the demo's settings; what is changed in the game during the demo is not kept.",
                    "С любым из этих параметров лаунчер после демки возвращает qzconfig.cfg и repconfig.cfg, иначе игра оставила бы настройки демки; изменённое в игре во время демки не сохраняется."
                ),
            ),
        ]
    }

    fn updates_page(&self, palette: &Palette, state: &QzApp) -> Vec<Div> {
        let check_updates = state.prefs.check_updates;
        let experimental = state.prefs.experimental;
        let status = state.launcher.status.clone();
        let can_install = state.launcher.can_install();
        let downloading = state.launcher.progress();

        let status_hint = match &status {
            Status::Unknown => hint(
                palette,
                tr!("Not checked since the start", "С запуска не проверялось"),
            ),
            Status::Checking => hint(palette, tr!("Checking…", "Проверяем…")),
            Status::UpToDate => div()
                .text_xs()
                .text_color(palette.good)
                .child(tr!("This is the latest version", "Это последняя версия"))
                .into_any_element(),
            Status::Newer(release) => div()
                .text_xs()
                .text_color(palette.accent)
                .child(tr!(
                    format!(
                        "Version {} is available",
                        self_update::version_of(&release.tag)
                    ),
                    format!("Доступна версия {}", self_update::version_of(&release.tag))
                ))
                .into_any_element(),
            Status::Failed(e) => hint(
                palette,
                tr!(
                    format!("The check failed: {e}"),
                    format!("Проверка не удалась: {e}")
                ),
            ),
        };
        let release_page = match &status {
            Status::Newer(release) => Some(self_update::release_url(&release.tag)),
            _ => None,
        };
        let version_buttons = {
            let check = self.app.clone();
            let install = self.app.clone();
            h_flex()
                .gap_2()
                .when_some(release_page, |d, url| {
                    d.child(
                        Button::new("release-page")
                            .small()
                            .ghost()
                            .icon(IconName::ExternalLink)
                            .label(tr!("Release page", "Страница выпуска"))
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                })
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
        };
        let installed_note = if self_update::installed_copy() {
            tr!(
                "A new version is installed with its installer from GitHub, and the launcher starts again.",
                "Новая версия ставится её установщиком с GitHub, и лаунчер запускается снова."
            )
        } else {
            tr!(
                "This copy is not installed (portable or a build), so it only offers the release page.",
                "Эта копия не установлена (переносная или сборка), поэтому предлагает только страницу выпуска."
            )
        };
        let app = self.app.clone();
        let check_switch = Switch::new("check-updates")
            .checked(check_updates)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_check_updates(*on, cx))
                    .ok();
            });
        let app = self.app.clone();
        let check_game_switch = Switch::new("check-game-updates")
            .checked(state.prefs.check_game_updates)
            .on_click(move |on, _, cx| {
                app.update(cx, |app, cx| app.set_check_game_updates(*on, cx))
                    .ok();
            });
        let app = self.app.clone();
        let experimental_switch =
            Switch::new("experimental")
                .checked(experimental)
                .on_click(move |on, _, cx| {
                    app.update(cx, |app, cx| app.set_experimental(*on, cx)).ok();
                });

        vec![
            section(
                palette,
                crate::APP_NAME,
                vec![
                    row(
                        palette,
                        tr!("Check at start", "Проверять при запуске"),
                        Some(hint(
                            palette,
                            tr!(
                                "Once a day; nothing is downloaded until you install it",
                                "Раз в сутки; ничего не скачивается, пока вы не установите"
                            ),
                        )),
                        check_switch,
                    ),
                    row(
                        palette,
                        &tr!(
                            format!("Version {}", crate::VERSION),
                            format!("Версия {}", crate::VERSION)
                        ),
                        Some(status_hint),
                        version_buttons,
                    ),
                ],
            ),
            note(palette, installed_note),
            section(
                palette,
                "Quake Zero",
                vec![
                    row(
                        palette,
                        tr!("Check at start", "Проверять при запуске"),
                        Some(hint(
                            palette,
                            tr!(
                                "When off, new versions are looked for only when you open the Updates page",
                                "Если выключено, новые версии ищутся, только когда вы открываете страницу «Обновления»"
                            ),
                        )),
                        check_game_switch,
                    ),
                    row(
                        palette,
                        tr!("Experimental versions", "Экспериментальные версии"),
                        Some(hint(
                            palette,
                            tr!(
                                "Offer previews as updates too; the Updates page lists every version",
                                "Предлагать и предварительные версии; на странице «Обновления» видны все"
                            ),
                        )),
                        experimental_switch,
                    ),
                ],
            ),
        ]
    }
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let Some(app) = self.app.upgrade() else {
            return div();
        };
        let state = app.read(cx);
        let page = state.prefs.settings_page;
        let sections = match page {
            SettingsPage::Interface => self.interface_page(&palette, state, cx),
            SettingsPage::Notifications => self.notification_page(&palette, state, cx),
            SettingsPage::Game => self.game_page(&palette, state),
            SettingsPage::Rating => self.rating_page(&palette, state, cx),
            SettingsPage::Updates => self.updates_page(&palette, state),
        };
        let sidebar = self.sidebar(&palette, page, cx);

        div().child(
            h_flex()
                .w_full()
                .h(sc(HEIGHT))
                .items_start()
                .child(sidebar)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pl(sc(28.))
                        .pt(sc(18.))
                        .child(
                            // Clear of the dialog's cross in the corner.
                            div()
                                .pr(sc(48.))
                                .text_size(sc(20.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(palette.ink)
                                .child(page.title()),
                        )
                        .child(
                            div()
                                .pt(px(2.))
                                .pr(sc(28.))
                                .text_sm()
                                .text_color(palette.ink3)
                                .child(page.summary()),
                        )
                        .child(
                            v_flex()
                                .id("settings-page")
                                .flex_1()
                                .min_h_0()
                                .pr(sc(28.))
                                .pb(sc(18.))
                                .overflow_y_scrollbar()
                                .children(sections),
                        ),
                ),
        )
    }
}
