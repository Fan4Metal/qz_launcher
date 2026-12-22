//! Shared command shortcuts for the full console and the server card.

use super::*;
use gpui_kit::component::popover::{Popover, PopoverState};

#[derive(Clone, Copy)]
enum Action {
    Save,
    Remove,
    Insert,
    Run,
}

impl QzApp {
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
                            popup.dismiss(window, cx);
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
                                    }
                                    Action::Insert => this.set_command(&line, window, cx),
                                    Action::Run => this.send_command(&line, cx),
                                }
                                this.console.focus_command = true;
                                cx.notify();
                            })
                            .ok();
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
                    .when(!draft.is_empty() && !saved, |d| {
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
