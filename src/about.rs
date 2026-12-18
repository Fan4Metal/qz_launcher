//! About: the program, the author, the credits and where the settings are.
//! The language and the rest live in the settings dialog (`settings_view.rs`).

use std::sync::Arc;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Sizable, h_flex, v_flex};
use gpui_kit::*;

use crate::theme::Palette;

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
                            .child(crate::APP_NAME),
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
                                Button::new("quakezero")
                                    .link()
                                    .small()
                                    .label("Quake Zero")
                                    .on_click(|_, _, cx| {
                                        cx.open_url("https://github.com/foressssst/quakezero")
                                    }),
                            ),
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
                        "Not affiliated with Quake Club, id Software or Bethesda",
                        "Не связан с Quake Club, id Software и Bethesda"
                    )),
            )
    }
}
