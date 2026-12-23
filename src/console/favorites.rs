//! Shared command shortcuts for the full console and the server card.

use super::*;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::popover::{Popover, PopoverState};

#[derive(Clone, Copy)]
enum Action {
    Save,
    Remove,
    Insert,
    Run,
}

/// Commands that stop the game on the server or throw players out: one
/// click on them is asked about. Also under minqlx's `!`.
const ASKED: [&str; 11] = [
    "quit",
    "killserver",
    "map",
    "devmap",
    "map_restart",
    "kick",
    "clientkick",
    "kickban",
    "ban",
    "tempban",
    "restart",
];

/// The words of each command in the line, minqlx's prefixes taken off.
fn commands_of(line: &str) -> impl Iterator<Item = Vec<&str>> {
    line.split(';').map(|part| {
        let mut words: Vec<&str> = part.split_whitespace().collect();
        if words.first().is_some_and(|w| w.eq_ignore_ascii_case("qlx")) {
            words.remove(0);
        }
        if let Some(first) = words.first_mut() {
            *first = first.trim_start_matches('!');
        }
        words
    })
}

fn is_asked(line: &str) -> bool {
    commands_of(line).any(|words| {
        words
            .first()
            .is_some_and(|w| ASKED.iter().any(|a| a.eq_ignore_ascii_case(w)))
    })
}

/// The line gives a password a value (`set g_password secret`). Such a line
/// is not kept, as the settings hold no passwords. Asking for the value or
/// emptying it is fine.
fn holds_password(line: &str) -> bool {
    commands_of(line).any(|words| {
        let name = words
            .iter()
            .take(2)
            .position(|w| w.to_ascii_lowercase().contains("password"));
        name.is_some_and(|i| {
            words[i + 1..]
                .iter()
                .any(|w| !w.trim_matches('"').is_empty())
        })
    })
}

impl QzApp {
    fn ask_run_command(&self, line: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.selected_server else {
            return;
        };
        let weak = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (weak, line) = (weak.clone(), line.clone());
            alert
                .title(tr!("Run this command?", "Выполнить команду?"))
                .description(tr!(
                    format!("“{line}” will be sent to {server}."),
                    format!("Команда «{line}» будет отправлена на {server}.")
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Run", "Выполнить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |this, cx| {
                        if this.selected_server == Some(server) {
                            this.send_command(&line, cx);
                            this.console.focus_command = true;
                        }
                    })
                    .ok();
                    true
                })
        });
    }

    pub(super) fn command_favorites(&self, cx: &Context<Self>) -> Popover {
        let app = cx.entity().downgrade();
        let input = self.console.command.read(cx).value();
        let saved = self
            .prefs
            .favorite_commands
            .iter()
            .any(|cmd| cmd == input.trim());
        Popover::new("rcon-favorites")
            .anchor(Anchor::BottomRight)
            .trigger(
                Button::new("rcon-star")
                    .xsmall()
                    .ghost()
                    .icon(if saved {
                        IconName::StarFill
                    } else {
                        IconName::Star
                    })
                    .tooltip(tr!("Favourite commands", "Избранные команды")),
            )
            .content(move |_, _, cx| {
                let Some(handle) = app.upgrade() else {
                    return v_flex();
                };
                let this = handle.read(cx);
                let server = this.selected_server;
                let palette = Palette::get(cx);
                let input = this.console.command.read(cx).value();
                let draft = input.trim();
                let commands = &this.prefs.favorite_commands;
                let saved = commands.iter().any(|cmd| cmd == draft);
                let action = |kind: Action, command: &str| {
                    let line = command.to_owned();
                    let app = app.clone();
                    cx.listener(
                        move |popup: &mut PopoverState, _: &ClickEvent, window, cx| {
                            // Several may be removed in a row.
                            if !matches!(kind, Action::Remove) {
                                popup.dismiss(window, cx);
                            }
                            app.update(cx, |this, cx| {
                                if server.is_none() || this.selected_server != server {
                                    return;
                                }
                                match kind {
                                    Action::Save => {
                                        this.prefs.add_favorite_command(&line);
                                        this.prefs.save();
                                    }
                                    Action::Remove => {
                                        this.prefs.favorite_commands.retain(|cmd| cmd != &line);
                                        this.prefs.save();
                                        cx.notify();
                                        return;
                                    }
                                    Action::Insert => this.set_command(&line, window, cx),
                                    Action::Run if is_asked(&line) => {
                                        // The dialog takes the focus.
                                        this.ask_run_command(line.clone(), window, cx);
                                        return;
                                    }
                                    Action::Run => this.send_command(&line, cx),
                                }
                                this.console.focus_command = true;
                                cx.notify();
                            })
                            .ok();
                            cx.notify();
                        },
                    )
                };
                let rows = commands.iter().enumerate().map(|(i, cmd)| {
                    let tip = cmd.clone();
                    h_flex()
                        .id(("favorite-command", i))
                        .flex_none()
                        .w_full()
                        .rounded(px(5.))
                        .px_1()
                        .h(sc(32.))
                        .gap_1()
                        .hover(|d| d.bg(palette.hover))
                        .child(
                            div()
                                .id(("insert-command", i))
                                .flex_1()
                                .min_w_0()
                                .pl_1()
                                .truncate()
                                .font_family(this.prefs.console_font.clone())
                                .cursor_pointer()
                                .tooltip(move |window, cx| {
                                    Tooltip::new(tr!(
                                        format!("Insert: {tip}"),
                                        format!("Вставить: {tip}")
                                    ))
                                    .build(window, cx)
                                })
                                .on_click(action(Action::Insert, cmd))
                                .child(cmd.clone()),
                        )
                        .child(
                            Button::new(("run-command", i))
                                .xsmall()
                                .ghost()
                                .icon(IconName::Play)
                                .tooltip(tr!(format!("Run: {cmd}"), format!("Выполнить: {cmd}")))
                                .on_click(action(Action::Run, cmd)),
                        )
                        .child(
                            Button::new(("remove-command", i))
                                .xsmall()
                                .ghost()
                                .icon(IconName::Trash)
                                .tooltip(tr!("Remove from favourites", "Убрать из избранного"))
                                .on_click(action(Action::Remove, cmd)),
                        )
                });
                v_flex()
                    .w(sc(318.))
                    .gap_2()
                    .text_sm()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(tr!("Favourite commands", "Избранные команды")),
                    )
                    .when(!commands.is_empty(), |d| {
                        d.child(
                            v_flex()
                                .id("rcon-favorite-list")
                                .max_h(sc(256.))
                                .overflow_y_scroll()
                                .children(rows),
                        )
                    })
                    .when(draft.is_empty(), |d| {
                        d.child(div().text_xs().text_color(palette.ink2).child(tr!(
                            "Type a command and click the star to save it.",
                            "Введите команду и нажмите на звезду, чтобы сохранить её."
                        )))
                    })
                    .when(!saved && holds_password(draft), |d| {
                        d.child(div().text_xs().text_color(palette.ink2).child(tr!(
                            "Commands with a password are not saved: the settings are plain text.",
                            "Команды с паролем не сохраняются: настройки хранятся открытым текстом."
                        )))
                    })
                    .when(!draft.is_empty() && !saved && !holds_password(draft), |d| {
                        d.child(
                            Button::new("save-command")
                                .small()
                                .outline()
                                .icon(IconName::StarPlus)
                                .label(tr!("Save current command", "Сохранить текущую команду"))
                                .on_click(action(Action::Save, draft)),
                        )
                    })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{holds_password, is_asked};

    #[test]
    fn lines_that_set_a_password_are_told_from_those_that_read_it() {
        for line in [
            "g_password secret",
            "set g_password secret",
            "seta zmq_rcon_password \"a b\"",
            "status; SV_PrivatePassword x",
            "qlx !set g_password x",
        ] {
            assert!(holds_password(line), "{line}");
        }
        for line in ["", "status", "g_password", "set g_password \"\"", "!info 3"] {
            assert!(!holds_password(line), "{line}");
        }
    }

    #[test]
    fn commands_that_disturb_the_players_are_asked_about() {
        for line in [
            "quit",
            "Map campgrounds ca",
            "!kick 3",
            "qlx !ban 3",
            "status; kick x",
        ] {
            assert!(is_asked(line), "{line}");
        }
        for line in ["", "status", "say map", "!info 3", "mapname"] {
            assert!(!is_asked(line), "{line}");
        }
    }
}
