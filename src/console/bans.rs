//! A server-specific view, independent of the selected server and of the
//! connection state of its console.

use super::*;
use crate::rcon::bans::{Ban, fetch};
use gpui_kit::component::button::ButtonVariant;
use std::collections::HashMap;

impl QzApp {
    pub(crate) fn open_bans(
        &mut self,
        addr: SocketAddrV4,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mine) = self.my_server(addr) else {
            return;
        };
        let view = cx.new(|cx| BanView::new(mine, window, cx));
        view.update(cx, |view, cx| view.load(None, cx));
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr!("Banned players", "Забаненные игроки"))
                .width(sc(560.))
                .child(view.clone())
        });
    }
}

struct BanView {
    server: MyServer,
    names: HashMap<u64, String>,
    entries: Vec<Ban>,
    search: Entity<InputState>,
    _watch: Subscription,
    scroll: UniformListScrollHandle,
    loading: bool,
    error: Option<String>,
    removed: Option<u64>,
}

impl BanView {
    fn new(mine: &Mine, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!("Name or Steam ID", "Ник или Steam ID"))
        });
        let watch = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.scroll = UniformListScrollHandle::new();
                cx.notify();
            }
        });
        Self {
            server: mine.config.clone(),
            names: mine.session.known_names.clone(),
            entries: Vec::new(),
            search,
            _watch: watch,
            scroll: UniformListScrollHandle::new(),
            loading: false,
            error: None,
            removed: None,
        }
    }

    fn load(&mut self, lift: Option<Ban>, cx: &mut Context<Self>) {
        if self.loading || lift.is_some_and(|ban| !self.entries.contains(&ban)) {
            return;
        }
        self.loading = true;
        self.error = None;
        self.removed = None;
        self.entries.clear();
        let server = self.server.clone();
        cx.spawn(async move |this, cx| {
            let result = smol::unblock(move || fetch(server, lift)).await;
            this.update(cx, |view, cx| {
                view.loading = false;
                match result {
                    Ok(entries) => {
                        view.entries = entries;
                        view.removed = lift.map(|ban| ban.steam_id);
                    }
                    Err(error) => {
                        view.error = Some(if lift.is_some() {
                            tr!(
                                format!("Unban not confirmed. {error}"),
                                format!("Снятие бана не подтверждено. {error}")
                            )
                        } else {
                            error
                        });
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn confirm(&self, ban: Ban, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let addr = self.server.addr;
        let id = ban.steam_id;
        let player = self.names.get(&id).map_or_else(
            || format!("Steam ID {id}"),
            |name| format!("{name} (Steam ID {id})"),
        );
        window.open_alert_dialog(cx, move |alert, _, _| {
            let weak = weak.clone();
            alert
                .title(tr!("Lift this ban?", "Снять бан?"))
                .description(tr!(
                    format!("{player} will be able to join {addr} again."),
                    format!("Игрок {player} снова сможет зайти на сервер {addr}.")
                ))
                .confirm()
                .show_cancel(true)
                .ok_text(tr!("Unban", "Снять бан"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    weak.update(cx, |view, cx| view.load(Some(ban), cx)).ok();
                    true
                })
        });
    }

    fn row(&self, ban: Ban, palette: &Palette, cx: &Context<Self>) -> impl IntoElement + use<> {
        let id = ban.steam_id;
        h_flex()
            .h(sc(56.))
            .gap_3()
            .pr_3()
            .border_b_1()
            .border_color(palette.stroke)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when_some(self.names.get(&id), |column, name| {
                        column.child(div().truncate().child(name.clone()))
                    })
                    .child(div().text_color(palette.ink2).child(id.to_string())),
            )
            .child(div().text_color(palette.ink2).child(if ban.temporary {
                tr!("Until match end", "До конца матча")
            } else {
                tr!("Permanent", "Постоянный")
            }))
            .child(
                Button::new(("unban", id))
                    .small()
                    .label(tr!("Unban…", "Снять бан…"))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.confirm(ban, window, cx)),
                    ),
            )
    }
}

impl Render for BanView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let query = self.search.read(cx).value().trim().to_lowercase();
        let rows: Vec<_> = self
            .entries
            .iter()
            .copied()
            .filter(|ban| {
                query.is_empty()
                    || ban.steam_id.to_string().contains(&query)
                    || self
                        .names
                        .get(&ban.steam_id)
                        .is_some_and(|name| name.to_lowercase().contains(&query))
            })
            .collect();
        let count = rows.len();
        let total = self.entries.len();
        let scroll = self.scroll.clone();
        let body = if count > 0 {
            div()
                .relative()
                .w_full()
                .h(sc(300.).min(window.viewport_size().height * 0.45))
                .child(
                    uniform_list(
                        "ban-rows",
                        count,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            let palette = Palette::get(cx);
                            range
                                .filter_map(|i| rows.get(i).map(|&ban| this.row(ban, &palette, cx)))
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&scroll)
                    .size_full(),
                )
                .child(Scrollbar::vertical(&scroll))
        } else {
            let message = if self.loading {
                tr!("Loading bans…", "Загружаем список банов…")
            } else if let Some(error) = &self.error {
                error.as_str()
            } else if total == 0 {
                tr!("No banned players", "Забаненных игроков нет")
            } else {
                tr!("No matches", "Ничего не найдено")
            };
            div()
                .py_5()
                .text_center()
                .text_color(if self.error.is_some() {
                    palette.bad
                } else {
                    palette.ink2
                })
                .child(message.to_owned())
        };
        v_flex()
            .gap_2()
            .text_sm()
            .child(
                h_flex()
                    .gap_2()
                    .text_color(palette.ink2)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(strip_colors(&self.server.name)),
                    )
                    .child(self.server.addr.to_string()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Input::new(&self.search).small().cleanable(true)),
                    )
                    .when(total > 0, |row| row.child(format!("{count} / {total}")))
                    .child(
                        Button::new("reload-bans")
                            .ghost()
                            .small()
                            .icon(IconName::RefreshCw)
                            .loading(self.loading)
                            .disabled(self.loading)
                            .tooltip(tr!("Refresh bans", "Обновить список банов"))
                            .on_click(cx.listener(|this, _, _, cx| this.load(None, cx))),
                    ),
            )
            .when_some(self.removed, |view, id| {
                view.child(div().text_color(palette.good).child(tr!(
                    format!("{id} is no longer banned."),
                    format!("{id} больше нет в списке банов.")
                )))
            })
            .child(body)
    }
}
