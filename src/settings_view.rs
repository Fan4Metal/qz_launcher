//! The Settings dialog: the interface language, the font size, the theme,
//! and the game's extra command line.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Selectable, Sizable, h_flex, v_flex};
use gpui_kit::*;

use crate::app::QzApp;
use crate::i18n::LangChoice;
use crate::theme::{self, Palette, ThemePref};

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

/// A row of the dialog: a caption over its controls, with a note under them.
fn row(palette: &Palette, caption: &str, note: Option<&str>, controls: impl IntoElement) -> Div {
    v_flex()
        .gap_1p5()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink)
                .child(caption.to_owned()),
        )
        .child(controls)
        .children(note.map(|n| div().text_xs().text_color(palette.ink3).child(n.to_owned())))
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let Some(app) = self.app.upgrade() else {
            return div();
        };
        let prefs = &app.read(cx).prefs;
        let (lang, theme_pref) = (prefs.lang(), prefs.theme());
        let font = theme::font_size();

        let pick = |b: Button, on: bool| if on { b.primary() } else { b.outline() };

        let languages = LangChoice::ALL.map(|choice| {
            let app = self.app.clone();
            pick(
                Button::new(choice.name())
                    .small()
                    .selected(choice == lang)
                    .label(choice.label()),
                choice == lang,
            )
            .on_click(cx.listener(move |_, _, _, cx| {
                app.update(cx, |app, cx| app.set_language(choice, cx)).ok();
                cx.notify();
            }))
        });

        let sizes = theme::FONT_SIZES.map(|size| {
            let app = self.app.clone();
            pick(
                Button::new(SharedString::from(format!("font-{size}")))
                    .small()
                    .selected(size == font)
                    .label(size.to_string()),
                size == font,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                app.update(cx, |app, cx| app.set_font_size(size, window, cx))
                    .ok();
                cx.notify();
            }))
        });

        let themes = [
            (ThemePref::System, tr!("As in Windows", "Как в Windows")),
            (ThemePref::Light, tr!("Light", "Светлая")),
            (ThemePref::Dark, tr!("Dark", "Тёмная")),
        ]
        .map(|(pref, label)| {
            let app = self.app.clone();
            pick(
                Button::new(SharedString::from(format!("theme-{}", pref.name())))
                    .small()
                    .selected(pref == theme_pref)
                    .label(label),
                pref == theme_pref,
            )
            .on_click(cx.listener(move |_, _, window, cx| {
                app.update(cx, |app, cx| app.set_theme(pref, window, cx))
                    .ok();
                cx.notify();
            }))
        });

        v_flex()
            .gap_5()
            .child(row(
                &palette,
                tr!("Interface language", "Язык интерфейса"),
                None,
                h_flex().gap_2().flex_wrap().children(languages),
            ))
            .child(row(
                &palette,
                tr!("Font size", "Размер шрифта"),
                Some(&tr!(
                    format!("{} by default", theme::DEFAULT_FONT),
                    format!("По умолчанию {}", theme::DEFAULT_FONT)
                )),
                h_flex().gap_2().flex_wrap().children(sizes),
            ))
            .child(row(
                &palette,
                tr!("Theme", "Тема"),
                None,
                h_flex().gap_2().flex_wrap().children(themes),
            ))
            .child(row(
                &palette,
                tr!("Game command line", "Командная строка игры"),
                Some(tr!(
                    "Added to every start of the game, before the launcher's own commands",
                    "Добавляется к каждому запуску игры, перед командами лаунчера"
                )),
                Input::new(&self.args).small(),
            ))
    }
}
