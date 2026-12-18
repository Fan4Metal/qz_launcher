//! About: the program, the author, the credits and where the settings are.
//! The language and the rest live in the settings dialog (`settings_view.rs`).

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::*;

use crate::licenses::{LicensesView, Part};
use crate::theme::{Palette, sc};

pub struct AboutView {
    icon: Arc<Image>,
}

impl AboutView {
    pub fn new(icon: Arc<Image>) -> Self {
        Self { icon }
    }
}

impl Render for AboutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let location = crate::settings::location();
        let settings = location
            .file
            .as_ref()
            .map(|f| f.display().to_string())
            .unwrap_or_else(|| "—".into());
        let place = if location.portable {
            tr!(
                "Settings are kept next to the program (portable)",
                "Настройки хранятся рядом с программой (портативно)"
            )
        } else {
            tr!(
                "Settings are kept in the user profile",
                "Настройки хранятся в профиле пользователя"
            )
        };
        let repo = env!("CARGO_PKG_REPOSITORY");
        v_flex()
            .gap_4()
            .items_center()
            .child(img(self.icon.clone()).size(px(72.)))
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(palette.ink)
                            .child(crate::FULL_NAME),
                    )
                    .child(div().text_sm().text_color(palette.ink3).child(tr!(
                        format!("Version {}", crate::VERSION),
                        format!("Версия {}", crate::VERSION)
                    )))
                    .child(div().text_sm().text_color(palette.ink2).text_center().child(tr!(
                        "A fast launcher for Quake Zero: servers, updates, demos and configs",
                        "Быстрый лаунчер Quake Zero: серверы, обновления, демки и конфиги"
                    ))),
            )
            .child(div().w_full().h(px(1.)).bg(palette.stroke))
            .child(
                v_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .text_color(palette.ink)
                            .child(tr!("Author: Fan4_Metal", "Автор: Fan4_Metal")),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new("homepage")
                                    .link()
                                    .small()
                                    .label(tr!("Homepage", "Сайт проекта"))
                                    .on_click(move |_, _, cx| cx.open_url(repo)),
                            )
                            .child(div().text_color(palette.ink3).child("·"))
                            .child(
                                Button::new("license")
                                    .link()
                                    .small()
                                    .label(tr!("MIT License", "Лицензия MIT"))
                                    .on_click(|_, window, cx| open_licenses(Part::Program, window, cx)),
                            )
                            .child(div().text_color(palette.ink3).child("·"))
                            .child(
                                Button::new("third-party")
                                    .link()
                                    .small()
                                    .label(tr!("Third-party licenses…", "Сторонние лицензии…"))
                                    .on_click(|_, window, cx| {
                                        open_licenses(Part::Overview, window, cx)
                                    }),
                            ),
                    )
                    // The GPL's terms, which the program as distributed is
                    // under for these texts.
                    .child(
                        Button::new("quakezero")
                            .link()
                            .xsmall()
                            .label(tr!(
                                "Help of the game's commands: Quake Zero (GNU GPL v2 or later)",
                                "Справка команд игры: Quake Zero (GNU GPL v2 или новее)"
                            ))
                            .on_click(|_, window, cx| open_licenses(Part::Gpl, window, cx)),
                    )
                    // DB-IP's licence (CC BY 4.0) asks for this credit.
                    .child(
                        Button::new("dbip")
                            .link()
                            .xsmall()
                            .label(tr!(
                                "Server countries: IP Geolocation by DB-IP (CC BY 4.0)",
                                "Страны серверов: IP Geolocation by DB-IP (CC BY 4.0)"
                            ))
                            .on_click(|_, _, cx| cx.open_url("https://db-ip.com")),
                    ),
            )
            .child(div().w_full().h(px(1.)).bg(palette.stroke))
            .child(
                v_flex()
                    .w_full()
                    .items_center()
                    .gap_1()
                    .child(div().text_xs().text_color(palette.ink3).child(place))
                    .child(
                        div()
                            .text_xs()
                            .text_color(palette.ink3)
                            .text_center()
                            .child(settings),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(palette.ink3)
                    .text_center()
                    .child(tr!(
                        "Provided without any warranty. Not affiliated with id Software or Bethesda",
                        "Предоставляется без каких-либо гарантий. Не связан с id Software и Bethesda"
                    )),
            )
    }
}

/// The licences over About, at `part`; closing them comes back to About.
fn open_licenses(part: Part, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| LicensesView::new(part, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .width(sc(crate::licenses::WIDTH))
            .p_0()
            .child(view.clone())
    });
}
