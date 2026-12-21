//! The menu of a player in the card of an own server: a message only they
//! see, mute, teams, kick and bans. The commands go through
//! `Session::order`, which finds the player's slot anew each time.

use std::cell::Cell;
use std::net::SocketAddrV4;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::QzApp;
use crate::rcon::orders::{Missed, Order, Outcome, SilenceUnit, Team};
use crate::servers::{Mode, strip_colors};
use crate::theme::{Palette, sc};

/// Limit both characters and the bytes left after the server adds its wrapper.
const MAX_MESSAGE: usize = 300;
const MAX_MESSAGE_BYTES: usize = 1022 - "print \"server whisper: ^2\n\"".len();
const DEFAULT_MESSAGE_COLOR: usize = 2;
/// The players are asked for again this long after one was moved or kicked.
const ASK_AGAIN: Duration = Duration::from_millis(1500);

/// The teams a player can be put in; all of them when the mode does not
/// tell (the server refuses the wrong ones).
fn teams(mode: Mode) -> &'static [Team] {
    use Team::*;
    match mode {
        Mode::Duel | Mode::FreeForAll | Mode::Race => &[Free, Spectators],
        Mode::InstaGib | Mode::Other => &[Red, Blue, Free, Spectators],
        _ => &[Red, Blue, Spectators],
    }
}

fn team_label(team: Team) -> &'static str {
    match team {
        Team::Red => tr!("The red team", "В красную команду"),
        Team::Blue => tr!("The blue team", "В синюю команду"),
        Team::Free => tr!("The game", "В игру"),
        Team::Spectators => tr!("The spectators", "В зрители"),
    }
}

/// What was sent, for the notification.
fn sent_text(order: &Order, name: &str, steam_id: &str) -> String {
    match order {
        Order::Tell { .. } => tr!(
            format!("Message sent to {name}"),
            format!("Сообщение отправлено: {name}")
        ),
        Order::Mute => tr!(
            format!("Mute sent: {name}"),
            format!("Отправлен мьют: {name}")
        ),
        Order::Unmute => tr!(
            format!("Unmute sent: {name}"),
            format!("Отправлено снятие мьюта: {name}")
        ),
        Order::Silence { .. } => tr!(
            format!("Silence requested for {name}. See RCON for the reply."),
            format!("Отправлен запрос на запрет общения для {name}. Ответ в RCON.")
        ),
        Order::Unsilence => tr!(
            format!("Unsilence requested for {name}. See RCON for the reply."),
            format!("Отправлен запрос на снятие запрета для {name}. Ответ в RCON.")
        ),
        Order::CheckSilence => tr!(
            format!("Checking {name} in the RCON console…"),
            format!("Проверяем ограничение для {name} в консоли RCON…")
        ),
        Order::Put(_) => tr!(
            format!("Move sent: {name}"),
            format!("Отправлен перевод: {name}")
        ),
        Order::Kick => tr!(
            format!("Kick sent: {name}"),
            format!("Отправлен кик: {name}")
        ),
        Order::TempBan => tr!(
            format!("Kick until the match ends sent: {name}"),
            format!("Отправлен кик до конца матча: {name}")
        ),
        Order::Ban => tr!(
            format!("Ban sent: {name}. To lift it: unban {steam_id}"),
            format!("Отправлен бан: {name}. Снять его: unban {steam_id}")
        ),
        Order::CopyId => tr!(
            format!("Copied: {steam_id}"),
            format!("Скопировано: {steam_id}")
        ),
    }
}

fn missed_text(missed: Missed, name: &str) -> String {
    match missed {
        Missed::Gone => tr!(
            format!("{name} is not on the server any more; nothing was sent"),
            format!("{name} уже нет на сервере; ничего не отправлено")
        ),
        Missed::Several => tr!(
            format!("Several players are called {name}: use the console, with the slot"),
            format!("Игроков с именем {name} несколько: введите команду в консоли, со слотом")
        ),
        Missed::NoAnswer => tr!(
            "The server did not list its players; nothing was sent".into(),
            "Сервер не прислал список игроков; ничего не отправлено".into()
        ),
        Missed::NoConnection => tr!(
            "No connection to the server's RCON; nothing was sent".into(),
            "Нет соединения с RCON сервера; ничего не отправлено".into()
        ),
    }
}

/// Numeric Quake colour codes, in the order used by the game.
fn message_colors(
    selected: &Rc<Cell<usize>>,
    field: &Entity<InputState>,
    palette: &Palette,
) -> impl IntoElement + use<> {
    let colors = [
        (0x141414, tr!("Black", "Чёрный")),
        (0xf32929, tr!("Red", "Красный")),
        (0x30dc48, tr!("Green", "Зелёный")),
        (0xffdf24, tr!("Yellow", "Жёлтый")),
        (0x3366ff, tr!("Blue", "Синий")),
        (0x20e5eb, tr!("Cyan", "Голубой")),
        (0xf333ed, tr!("Magenta", "Пурпурный")),
        (0xffffff, tr!("White", "Белый")),
        (0xff8000, tr!("Orange", "Оранжевый")),
        (0x9999ff, tr!("Light blue", "Светло-синий")),
    ];
    let current = selected.get();
    h_flex()
        .gap(sc(4.))
        .child(
            div()
                .mr(sc(4.))
                .text_sm()
                .text_color(palette.ink2)
                .child(format!("{} ^{current}", tr!("Color", "Цвет"))),
        )
        .children(colors.into_iter().enumerate().map(|(code, (color, name))| {
            let selected = selected.clone();
            let field = field.clone();
            let tip = format!("{name} (^{code})");
            let ink = if matches!(code, 0 | 1 | 4) {
                0xffffff
            } else {
                0x141414
            };
            let outline = palette.ink;
            div()
                .id(("message-color", code))
                .size(sc(26.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(if current == code {
                    outline
                } else {
                    palette.stroke
                })
                .bg(rgb(color))
                .cursor_pointer()
                .hover(move |d| d.border_color(outline))
                .when(current == code, |d| {
                    d.child(
                        Icon::new(IconName::Check)
                            .size(sc(16.))
                            .text_color(rgb(ink)),
                    )
                })
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .on_click(move |_, window, cx| {
                    selected.set(code);
                    field.update(cx, |input, cx| input.focus(window, cx));
                    window.refresh();
                })
        }))
}

impl QzApp {
    /// The builder of the menu of the player called `name` (in colours).
    pub fn player_menu(
        &self,
        addr: SocketAddrV4,
        name: &str,
        mode: Mode,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + Clone + 'static + use<>
    {
        let weak = cx.entity().downgrade();
        let name = strip_colors(name).trim().to_owned();
        move |menu, window, cx| {
            let order = {
                let (weak, name) = (weak.clone(), name.clone());
                move |label: &'static str, order: Order| {
                    let (weak, name) = (weak.clone(), name.clone());
                    PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        weak.update(cx, |app, cx| {
                            app.order_player(addr, name.clone(), order.clone(), cx)
                        })
                        .ok();
                    })
                }
            };
            let ask = |label: &'static str,
                       run: fn(
                &mut QzApp,
                SocketAddrV4,
                String,
                &mut Window,
                &mut Context<QzApp>,
            )| {
                let (weak, name) = (weak.clone(), name.clone());
                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    weak.update(cx, |app, cx| run(app, addr, name.clone(), window, cx))
                        .ok();
                })
            };
            let put = order.clone();
            let silence = {
                let (weak, name) = (weak.clone(), name.clone());
                move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                    use SilenceUnit::*;
                    let durations = [
                        (tr!("5 minutes", "5 минут"), Some(5), Minutes),
                        (tr!("15 minutes", "15 минут"), Some(15), Minutes),
                        (tr!("1 hour", "1 час"), Some(1), Hours),
                        (tr!("24 hours", "24 часа"), Some(24), Hours),
                        (tr!("7 days", "7 дней"), Some(7), Days),
                        (tr!("Custom duration…", "Свой срок…"), None, Minutes),
                    ];
                    durations
                        .into_iter()
                        .fold(menu, |menu, (label, amount, unit)| {
                            let (weak, name) = (weak.clone(), name.clone());
                            menu.item(PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                weak.update(cx, |app, cx| {
                                    app.ask_silence(addr, name.clone(), amount, unit, window, cx)
                                })
                                .ok();
                            }))
                        })
                }
            };
            menu.label(name.clone())
                .item(
                    ask(
                        tr!("Write a message…", "Написать сообщение…"),
                        QzApp::open_message,
                    )
                    .icon(IconName::MessageSquare),
                )
                .separator()
                .item(order(tr!("Mute", "Заглушить (mute)"), Order::Mute).icon(IconName::MicOff))
                .item(
                    order(tr!("Unmute", "Вернуть голос (unmute)"), Order::Unmute)
                        .icon(IconName::Mic),
                )
                .submenu_with_icon(
                    Some(IconName::Clock.into()),
                    tr!("Silence", "Запретить общение"),
                    window,
                    cx,
                    silence,
                )
                .item(
                    order(tr!("Unsilence", "Снять запрет общения"), Order::Unsilence)
                        .icon(IconName::MessageSquare),
                )
                .item(
                    order(
                        tr!("Check silence", "Проверить ограничение"),
                        Order::CheckSilence,
                    )
                    .icon(IconName::Search),
                )
                .separator()
                .submenu_with_icon(
                    Some(IconName::ArrowLeftRight.into()),
                    tr!("Move to", "Перевести"),
                    window,
                    cx,
                    move |menu, _, _| {
                        teams(mode).iter().fold(menu, |menu, &team| {
                            menu.item(put(team_label(team), Order::Put(team)))
                        })
                    },
                )
                .separator()
                .item(order(tr!("Kick", "Кикнуть"), Order::Kick).icon(IconName::UserMinus))
                .item(
                    ask(
                        tr!("Kick until the match ends…", "Кикнуть до конца матча…"),
                        |app, addr, name, window, cx| {
                            app.ask_ban(addr, name, Order::TempBan, window, cx)
                        },
                    )
                    .icon(IconName::Clock),
                )
                .item(
                    ask(
                        tr!("Ban…", "Забанить…"),
                        |app, addr, name, window, cx| {
                            app.ask_ban(addr, name, Order::Ban, window, cx)
                        },
                    )
                    .icon(IconName::Ban)
                    .danger(),
                )
                .separator()
                .item(
                    order(
                        tr!("Copy the Steam ID", "Скопировать Steam ID"),
                        Order::CopyId,
                    )
                    .icon(IconName::Copy),
                )
        }
    }

    /// Tells how an order went; it is done when the server answered for
    /// its slot, whatever the game makes of the command.
    pub fn report_order(&mut self, addr: SocketAddrV4, outcome: Outcome, cx: &mut Context<Self>) {
        let Outcome {
            name,
            order,
            result,
        } = outcome;
        match result {
            Ok(player) => {
                if order == Order::CopyId {
                    cx.write_to_clipboard(ClipboardItem::new_string(player.steam_id.clone()));
                }
                self.notify_info(sent_text(&order, &name, &player.steam_id));
                if order.moves_players() {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(ASK_AGAIN).await;
                        this.update(cx, |app, cx| {
                            app.query_server(addr, cx);
                            cx.notify();
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            Err(missed) => self.notify_error(missed_text(missed, &name)),
        }
    }

    fn ask_silence(
        &mut self,
        addr: SocketAddrV4,
        name: String,
        amount: Option<u16>,
        unit: SilenceUnit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let duration = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Duration", "Срок"))
                .default_value(amount.map(|n| n.to_string()).unwrap_or_default())
        });
        let reason = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Reason (optional)", "Причина (необязательно)"))
        });
        let unit = Rc::new(Cell::new(unit));
        let error = Rc::new(Cell::new(None::<&'static str>));
        let weak = cx.entity().downgrade();
        let field = duration.clone();
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let (weak, name) = (weak.clone(), name.clone());
            let (duration, reason) = (field.clone(), reason.clone());
            let (unit, error) = (unit.clone(), error.clone());
            let palette = Palette::get(cx);
            let units = [
                (SilenceUnit::Minutes, tr!("Minutes", "Минуты")),
                (SilenceUnit::Hours, tr!("Hours", "Часы")),
                (SilenceUnit::Days, tr!("Days", "Дни")),
            ];
            let row = h_flex()
                .gap_1()
                .child(div().min_w_0().flex_1().mr_1().child(Input::new(&duration)))
                .children(units.into_iter().enumerate().map(|(i, (value, label))| {
                    let unit = unit.clone();
                    let button = Button::new(("silence-unit", i)).small().label(label);
                    let button = if value == unit.get() { button.primary() } else { button.outline() };
                    button.on_click(move |_, window, _| {
                        unit.set(value);
                        window.refresh();
                    })
                }));
            alert
                .width(sc(420.))
                .title(tr!(format!("Silence {name}"), format!("Запретить общение для {name}")))
                .child(
                    v_flex().gap_2()
                        .child(row)
                        .child(Input::new(&reason))
                        .when_some(error.get(), |d, text| {
                            d.child(div().text_sm().text_color(palette.bad).child(text))
                        })
                        .child(div().text_xs().text_color(palette.ink2).child(tr!(
                            "Requires the minqlx silence plugin. The restriction persists after reconnecting.",
                            "Нужен плагин silence для minqlx. Запрет сохранится при переподключении."
                        )))
                )
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Silence", "Запретить общение"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    match Order::silence(&duration.read(cx).value(), unit.get(), &reason.read(cx).value()) {
                        Ok(order) => {
                            weak.update(cx, |app, cx| app.order_player(addr, name.clone(), order, cx)).ok();
                            true
                        }
                        Err(text) => {
                            error.set(Some(text));
                            window.refresh();
                            false
                        }
                    }
                })
        });
        duration.update(cx, |input, cx| input.focus(window, cx));
    }

    fn ask_ban(
        &mut self,
        addr: SocketAddrV4,
        name: String,
        order: Order,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.entity().downgrade();
        let ban = order == Order::Ban;
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (weak, name, order) = (weak.clone(), name.clone(), order.clone());
            alert
                .title(if ban {
                    tr!(format!("Ban {name}?"), format!("Забанить игрока {name}?"))
                } else {
                    tr!(
                        format!("Kick {name} until the match ends?"),
                        format!("Кикнуть игрока {name} до конца матча?")
                    )
                })
                .description(if ban {
                    tr!(
                        "The server will not let them in again. The ban is lifted with unban and their Steam ID, which the console and listaccess show.",
                        "Сервер больше не пустит этого игрока. Бан снимается командой unban со Steam ID: его покажут консоль и команда listaccess."
                    )
                } else {
                    tr!(
                        "They can come back when the match is over.",
                        "Игрок сможет вернуться, когда матч закончится."
                    )
                })
                .confirm()
                .show_cancel(true)
                .ok_text(if ban {
                    tr!("Ban", "Забанить")
                } else {
                    tr!("Kick", "Кикнуть")
                })
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |app, cx| {
                        app.order_player(addr, name.clone(), order.clone(), cx)
                    })
                    .ok();
                    true
                })
        });
    }

    /// The dialog of a message to one player.
    fn open_message(
        &mut self,
        addr: SocketAddrV4,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Message", "Сообщение"))
                .validate(|text, _| {
                    text.len() <= MAX_MESSAGE_BYTES && text.chars().count() <= MAX_MESSAGE
                })
        });
        let color = Rc::new(Cell::new(DEFAULT_MESSAGE_COLOR));
        let to = name.clone();
        let enter = cx.subscribe_in(&input, window, {
            let color = color.clone();
            move |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.send_message(addr, to.clone(), color.get(), window, cx);
                }
            }
        });
        self.console.message = Some((input.clone(), enter));
        let weak = cx.entity().downgrade();
        let field = input.clone();
        window.open_dialog(cx, move |dialog, _, cx| {
            let palette = Palette::get(cx);
            let (weak, to) = (weak.clone(), name.clone());
            let color = color.clone();
            dialog
                .title(tr!(
                    format!("Message to {name}"),
                    format!("Сообщение для {name}")
                ))
                .width(sc(420.))
                .child(
                    v_flex()
                        .gap_2()
                        .child(Input::new(&field))
                        .child(message_colors(&color, &field, &palette))
                        .child(
                            div().text_xs().text_color(palette.ink3).child(tr!(
                                "Only this player sees it, as “server whisper: …”. They cannot answer it.",
                                "Его увидит только этот игрок, как «server whisper: …». Ответить на него нельзя."
                            )),
                        ),
                )
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("message-cancel")
                                .outline()
                                .label(tr!("Cancel", "Отмена"))
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("message-send")
                                .primary()
                                .label(tr!("Send", "Отправить"))
                                .on_click(move |_, window, cx| {
                                    weak.update(cx, |app, cx| {
                                        app.send_message(addr, to.clone(), color.get(), window, cx)
                                    })
                                    .ok();
                                }),
                        ),
                )
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    fn send_message(
        &mut self,
        addr: SocketAddrV4,
        name: String,
        color: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((input, _)) = &self.console.message else {
            return;
        };
        let text = input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.console.message = None;
        window.close_dialog(cx);
        self.order_player(addr, name, Order::Tell { color, text }, cx);
    }
}
