//! The search box of a text (the large RCON console, the release notes): the
//! field, which match of how many, and the buttons of the previous match, the
//! next one and the end of the search.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Enter, Input, InputState};
use gpui_kit::component::{ActiveTheme, Disableable, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::theme::{Palette, sc};

/// Goes to the next match, or `back` to the previous one.
type Step = fn(&mut QzApp, back: bool, &mut Window, &mut Context<QzApp>);
type Close = fn(&mut QzApp, &mut Window, &mut Context<QzApp>);

/// `counter`: the number of the current match, from 1, and of all.
pub fn find_bar(
    id: &'static str,
    input: &Entity<InputState>,
    counter: (usize, usize),
    step: Step,
    close: Close,
    palette: &Palette,
    cx: &mut Context<QzApp>,
) -> Stateful<Div> {
    let (index, total) = counter;
    let searching = !input.read(cx).value().is_empty();
    h_flex()
        .id(id)
        .w(sc(300.))
        .p_1p5()
        .gap_0p5()
        .rounded(px(7.))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .occlude()
        .capture_action(cx.listener(move |this, action: &Enter, window, cx| {
            step(this, action.shift, window, cx);
            cx.stop_propagation();
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(input).small().cleanable(true)),
        )
        .when(searching, |d| {
            d.child(
                div()
                    .flex_none()
                    .px_1()
                    .text_xs()
                    .text_color(if total == 0 {
                        palette.bad
                    } else {
                        palette.ink2
                    })
                    .child(format!("{index}/{total}")),
            )
        })
        .child(
            Button::new("find-prev")
                .xsmall()
                .ghost()
                .icon(IconName::ChevronUp)
                .tooltip(tr!("Previous (Shift+Enter)", "Предыдущее (Shift+Enter)"))
                .disabled(total == 0)
                .on_click(cx.listener(move |this, _, window, cx| step(this, true, window, cx))),
        )
        .child(
            Button::new("find-next")
                .xsmall()
                .ghost()
                .icon(IconName::ChevronDown)
                .tooltip(tr!("Next (Enter)", "Следующее (Enter)"))
                .disabled(total == 0)
                .on_click(cx.listener(move |this, _, window, cx| step(this, false, window, cx))),
        )
        .child(
            Button::new("find-close")
                .xsmall()
                .ghost()
                .icon(IconName::X)
                .tooltip(tr!("Close search (Esc)", "Закрыть поиск (Esc)"))
                .on_click(cx.listener(move |this, _, window, cx| close(this, window, cx))),
        )
}
