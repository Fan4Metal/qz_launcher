//! The Servers page: Steam's list of Quake Live servers with the
//! favourites, a search, mode chips and filters, a sortable list, and the
//! selected server's card with its players and the Connect button.

mod alerts;
pub(crate) use alerts::WatchTask;
mod folders;

use std::collections::{HashMap, HashSet};
use std::net::SocketAddrV4;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Load, Msg, QzApp, ServerTab};
use crate::flags;
use crate::geo::Country;
use crate::servers::{self, Mode, Server, SortKey, Source, play_time};
use crate::settings::{FolderOrder, GameClient};
use crate::steam;
use crate::theme::{self, Palette, q_mark, sc};

const ROW_HEIGHT: f32 = 38.;
/// The server card's width, at 14 px (see `theme::sc`).
const CARD_WIDTH: f32 = 330.;
const PING_LIMITS: [u32; 6] = [25, 50, 75, 80, 100, 125];

fn ping_limit_label(ms: u32) -> String {
    tr!(format!("Ping ≤ {ms} ms"), format!("Пинг ≤ {ms} мс"))
}

fn ping_limit_menu(mut menu: PopupMenu, current: Option<u32>, app: WeakEntity<QzApp>) -> PopupMenu {
    let choice = |label: String, limit: Option<u32>| {
        let app = app.clone();
        PopupMenuItem::new(label)
            .checked(current == limit)
            .on_click(move |_, _, cx| {
                app.update(cx, |this, cx| this.set_filters(|f| f.max_ping = limit, cx))
                    .ok();
            })
    };
    menu = menu
        .item(choice(tr!("No limit", "Без ограничения").into(), None))
        .separator();
    for ms in PING_LIMITS {
        menu = menu.item(choice(
            tr!(format!("{ms} ms"), format!("{ms} мс")),
            Some(ms),
        ));
    }
    menu.separator().item(
        PopupMenuItem::new(tr!("Custom limit…", "Свой предел…"))
            .checked(current.is_some_and(|ms| !PING_LIMITS.contains(&ms)))
            .on_click(move |_, window, cx| {
                app.update(cx, |this, cx| this.edit_ping_limit(window, cx))
                    .ok();
            }),
    )
}

/// A name in Quake's colours, on one line.
pub fn quake_text(text: &str, palette: &Palette) -> StyledText {
    let (plain, runs) = theme::quake_runs(text, palette);
    StyledText::new(plain).with_highlights(runs.into_iter().map(|(range, color)| {
        (
            range,
            HighlightStyle {
                color: Some(color),
                ..Default::default()
            },
        )
    }))
}

impl QzApp {
    /// Saved lists can be refreshed directly without asking Steam.
    pub fn refresh_tab(&mut self, cx: &mut Context<Self>) {
        match self.prefs.active_server_tab() {
            ServerTab::All => self.refresh_servers(cx),
            ServerTab::Favorites => self.ask_directly(self.favorites.iter().copied().collect()),
            ServerTab::Watched => {
                self.ask_directly(self.prefs.server_watches.keys().copied().collect())
            }
            ServerTab::Mine => {
                let mine = self.console.mine.iter().map(|m| m.config.addr);
                self.ask_directly(mine.collect());
            }
            ServerTab::Recent => {
                self.ask_directly(self.prefs.recent_servers.iter().copied().collect())
            }
            ServerTab::Folder(i) => {
                self.ask_directly(
                    self.prefs.server_folders[i]
                        .servers
                        .iter()
                        .copied()
                        .collect(),
                );
            }
        }
        cx.notify();
    }

    /// Asks Steam for the list again, and saved servers directly.
    pub fn refresh_servers(&mut self, cx: &mut Context<Self>) {
        if self.steam == Load::Loading {
            return;
        }
        self.steam_generation += 1;
        self.steam = Load::Loading;
        self.steam_fresh = true;
        let generation = self.steam_generation;
        self.work(move |tx| {
            steam::query(steam::List::Internet, |event| {
                let _ = tx.send_blocking(Msg::Steam(generation, event));
            });
        });
        self.query_saved_servers();
        cx.notify();
    }

    fn saved_addresses(&self) -> HashSet<SocketAddrV4> {
        let mine = self.console.mine.iter().map(|m| m.config.addr);
        self.favorites
            .iter()
            .copied()
            .chain(mine)
            .chain(self.prefs.folder_servers())
            .chain(self.prefs.recent_servers.iter().copied())
            .collect()
    }

    pub fn query_saved_servers(&mut self) {
        self.ask_directly(self.saved_addresses());
    }

    /// Queries servers over A2S, each on its own thread (they are few),
    /// but those that have not answered the last query yet.
    fn ask_directly(&mut self, servers: HashSet<SocketAddrV4>) {
        for addr in servers {
            if !self.asking.insert(addr) {
                continue;
            }
            let query = self
                .servers
                .iter()
                .find(|s| s.addr == addr)
                .map(|s| s.query_addr())
                .unwrap_or(addr.into());
            self.work(move |tx| {
                let _ = tx.send_blocking(Msg::Direct(addr, crate::a2s::checked_info(query)));
            });
        }
    }

    /// Takes a server or the end of Steam's list; `true` when the list changed.
    pub fn take_steam(&mut self, event: steam::Event) -> bool {
        match event {
            steam::Event::Server(server) => {
                if std::mem::take(&mut self.steam_fresh) {
                    // Keep the names of saved servers even if Steam omits them.
                    let saved = self.saved_addresses();
                    self.servers.retain(|s| {
                        s.source != Source::Steam
                            || saved.contains(&s.addr)
                            || self.prefs.server_watches.contains_key(&s.addr)
                    });
                }
                // One of those asked directly has answered already: its bots
                // are checked, Steam's number of them is not.
                let direct = !self.asking.contains(&server.addr)
                    && (self.favorites.contains(&server.addr)
                        || self
                            .prefs
                            .server_folders
                            .iter()
                            .any(|f| f.servers.contains(&server.addr))
                        || self.prefs.server_watches.contains_key(&server.addr)
                        || self.prefs.recent_servers.contains(&server.addr)
                        || self.my_server(server.addr).is_some());
                match self.servers.iter_mut().find(|s| s.addr == server.addr) {
                    Some(known) if direct && known.ping.is_some() => {
                        known.source = Source::Steam;
                        known.query_port = server.query_port;
                    }
                    Some(known) => *known = server,
                    None => self.servers.push(server),
                }
                true
            }
            steam::Event::Done { count } => {
                log::info!("steam: {count} servers");
                self.steam = Load::Ready;
                self.steam_at = Some(std::time::Instant::now());
                false
            }
            steam::Event::Failed(error) => {
                self.steam = Load::Failed(error);
                false
            }
        }
    }

    pub fn take_direct(
        &mut self,
        addr: SocketAddrV4,
        result: Result<(crate::a2s::Info, u32), String>,
    ) -> bool {
        self.asking.remove(&addr);
        let index = match self.servers.iter().position(|s| s.addr == addr) {
            Some(i) => i,
            None => {
                self.servers.push(Server::placeholder(addr));
                self.servers.len() - 1
            }
        };
        match result {
            Ok((info, ping)) => {
                self.servers[index].apply_info(&info, ping);
                self.note_my_name(addr, &info.name);
            }
            Err(e) => {
                log::debug!("{addr}: {e}");
                // Unreachable: no ping; the name stays when it was known.
                self.servers[index].ping = None;
            }
        }
        true
    }

    /// Recomputes the rows shown: tab, filter, order.
    pub fn rebuild_servers(&mut self) {
        let favorites = &self.favorites;
        let mine = &self.console.mine;
        let tab = self.prefs.active_server_tab();
        // Only the search applies to saved lists.
        let search = servers::Filter {
            search: self.filter.search.clone(),
            ..Default::default()
        };
        // The lists with an order of their own.
        let listed = match tab {
            ServerTab::Folder(i) => Some(&self.prefs.server_folders[i].servers),
            ServerTab::Recent => Some(&self.prefs.recent_servers),
            _ => None,
        };
        let rows: Vec<usize> = if let Some(listed) = listed {
            let indices: HashMap<_, _> = self
                .servers
                .iter()
                .enumerate()
                .map(|(ix, s)| (s.addr, ix))
                .collect();
            listed
                .iter()
                .filter_map(|addr| indices.get(addr).copied())
                .filter(|&ix| search.accepts(&self.servers[ix]))
                .collect()
        } else {
            self.servers
                .iter()
                .enumerate()
                .filter(|(_, s)| match tab {
                    ServerTab::All => self.filter.accepts(s),
                    ServerTab::Favorites => favorites.contains(&s.addr) && search.accepts(s),
                    ServerTab::Watched => {
                        self.prefs.server_watches.contains_key(&s.addr) && search.accepts(s)
                    }
                    ServerTab::Mine => {
                        mine.iter().any(|m| m.config.addr == s.addr) && search.accepts(s)
                    }
                    ServerTab::Folder(_) | ServerTab::Recent => unreachable!(),
                })
                .map(|(i, _)| i)
                .collect()
        };
        let Some((key, reverse)) = self.prefs.server_sort() else {
            self.shown = rows;
            return;
        };
        let mut ordered: Vec<Server> = rows.iter().map(|&i| self.servers[i].clone()).collect();
        servers::sort(&mut ordered, key, reverse);
        self.shown = ordered
            .iter()
            .filter_map(|o| self.servers.iter().position(|s| s.addr == o.addr))
            .collect();
    }

    fn set_sort(&mut self, key: SortKey, cx: &mut Context<Self>) {
        self.prefs.sort_servers_by(key);
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: ServerTab, cx: &mut Context<Self>) {
        self.prefs.server_tab = tab;
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }

    fn toggle_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.set_filters(
            |f| {
                if let Some(at) = f.modes.iter().position(|m| *m == mode) {
                    f.modes.remove(at);
                } else {
                    f.modes.push(mode);
                }
            },
            cx,
        );
    }

    /// Adds `country` to the filter or takes it out; `None` clears it.
    fn toggle_country(&mut self, country: Option<Country>, cx: &mut Context<Self>) {
        self.set_filters(
            |f| match country {
                None => f.countries.clear(),
                Some(c) => match f.countries.iter().position(|x| *x == c) {
                    Some(at) => {
                        f.countries.remove(at);
                    }
                    None => f.countries.push(c),
                },
            },
            cx,
        );
    }

    fn set_filters(&mut self, f: impl FnOnce(&mut servers::Filter), cx: &mut Context<Self>) {
        f(&mut self.filter);
        self.prefs.set_server_filters(&self.filter);
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }

    fn reset_server_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.filter.search.is_empty() {
            self.server_search
                .update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.set_filters(|f| *f = servers::Filter::default(), cx);
    }

    fn edit_ping_limit(&self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self
            .filter
            .max_ping
            .map(|n| n.to_string())
            .unwrap_or_default();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(value)
                .placeholder("80")
        });
        let field = input.clone();
        let weak = cx.entity().downgrade();
        let invalid = std::rc::Rc::new(std::cell::Cell::new(false));
        window.open_alert_dialog(cx, move |alert, _, cx| {
            let (field, weak, invalid) = (field.clone(), weak.clone(), invalid.clone());
            let palette = Palette::get(cx);
            alert
                .width(sc(320.))
                .title(tr!("Maximum ping", "Максимальный пинг"))
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().min_w_0().child(Input::new(&field)))
                                .child(tr!("ms", "мс")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(if invalid.get() {
                                    palette.bad
                                } else {
                                    palette.ink2
                                })
                                .child(tr!(
                                    "Enter a whole number from 1 to 125.",
                                    "Введите целое число от 1 до 125."
                                )),
                        ),
                )
                .confirm()
                .ok_text(tr!("Apply", "Применить"))
                .cancel_text(tr!("Cancel", "Отмена"))
                .on_ok(move |_, window, cx| {
                    let Some(ms) = field
                        .read(cx)
                        .value()
                        .trim()
                        .parse::<u32>()
                        .ok()
                        .filter(|ms| servers::Filter::PING_RANGE.contains(ms))
                    else {
                        invalid.set(true);
                        field.update(cx, |input, cx| input.focus(window, cx));
                        window.refresh();
                        return false;
                    };
                    weak.update(cx, |this, cx| {
                        this.set_filters(|f| f.max_ping = Some(ms), cx)
                    })
                    .ok();
                    true
                })
        });
        input.update(cx, |input, cx| input.focus(window, cx));
    }

    pub fn save_favorites(&mut self) {
        let mut list: Vec<String> = self.favorites.iter().map(|a| a.to_string()).collect();
        list.sort();
        self.prefs.favorites = list;
        self.prefs.save();
    }

    pub fn toggle_favorite(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        if !self.favorites.remove(&addr) {
            self.favorites.insert(addr);
        }
        self.save_favorites();
        self.rebuild_servers();
        cx.notify();
    }

    /// Remembers a server the game is sent to.
    pub fn note_recent(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        self.prefs.note_recent(addr);
        self.recent_changed(cx);
    }

    /// Takes `addr` off the recent servers; all of them without it.
    fn forget_recent(&mut self, addr: Option<SocketAddrV4>, cx: &mut Context<Self>) {
        self.prefs.forget_recent(addr);
        self.recent_changed(cx);
    }

    fn recent_changed(&mut self, cx: &mut Context<Self>) {
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }

    /// Shows the server's card and asks it for its players and its details,
    /// which its row in the list takes too.
    pub fn select_server(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        if self.selected_server != Some(addr) {
            self.selected_server = Some(addr);
            self.console.server_changed();
        }
        self.query_server(addr, cx);
        cx.notify();
    }

    /// Asks a server its details and players, an own one with its console
    /// connected also who only watches.
    pub fn query_server(&mut self, addr: SocketAddrV4, cx: &mut Context<Self>) {
        self.look_at_players(addr, cx);
        if !self.players_loading.contains(&addr) {
            self.players_loading.insert(addr);
            let query = self
                .servers
                .iter()
                .find(|s| s.addr == addr)
                .map(|s| s.query_addr())
                .unwrap_or(addr.into());
            self.work(move |tx| {
                let players = crate::a2s::players(query);
                let list = players.clone().unwrap_or_default();
                let _ = tx.send_blocking(Msg::Players(addr, players));
                match crate::a2s::info(query) {
                    Ok((info, ping)) => {
                        let info = info.with_bots_of(&list);
                        let _ = tx.send_blocking(Msg::Info(addr, info, ping));
                    }
                    // The row keeps what was known of the server.
                    Err(e) => log::debug!("{addr}: {e}"),
                }
            });
        }
    }

    /// Connects to the address in the search box, if there is one.
    pub fn connect_from_search(&mut self, cx: &mut Context<Self>) {
        let Some(addr) = servers::typed_addr(&self.filter.search) else {
            return;
        };
        if self.filter.search.to_lowercase().contains("password") {
            self.notify_info(tr!(
                "The password is not passed on: enter it in the game's console",
                "Пароль не передаётся: введите его в консоли игры"
            ));
        }
        self.play(Some(addr), cx);
    }

    fn add_server_from_search(&mut self, cx: &mut Context<Self>) {
        let text = self.filter.search.clone();
        match servers::typed_addr(&text) {
            Some(addr) => {
                if let ServerTab::Folder(i) = self.prefs.active_server_tab() {
                    self.prefs.server_folders[i].add(addr);
                    self.prefs.save();
                } else {
                    self.favorites.insert(addr);
                    self.prefs.server_tab = ServerTab::Favorites;
                    self.save_favorites();
                }
                self.ask_directly(HashSet::from([addr]));
                self.rebuild_servers();
            }
            None => self.notify_error(tr!(
                "Type the server's address (ip:port) in the search box, then add it",
                "Введите адрес сервера (ip:порт) в поле поиска, затем добавьте его"
            )),
        }
        cx.notify();
    }

    // Rendering.

    pub(crate) fn showing_full_console(&self) -> bool {
        self.console.full && self.my_selected().is_some()
    }

    pub fn render_servers(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let full = self.showing_full_console();
        let selected = self
            .selected_server
            .filter(|_| !full || self.prefs.console_server_card)
            .and_then(|a| self.servers.iter().find(|s| s.addr == a).cloned());
        // The list's width: the window less the side bar, the card and the
        // margins. Too narrow for every column, it drops the map and shows
        // the country by its flag alone, so the names keep their room.
        let mut list = window.viewport_size().width - sc(232.) - px(40.);
        if selected.is_some() {
            list -= sc(CARD_WIDTH) + px(12.);
        }
        self.servers_compact = list < sc(720.);
        self.servers_width = list;
        h_flex()
            .size_full()
            .gap_3()
            .child(match full {
                true => self.render_full_console(palette, window, cx),
                false => self.render_server_list(palette, cx).into_any_element(),
            })
            .children(selected.map(|s| self.render_server_card(s, palette, window, cx)))
    }

    /// How many servers of the tab have not answered yet.
    fn asking_shown(&self) -> usize {
        self.asking
            .iter()
            .filter(|&addr| match self.prefs.active_server_tab() {
                ServerTab::All => true,
                ServerTab::Favorites => self.favorites.contains(addr),
                ServerTab::Watched => self.prefs.server_watches.contains_key(addr),
                ServerTab::Mine => self.my_server(*addr).is_some(),
                ServerTab::Recent => self.prefs.recent_servers.contains(addr),
                ServerTab::Folder(i) => self.prefs.server_folders[i].servers.contains(addr),
            })
            .count()
    }

    fn render_server_list(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = self.servers.len();
        let favorites = self.favorites.len();
        let watched = self.prefs.server_watches.len();
        let typed = servers::typed_addr(&self.filter.search);
        let recent = self.prefs.recent_servers.len();
        let mine = self.console.mine.len();
        let compact = self.servers_compact;
        let tab = self.prefs.active_server_tab();
        let loading = match tab {
            ServerTab::All => self.steam == Load::Loading,
            _ => self.asking_shown() > 0,
        };
        let players: u32 = self.servers.iter().map(Server::humans).sum();

        let tab_button = |id: &'static str, label: String, t: ServerTab, cx: &mut Context<Self>| {
            let b = Button::new(id).small().label(label);
            let b = if tab == t { b.primary() } else { b.ghost() };
            b.on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx)))
        };

        // The modes and how many servers have players in each.
        let mut counts = std::collections::HashMap::new();
        for s in &self.servers {
            if s.humans() > 0 {
                *counts.entry(s.mode().group()).or_insert(0u32) += 1;
            }
        }
        let mut chips: Vec<AnyElement> = Mode::FILTER
            .iter()
            .map(|&mode| {
                let on = self.filter.modes.contains(&mode);
                let color = palette.mode(mode);
                let active = counts.get(&mode).copied().unwrap_or(0);
                h_flex()
                    .id(SharedString::from(format!("chip-{}", mode.short())))
                    .h(px(26.))
                    .px_2p5()
                    .gap_1p5()
                    .rounded_full()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .border_1()
                    .when(on, |d| {
                        d.bg(palette.tint(color))
                            .border_color(color)
                            .text_color(color)
                    })
                    .when(!on, |d| {
                        d.border_color(palette.stroke)
                            .text_color(palette.ink2)
                            .hover(|d| d.bg(palette.hover))
                    })
                    .child(div().size(px(6.)).rounded_full().bg(color))
                    .child(if mode == Mode::Other {
                        tr!("Other", "Другие").to_owned()
                    } else {
                        mode.short().to_owned()
                    })
                    .when(active > 0, |d| {
                        d.child(div().text_color(palette.ink3).child(active.to_string()))
                    })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(mode.label()).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_mode(mode, cx)))
                    .into_any_element()
            })
            .collect();

        if let Some(ms) = self.filter.max_ping {
            chips.push(
                h_flex()
                    .id("clear-ping-limit")
                    .h(px(26.))
                    .px_2p5()
                    .gap_1()
                    .rounded_full()
                    .cursor_pointer()
                    .text_xs()
                    .border_1()
                    .border_color(palette.accent)
                    .bg(palette.tint(palette.accent))
                    .text_color(palette.accent)
                    .child(ping_limit_label(ms))
                    .child(Icon::new(IconName::X).size(sc(12.)))
                    .on_click(
                        cx.listener(|this, _, _, cx| this.set_filters(|f| f.max_ping = None, cx)),
                    )
                    .into_any_element(),
            );
        }
        let country_row = self.render_country_row(palette, cx);

        let filter = self.filter.clone();
        let weak = cx.entity().downgrade();
        let flags = Button::new("filters")
            .small()
            .ghost()
            .icon(IconName::SlidersHorizontal)
            .tooltip(tr!("Filters", "Фильтры"))
            .dropdown_menu(move |menu, window, cx| {
                let item = |label: &'static str, checked: bool, f: fn(&mut servers::Filter)| {
                    let w = weak.clone();
                    PopupMenuItem::new(label)
                        .checked(checked)
                        .on_click(move |_, _, cx| {
                            w.update(cx, |this, cx| this.set_filters(f, cx)).ok();
                        })
                };
                menu.item(item(
                    tr!("Hide empty servers", "Скрывать пустые"),
                    filter.hide_empty,
                    |f| f.hide_empty = !f.hide_empty,
                ))
                .item(item(
                    tr!("Hide full servers", "Скрывать заполненные"),
                    filter.hide_full,
                    |f| f.hide_full = !f.hide_full,
                ))
                .item(item(
                    tr!("Hide servers with a password", "Скрывать с паролем"),
                    filter.hide_password,
                    |f| f.hide_password = !f.hide_password,
                ))
                .when(tab == ServerTab::All, |menu| {
                    let app = weak.clone();
                    let current = filter.max_ping;
                    let label = current
                        .map(ping_limit_label)
                        .unwrap_or_else(|| tr!("Maximum ping", "Максимальный пинг").to_owned());
                    menu.separator()
                        .submenu(label, window, cx, move |menu, _, _| {
                            ping_limit_menu(menu, current, app.clone())
                        })
                })
            });

        let toolbar = v_flex()
            .gap_2p5()
            .px_3()
            .pt_3()
            .child(
                // The search and the buttons go under the tabs in a narrow list.
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_1()
                            .p_0p5()
                            .rounded(px(7.))
                            .bg(palette.hover)
                            .child(tab_button(
                                "tab-all",
                                tr!(format!("All {all}"), format!("Все {all}")),
                                ServerTab::All,
                                cx,
                            ))
                            .child(tab_button(
                                "tab-fav",
                                tr!(
                                    format!("Favourites {favorites}"),
                                    format!("Избранное {favorites}")
                                ),
                                ServerTab::Favorites,
                                cx,
                            ))
                            .when(self.prefs.show_my_servers, |d| d.child(tab_button(
                                "tab-mine",
                                if compact {
                                    tr!(format!("Mine {mine}"), format!("Мои {mine}"))
                                } else {
                                    tr!(format!("My servers {mine}"), format!("Мои серверы {mine}"))
                                },
                                ServerTab::Mine,
                                cx,
                            )))
                            .when(self.prefs.has_recent_tab(), |d| d.child(
                                tab_button("tab-recent", recent.to_string(), ServerTab::Recent, cx)
                                    .icon(IconName::Clock)
                                    .tooltip(tr!("Recent servers", "Недавние серверы")),
                            ))
                            .when(watched > 0, |d| d.child(
                                tab_button("tab-watched", watched.to_string(), ServerTab::Watched, cx)
                                    .icon(IconName::Bell)
                                    .tooltip(tr!("Watched servers", "Отслеживаемые серверы")),
                            )),
                    )
                    .child(
                        h_flex()
                            // Wrap before the buttons crowd out the search hint.
                            .flex_auto()
                            .flex_basis(sc(326.))
                            .min_w_0()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().max_w(sc(360.)).mr_auto().child(
                                    Input::new(&self.server_search)
                                        .small()
                                        .prefix(
                                            Icon::new(IconName::Search)
                                                .size(px(14.))
                                                .text_color(palette.ink3),
                                        )
                                        .cleanable(true)
                                        .when_some(typed, |d, addr| {
                                            d.suffix(
                                                Button::new("connect-typed")
                                                    .primary()
                                                    .xsmall()
                                                    .icon(IconName::Play)
                                                    .tooltip(tr!(
                                                        format!("Connect to {addr} (Enter)"),
                                                        format!("Подключиться к {addr} (Enter)")
                                                    ))
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.connect_from_search(cx)
                                                    })),
                                            )
                                        }),
                                ),
                            )
                            .when(tab != ServerTab::Watched, |d| d.child(if tab == ServerTab::Mine {
                                Button::new("add-mine")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Plus)
                                    .tooltip(tr!(
                                        "Add a server of your own",
                                        "Добавить свой сервер"
                                    ))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_server_form(None, window, cx)
                                    }))
                            } else {
                                Button::new("add-server-address")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Plus)
                                    .tooltip(if matches!(tab, ServerTab::Folder(_)) {
                                        tr!(
                                            "Add the address in the search box to this folder",
                                            "Добавить адрес из поля поиска в эту папку"
                                        )
                                    } else {
                                        tr!(
                                            "Add the address typed in the search box to the favourites",
                                            "Добавить адрес из поля поиска в избранное"
                                        )
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_server_from_search(cx)
                                    }))
                            }))
                            .child(flags)
                            .child(
                                Button::new("reset-server-filters")
                                    .small()
                                    .ghost()
                                    .icon(IconName::FunnelX)
                                    .tooltip(tr!(
                                        "Reset all filters and search",
                                        "Сбросить все фильтры и поиск"
                                    ))
                                    .disabled(self.filter == servers::Filter::default())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.reset_server_filters(window, cx);
                                    })),
                            )
                            .child(
                                Button::new("refresh-servers")
                                    .small()
                                    .ghost()
                                    .icon(IconName::RefreshCw)
                                    .loading(loading)
                                    .tooltip(match tab {
                                        ServerTab::All => {
                                            tr!(
                                                "Refresh all servers (F5)",
                                                "Обновить все серверы (F5)"
                                            )
                                        }
                                        ServerTab::Favorites => {
                                            tr!(
                                                "Refresh the favourites (F5)",
                                                "Обновить избранное (F5)"
                                            )
                                        }
                                        ServerTab::Mine => {
                                            tr!(
                                                "Refresh my servers (F5)",
                                                "Обновить мои серверы (F5)"
                                            )
                                        }
                                        ServerTab::Folder(_) => tr!("Refresh this folder (F5)", "Обновить папку (F5)"),
                                        ServerTab::Recent => tr!("Refresh the recent servers (F5)", "Обновить недавние серверы (F5)"),
                                        ServerTab::Watched => tr!("Refresh watched servers (F5)", "Обновить отслеживаемые серверы (F5)"),
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh_tab(cx))),
                            ),
                    ),
            )
            .when(tab == ServerTab::All, |d| {
                d.child(h_flex().gap_1p5().flex_wrap().children(chips))
                    .child(country_row)
            });

        let header = self.render_header_row(palette, cx);
        let count = self.shown.len();
        let list: AnyElement = if count == 0 {
            self.render_empty_list(palette, cx).into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "servers",
                        count,
                        cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                            let palette = Palette::get(cx);
                            range
                                .filter_map(|i| {
                                    let index = *this.shown.get(i)?;
                                    let server = this.servers.get(index)?.clone();
                                    Some(this.render_server_row(i, server, &palette, cx))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.server_scroll)
                    .size_full()
                    .px_1p5(),
                )
                .child(Scrollbar::vertical(&self.server_scroll))
                .into_any_element()
        };

        let steam = (tab == ServerTab::All).then_some(&self.steam);
        let status = match steam.unwrap_or(&Load::Ready) {
            Load::Loading => tr!(
                format!("Asking Steam… {all} servers so far"),
                format!("Запрос к Steam… пока {all} серверов")
            ),
            Load::Failed(e) => tr!(
                format!("Steam's list is unavailable: {e}"),
                format!("Список Steam недоступен: {e}")
            ),
            Load::Idle => tr!(
                format!("Steam was not asked yet, F5 loads every server · {count} shown"),
                format!("Steam ещё не опрошен, F5 загрузит все серверы · показано {count}")
            ),
            Load::Ready if steam.is_none() => {
                let total = match tab {
                    ServerTab::Favorites => favorites,
                    ServerTab::Watched => watched,
                    ServerTab::Recent => recent,
                    ServerTab::Folder(i) => self.prefs.server_folders[i].servers.len(),
                    _ => mine,
                };
                let left = self.asking_shown();
                let players: u32 = self
                    .shown
                    .iter()
                    .filter_map(|&i| self.servers.get(i))
                    .map(Server::humans)
                    .sum();
                let shown = if count == total {
                    String::new()
                } else {
                    tr!(format!(" · {count} shown"), format!(" · показано {count}"))
                };
                if left > 0 {
                    tr!(
                        format!("Asking the servers… {left} left"),
                        format!("Опрос серверов… осталось {left}")
                    )
                } else {
                    tr!(
                        format!("{total} servers · {players} players{shown}"),
                        format!(
                            "{total} {} · {players} {}{shown}",
                            crate::i18n::ru_plural(total as u64, "сервер", "сервера", "серверов"),
                            crate::i18n::ru_plural(players as u64, "игрок", "игрока", "игроков")
                        )
                    )
                }
            }
            Load::Ready => tr!(
                format!("{all} servers · {players} players · {count} shown"),
                format!(
                    "{all} {} · {players} {} · показано {count}",
                    crate::i18n::ru_plural(all as u64, "сервер", "сервера", "серверов"),
                    crate::i18n::ru_plural(players as u64, "игрок", "игрока", "игроков")
                )
            ),
        };
        let failed = matches!(steam, Some(Load::Failed(_)));

        v_flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(toolbar)
            .child(header)
            .child(list)
            .child(
                h_flex()
                    .h(sc(30.))
                    .px_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(palette.stroke)
                    .text_xs()
                    .text_color(if failed { palette.bad } else { palette.ink3 })
                    .when(loading, |d| d.child(Spinner::new().xsmall()))
                    .child(div().truncate().child(status)),
            )
    }

    /// The country chips: the countries with the most servers that have
    /// players, the ones chosen, and a menu with all the countries listed.
    fn render_country_row(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // As many chips as fit in one line beside the globe, the menu and
        // the clear button (about 74 px a chip at 14 px), 3 to 10.
        let clear = if self.filter.countries.is_empty() {
            px(0.)
        } else {
            sc(36.)
        };
        let room = self.servers_width - sc(140.) - clear;
        let chips_max = ((room / sc(74.)).floor() as usize).clamp(3, 10);
        // (servers with players, all servers) of each country.
        let mut counts: std::collections::HashMap<Country, (u32, u32)> = Default::default();
        for s in &self.servers {
            if let Some(c) = s.country() {
                let e = counts.entry(c).or_default();
                e.1 += 1;
                if s.humans() > 0 {
                    e.0 += 1;
                }
            }
        }
        let mut ranked: Vec<(Country, (u32, u32))> = counts.iter().map(|(c, n)| (*c, *n)).collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let chosen = self.filter.countries.clone();
        let mut shown: Vec<Country> = ranked.iter().take(chips_max).map(|(c, _)| *c).collect();
        for c in &chosen {
            if !shown.contains(c) {
                // A chosen country always has its chip, in place of the
                // last one not chosen.
                if shown.len() >= chips_max
                    && let Some(i) = shown.iter().rposition(|s| !chosen.contains(s))
                {
                    shown.remove(i);
                }
                shown.push(*c);
            }
        }

        let shown_count = shown.len();
        let chips: Vec<AnyElement> = shown
            .into_iter()
            .map(|country| {
                let on = chosen.contains(&country);
                let active = counts.get(&country).map_or(0, |n| n.0);
                let name = country.name();
                h_flex()
                    .id(SharedString::from(format!("country-{}", country.code())))
                    .h(sc(26.))
                    .px_2p5()
                    .gap_1p5()
                    .rounded_full()
                    .cursor_pointer()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .border_1()
                    .when(on, |d| {
                        d.bg(palette.tint(palette.accent))
                            .border_color(palette.accent)
                            .text_color(palette.accent)
                    })
                    .when(!on, |d| {
                        d.border_color(palette.stroke)
                            .text_color(palette.ink2)
                            .hover(|d| d.bg(palette.hover))
                    })
                    .children(flags::flag(country, 11.))
                    .child(country.code().to_owned())
                    .when(active > 0, |d| {
                        d.child(div().text_color(palette.ink3).child(active.to_string()))
                    })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx)
                    })
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_country(Some(country), cx)),
                    )
                    .into_any_element()
            })
            .collect();

        // Every country of the list, by name, in a menu.
        let mut all: Vec<(Country, String, (u32, u32))> =
            ranked.iter().map(|(c, n)| (*c, c.name(), *n)).collect();
        all.sort_by(|a, b| a.1.cmp(&b.1));
        let more = all.len().saturating_sub(shown_count);
        let weak = cx.entity().downgrade();
        let menu_chosen = chosen.clone();
        let muted = palette.ink3;
        let menu = Button::new("countries-more")
            .small()
            .ghost()
            .label(if more > 0 {
                tr!(format!("More ({more})"), format!("Ещё ({more})"))
            } else {
                tr!("All countries", "Все страны").to_owned()
            })
            .dropdown_menu(move |mut menu, _, _| {
                for (country, name, (active, total)) in &all {
                    let w = weak.clone();
                    let country = *country;
                    let name = SharedString::from(name.clone());
                    let count = if *active > 0 {
                        format!("{total} ({active})")
                    } else {
                        total.to_string()
                    };
                    menu = menu.item(
                        PopupMenuItem::element(move |_, _| {
                            h_flex()
                                .gap_2()
                                .children(flags::flag(country, 12.))
                                .child(name.clone())
                                .child(div().text_color(muted).child(count.clone()))
                        })
                        .checked(menu_chosen.contains(&country))
                        .on_click(move |_, _, cx| {
                            w.update(cx, |this, cx| this.toggle_country(Some(country), cx))
                                .ok();
                        }),
                    );
                }
                menu.scrollable(true).max_h(px(420.))
            });

        h_flex()
            .gap_1p5()
            .flex_wrap()
            .child(
                div()
                    .h(sc(26.))
                    .flex()
                    .items_center()
                    .text_color(palette.ink3)
                    .child(Icon::new(IconName::Globe).size(sc(14.))),
            )
            .children(chips)
            .when(!counts.is_empty(), |d| d.child(menu))
            .when(!chosen.is_empty(), |d| {
                d.child(
                    Button::new("countries-clear")
                        .small()
                        .ghost()
                        .icon(IconName::X)
                        .tooltip(tr!("Show all countries", "Показать все страны"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_country(None, cx))),
                )
            })
    }

    fn render_header_row(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let sort = self.prefs.server_sort();
        // The recent servers stay in the order of the visits.
        let sortable = self.prefs.active_server_tab() != ServerTab::Recent;
        let compact = self.servers_compact;
        let country_width = if compact { sc(24.) } else { sc(64.) };
        let cell = |id: &'static str, label: &'static str, k: SortKey, cx: &mut Context<Self>| {
            let active = sort.is_some_and(|(key, _)| key == k);
            let reverse = sort.is_some_and(|(_, reverse)| reverse);
            h_flex()
                .id(id)
                .gap_1()
                .text_color(if active { palette.ink } else { palette.ink3 })
                .child(label)
                .when(active, |d| d.child(if reverse { "↑" } else { "↓" }))
                .when(sortable, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.text_color(palette.ink))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_sort(k, cx)))
                })
        };
        h_flex()
            .h(sc(32.))
            .mt_2()
            .mx_1p5()
            .px_3()
            .gap_3()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .border_b_1()
            .border_color(palette.stroke)
            .when(
                matches!(self.prefs.active_server_tab(), ServerTab::Folder(_)),
                |d| {
                    d.child(
                        div().w(sc(16.)).flex_none().flex().justify_center().child(
                            Button::new("folder-order")
                                .xsmall()
                                .ghost()
                                .icon(
                                    Icon::new(IconName::ListOrdered).when(sort.is_none(), |icon| {
                                        icon.text_color(palette.accent)
                                    }),
                                )
                                .tooltip(tr!(
                                    "Manual order · drag rows to reorder",
                                    "Ручной порядок · перетаскивайте строки"
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let ServerTab::Folder(i) = this.prefs.active_server_tab() {
                                        this.prefs.server_folders[i].order = FolderOrder::Manual;
                                        this.prefs.save();
                                        this.rebuild_servers();
                                        cx.notify();
                                    }
                                })),
                        ),
                    )
                },
            )
            .child(div().w(sc(22.)).flex_none())
            .child(div().flex_1().min_w_0().child(cell(
                "h-name",
                tr!("Server", "Сервер"),
                SortKey::Name,
                cx,
            )))
            .child(div().w(sc(78.)).flex_none().child(cell(
                "h-mode",
                tr!("Mode", "Режим"),
                SortKey::Mode,
                cx,
            )))
            .child(div().w(country_width).flex_none().child(cell(
                "h-country",
                if compact {
                    ""
                } else {
                    tr!("Country", "Страна")
                },
                SortKey::Country,
                cx,
            )))
            .when(!compact, |d| {
                d.child(div().w(sc(118.)).flex_none().child(cell(
                    "h-map",
                    tr!("Map", "Карта"),
                    SortKey::Map,
                    cx,
                )))
            })
            .child(div().w(sc(84.)).flex_none().child(cell(
                "h-players",
                tr!("Players", "Игроки"),
                SortKey::Players,
                cx,
            )))
            .child(
                div()
                    .w(sc(52.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .child(cell("h-ping", tr!("Ping", "Пинг"), SortKey::Ping, cx)),
            )
    }

    fn copy_server_text(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.notify_info(tr!(
            format!("Copied: {text}"),
            format!("Скопировано: {text}")
        ));
        cx.notify();
    }

    /// Bind actions to the clicked address. The list can reorder while
    /// Steam is answering, and the card may belong to a different server.
    fn server_menu(
        &self,
        server: Server,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static + use<>
    {
        let addr = server.addr;
        let favorite = self.favorites.contains(&addr);
        let mine = self.my_server(addr).is_some();
        let recent = self.prefs.active_server_tab() == ServerTab::Recent;
        let client = self.prefs.game_client;
        let weak = cx.entity().downgrade();
        move |menu, window, cx| {
            let action = |label: &'static str,
                          run: fn(&mut QzApp, SocketAddrV4, &mut Window, &mut Context<QzApp>)| {
                let weak = weak.clone();
                PopupMenuItem::new(label).on_click(move |_, window, cx| {
                    weak.update(cx, |app, cx| run(app, addr, window, cx)).ok();
                })
            };
            let copy = |label: &'static str, text: String| {
                let weak = weak.clone();
                PopupMenuItem::new(label)
                    .icon(IconName::Copy)
                    .on_click(move |_, _, cx| {
                        weak.update(cx, |app, cx| app.copy_server_text(&text, cx))
                            .ok();
                    })
            };
            let name = server.plain_name();
            menu.label(addr.to_string())
                .item(
                    action(
                        tr!("Connect", "Подключиться"),
                        |app, addr, _, cx| app.play(Some(addr), cx),
                    )
                    .icon(IconName::Play),
                )
                .when(client == GameClient::QuakeZero, |menu| {
                    menu.item(
                        action(
                            tr!("Open in Steam", "Открыть в Steam"),
                            |app, addr, _, cx| {
                                app.note_recent(addr, cx);
                                crate::win::shell_open(steam::launch_uri(Some(addr)));
                            },
                        )
                        .icon(IconName::ExternalLink),
                    )
                })
                .item(
                    action(
                        tr!("Server details", "Карточка сервера"),
                        |app, addr, _, cx| app.select_server(addr, cx),
                    )
                    .icon(IconName::Info),
                )
                .item(
                    action(
                        tr!("Refresh server", "Обновить сервер"),
                        |app, addr, _, cx| app.query_server(addr, cx),
                    )
                    .icon(IconName::RefreshCw),
                )
                .item(
                    action(
                        if favorite {
                            tr!("Remove from the favourites", "Убрать из избранного")
                        } else {
                            tr!("Add to the favourites", "Добавить в избранное")
                        },
                        |app, addr, _, cx| app.toggle_favorite(addr, cx),
                    )
                    .icon(q_mark(favorite)),
                )
                .submenu_with_icon(
                    Some(Icon::new(IconName::Bell)),
                    tr!("Watch server", "Отслеживание сервера"),
                    window,
                    cx,
                    alerts::watch_menu(weak.clone(), addr),
                )
                .submenu_with_icon(
                    Some(Icon::new(IconName::Folder)),
                    tr!("Folders", "Папки"),
                    window,
                    cx,
                    {
                        let app = weak.clone();
                        move |menu, _, cx| folders::folder_menu(menu, &app, addr, cx)
                    },
                )
                .separator()
                .when(!name.trim().is_empty(), |menu| {
                    menu.item(copy(
                        tr!("Copy the server name", "Скопировать имя сервера"),
                        name,
                    ))
                })
                .item(copy(
                    tr!("Copy the address", "Скопировать адрес"),
                    addr.to_string(),
                ))
                .item(copy(
                    tr!("Copy the connect command", "Скопировать команду connect"),
                    format!("connect {addr}"),
                ))
                .separator()
                .when(mine, |menu| {
                    menu.item(
                        action(
                            tr!("Open RCON console", "Открыть консоль RCON"),
                            |app, addr, _, cx| app.open_console(addr, cx),
                        )
                        .icon(IconName::SquareTerminal),
                    )
                    .item(
                        action(
                            tr!("Banned players…", "Забаненные игроки…"),
                            QzApp::open_bans,
                        )
                        .icon(IconName::Ban),
                    )
                })
                .item(
                    action(
                        if mine {
                            tr!("Address and password…", "Адрес и пароль…")
                        } else {
                            tr!("Add to my servers…", "Добавить в мои серверы…")
                        },
                        |app, addr, window, cx| app.open_server_form(Some(addr), window, cx),
                    )
                    .icon(IconName::KeyRound),
                )
                .when(recent, |menu| {
                    menu.separator()
                        .item(
                            action(
                                tr!("Remove from the recent", "Убрать из недавних"),
                                |app, addr, _, cx| app.forget_recent(Some(addr), cx),
                            )
                            .icon(IconName::X),
                        )
                        .item(action(
                            tr!("Clear the recent servers", "Очистить недавние"),
                            |app, _, _, cx| app.forget_recent(None, cx),
                        ))
                })
        }
    }

    fn render_server_row(
        &mut self,
        row: usize,
        server: Server,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let addr = server.addr;
        let selected = self.selected_server == Some(addr);
        let favorite = self.favorites.contains(&addr);
        let mode = server.mode();
        let mode_color = palette.mode(mode);
        let country = server.country();
        let humans = server.humans();
        let fill = if server.max_players > 0 {
            (server.players as f32 / server.max_players as f32).min(1.0)
        } else {
            0.0
        };
        let unreachable = server.ping.is_none();
        let compact = self.servers_compact;
        h_flex()
            .id(SharedString::from(format!("server-{addr}")))
            .relative()
            .w_full()
            .h(sc(ROW_HEIGHT))
            .px_3()
            .gap_3()
            .rounded(px(7.))
            .cursor_pointer()
            .text_sm()
            .when(selected, |d| d.bg(palette.layer_strong))
            .when(!selected, |d| d.hover(|d| d.bg(palette.hover)))
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top((sc(ROW_HEIGHT) - sc(18.)) / 2.)
                        .w(px(3.))
                        .h(sc(18.))
                        .rounded_full()
                        .bg(palette.accent),
                )
            })
            .when(humans == 0 || unreachable, |d| d.opacity(0.62))
            .map(|d| {
                if let ServerTab::Folder(i) = self.prefs.active_server_tab() {
                    let manual = self.prefs.server_sort().is_none();
                    folders::drag_row(d, i, manual, row, &server, palette, cx)
                } else {
                    d
                }
            })
            .child(
                div()
                    .id(("star", row))
                    .w(sc(22.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(if favorite {
                        palette.accent
                    } else {
                        palette.ink3.opacity(0.55)
                    })
                    .when(!favorite, |d| d.hover(|d| d.text_color(palette.accent)))
                    .child(q_mark(favorite).size(px(17.)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.toggle_favorite(addr, cx);
                    })),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1p5()
                    .when_some(self.prefs.server_watches.get(&addr), |d, watch| {
                        d.child(
                            div()
                                .id(("watch", row))
                                .flex_none()
                                .child(
                                    Icon::new(IconName::Bell)
                                        .size(sc(14.))
                                        .text_color(palette.accent),
                                )
                                .tooltip({
                                    let label = watch.rule.label();
                                    move |window, cx| {
                                        gpui_kit::component::tooltip::Tooltip::new(label.clone())
                                            .build(window, cx)
                                    }
                                }),
                        )
                    })
                    .when(server.password, |d| {
                        d.child(
                            Icon::new(IconName::Lock)
                                .size(px(13.))
                                .text_color(palette.ink3),
                        )
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(if server.name.is_empty() {
                                StyledText::new(addr.to_string())
                            } else {
                                quake_text(&server.name, palette)
                            }),
                    )
                    .children(self.render_row_console(row, addr, palette, cx)),
            )
            .child(
                div().w(sc(78.)).flex_none().flex().child(
                    div()
                        .px_1p5()
                        .py_0p5()
                        .rounded(px(5.))
                        .bg(palette.tint(mode_color))
                        .text_color(mode_color)
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(mode.short()),
                ),
            )
            .child(
                h_flex()
                    .w(if compact { sc(24.) } else { sc(64.) })
                    .flex_none()
                    .gap_1p5()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.ink3)
                    .children(country.and_then(|c| flags::flag(c, 12.)))
                    .when(!compact, |d| {
                        d.child(country.map(|c| c.code().to_owned()).unwrap_or_default())
                    }),
            )
            .when(!compact, |d| {
                d.child(
                    div()
                        .w(sc(118.))
                        .flex_none()
                        .truncate()
                        .text_color(palette.ink2)
                        .child(server.map.clone()),
                )
            })
            .child(
                v_flex()
                    .w(sc(84.))
                    .flex_none()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if humans > 0 {
                                        palette.ink
                                    } else {
                                        palette.ink3
                                    })
                                    .child(humans.to_string()),
                            )
                            .child(
                                div()
                                    .text_color(palette.ink3)
                                    .child(format!("/ {}", server.max_players)),
                            )
                            .when(server.bots > 0, |d| {
                                d.child(
                                    h_flex()
                                        .ml_0p5()
                                        .gap_0p5()
                                        .text_xs()
                                        .text_color(palette.ink3)
                                        .child(Icon::new(IconName::Bot).size(px(12.)))
                                        .child(server.bots.to_string()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .h(px(3.))
                            .w_full()
                            .rounded_full()
                            .bg(palette.hover)
                            .child(div().h_full().w(relative(fill)).rounded_full().bg(
                                if server.is_full() {
                                    palette.warn
                                } else {
                                    palette.good
                                },
                            )),
                    ),
            )
            .child(
                div()
                    .w(sc(52.))
                    .flex_none()
                    .flex()
                    .justify_end()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.ping(server.ping))
                    .child(match server.ping {
                        Some(p) => p.to_string(),
                        None => "—".into(),
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    this.play(Some(addr), cx);
                } else {
                    this.select_server(addr, cx);
                }
            }))
            .context_menu(self.server_menu(server, cx))
            .into_any_element()
    }

    fn render_empty_list(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let tab = self.prefs.active_server_tab();
        let mine = tab == ServerTab::Mine;
        let no_match = mine && !self.console.mine.is_empty();
        let (title, text): (&str, String) = match (&self.steam, tab) {
            (_, ServerTab::Folder(i)) if self.prefs.server_folders[i].servers.is_empty() => (
                tr!("This folder is empty", "Папка пуста"),
                tr!(
                    "Right-click a server and choose Folders, or enter an address in the search box and press +.",
                    "Нажмите правой кнопкой на сервер и выберите «Папки» или введите адрес в поле поиска и нажмите +."
                ).into(),
            ),
            (_, ServerTab::Folder(_) | ServerTab::Favorites | ServerTab::Recent)
                if self.asking_shown() > 0 => (
                tr!("Loading servers…", "Загрузка серверов…"), String::new(),
            ),
            (_, ServerTab::Mine) if !no_match => (
                tr!("No servers of your own yet", "Своих серверов пока нет"),
                tr!(
                    "Add a server with its RCON password: here, or with the key in the card of any server. Its console then opens from the list and from the card.",
                    "Добавьте сервер с его RCON-паролем: здесь или ключом в карточке любого сервера. После этого его консоль открывается из списка и из карточки."
                )
                .into(),
            ),
            (_, ServerTab::Favorites) if self.favorites.is_empty() => (
                tr!("No favourites yet", "Избранного пока нет"),
                tr!(
                    "Mark servers with the star, or type an address in the search box and press +",
                    "Отметьте серверы звёздочкой или введите адрес в поле поиска и нажмите +"
                )
                .into(),
            ),
            (Load::Idle, ServerTab::All) => (
                tr!("The servers were not asked", "Серверы не опрошены"),
                tr!(
                    "Refresh the list (F5) to ask Steam for them",
                    "Обновите список (F5), чтобы запросить их у Steam"
                )
                .into(),
            ),
            (Load::Loading, ServerTab::All) => (
                tr!("Loading servers…", "Загрузка серверов…"),
                tr!("Steam is pinging them", "Steam опрашивает их").into(),
            ),
            (Load::Failed(e), ServerTab::All) => (
                tr!("Steam's list is unavailable", "Список Steam недоступен"),
                tr!(
                    format!(
                        "{e}. Start Steam and log on, then refresh (F5). Saved servers are queried directly."
                    ),
                    format!(
                        "{e}. Запустите Steam и войдите, затем обновите (F5). Сохранённые серверы опрашиваются напрямую."
                    )
                ),
            ),
            _ => (
                tr!("No servers match", "Подходящих серверов нет"),
                tr!(
                    "Change the search or the filters",
                    "Измените поиск или фильтры"
                )
                .into(),
            ),
        };
        let all = tab == ServerTab::All;
        let failed = matches!(self.steam, Load::Failed(_)) && all;
        let idle = self.steam == Load::Idle && all;
        v_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_2()
            .p_6()
            .child(
                Icon::new(IconName::Server)
                    .size(px(36.))
                    .text_color(palette.ink3.opacity(0.6)),
            )
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.ink2)
                    .child(title),
            )
            .child(
                div()
                    .max_w(sc(460.))
                    .text_sm()
                    .text_center()
                    .text_color(palette.ink3)
                    .child(text),
            )
            .when(mine && !no_match, |d| {
                d.child(
                    h_flex().gap_2().child(
                        Button::new("add-mine-empty")
                            .small()
                            .primary()
                            .icon(IconName::Plus)
                            .label(tr!("Add a server…", "Добавить сервер…"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_server_form(None, window, cx)
                            })),
                    ),
                )
            })
            .when(failed, |d| {
                d.child(
                    Button::new("open-steam")
                        .small()
                        .outline()
                        .label(tr!("Open Steam", "Открыть Steam"))
                        .on_click(|_, _, _| {
                            crate::win::shell_open("steam://open/main");
                        }),
                )
            })
            .when(failed || idle, |d| {
                d.child(
                    Button::new("retry-steam")
                        .small()
                        .ghost()
                        .icon(IconName::RefreshCw)
                        .label(tr!("Refresh", "Обновить"))
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_servers(cx))),
                )
            })
    }

    fn render_server_card(
        &mut self,
        server: Server,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let addr = server.addr;
        let favorite = self.favorites.contains(&addr);
        let mine = self.my_server(addr).is_some();
        let full = mine && self.console.full;
        let ask_watching = self.my_server(addr).is_some_and(|m| !m.is_connected());
        let console = mine.then(|| self.render_mini_console(palette, window, cx));
        let mode = server.mode();
        let mode_color = palette.mode(mode);
        let country = server.country();
        let loading = self.players_loading.contains(&addr);
        let players = self.players.get(&addr).cloned();

        let fact = |label: &'static str, value: AnyElement| {
            v_flex()
                .gap_0p5()
                .child(div().text_xs().text_color(palette.ink3).child(label))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(value))
        };

        let players_list: AnyElement = match players {
            _ if loading => h_flex()
                .gap_2()
                .text_sm()
                .text_color(palette.ink3)
                .child(Spinner::new().xsmall())
                .child(tr!("Asking the server…", "Опрашиваем сервер…"))
                .into_any_element(),
            Some(Ok(list)) if list.is_empty() => div()
                .text_sm()
                .text_color(palette.ink3)
                .child(tr!("Nobody is playing", "Никто не играет"))
                .into_any_element(),
            Some(Ok(mut list)) => {
                let own = self.my_server(addr);
                let watches =
                    |name: &str| own.and_then(|m| m.is_watching(name)).unwrap_or_default();
                list.sort_by_key(|p| (watches(&p.name), std::cmp::Reverse(p.score)));
                let first = list.iter().position(|p| watches(&p.name));
                let watching = first.map_or(0, |i| list.len() - i);
                let rounds = server.has_rounds();
                v_flex()
                    .gap_0p5()
                    .children(list.into_iter().enumerate().map(|(i, p)| {
                        let watches = first.is_some_and(|first| i >= first);
                        let heading = (first == Some(i)).then(|| {
                            h_flex()
                                .pt_2()
                                .pb_1()
                                .gap_1p5()
                                .text_xs()
                                .text_color(palette.ink3)
                                .child(Icon::new(IconName::Eye).size(sc(12.)))
                                .child(if rounds {
                                    tr!(
                                        format!("Watching or out of the round: {watching}"),
                                        format!("Зрители и выбывшие в раунде: {watching}")
                                    )
                                } else {
                                    tr!(
                                        format!("Spectators: {watching}"),
                                        format!("Зрители: {watching}")
                                    )
                                })
                        });
                        // An own server's player has a menu, on the row and
                        // behind its button; one still connecting no name
                        // to be found by.
                        let menu = (mine && !p.name.is_empty())
                            .then(|| self.player_menu(addr, &p.name, mode, cx));
                        // The star of a friend; of the others under the pointer.
                        let friend = crate::friends::is_friend(&self.prefs.friends, &p.name);
                        let group = SharedString::from(format!("player-{i}"));
                        let star = (!p.name.is_empty() && !p.is_bot()).then(|| {
                            div()
                                .flex_none()
                                .when(!friend, |d| {
                                    d.invisible().group_hover(group.clone(), |d| d.visible())
                                })
                                .child(self.friend_button(("friend", i), &p.name, palette, cx))
                        });
                        let row = h_flex()
                            .id(("player", i))
                            .group(group)
                            .h(sc(24.))
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .when(watches, |d| d.opacity(0.6))
                                    .child(if p.name.is_empty() {
                                        StyledText::new(tr!("(connecting)", "(подключается)"))
                                    } else {
                                        quake_text(&p.name, palette)
                                    }),
                            )
                            .children(star)
                            .child(
                                div()
                                    .w(sc(40.))
                                    .flex()
                                    .justify_end()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    // A spectator has none of their own.
                                    .when(!watches || rounds, |d| d.child(p.score.to_string())),
                            )
                            .child(
                                h_flex()
                                    .w(sc(84.))
                                    .flex_none()
                                    .justify_end()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(palette.ink3)
                                    .child(Icon::new(IconName::Clock).size(sc(12.)))
                                    .child(play_time(p.time)),
                            );
                        let row = match menu {
                            Some(menu) => row
                                .child(
                                    Button::new(("player-menu", i))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Ellipsis)
                                        .dropdown_menu_with_anchor(Anchor::TopRight, menu.clone()),
                                )
                                .context_menu(menu)
                                .into_any_element(),
                            None => row.into_any_element(),
                        };
                        v_flex().children(heading).child(row)
                    }))
                    .into_any_element()
            }
            Some(Err(e)) => div()
                .text_sm()
                .text_color(palette.ink3)
                .child(tr!(
                    format!("The server did not tell its players: {e}"),
                    format!("Сервер не сообщил игроков: {e}")
                ))
                .into_any_element(),
            None => div().into_any_element(),
        };

        let tags: Vec<String> = server
            .tags
            .split(',')
            .map(|t| t.trim().to_owned())
            .filter(|t| !t.is_empty())
            .fold(Vec::new(), |mut v, t| {
                if !v.iter().any(|x: &String| x.eq_ignore_ascii_case(&t)) {
                    v.push(t);
                }
                v
            });

        let copy_button = |id: &'static str, tooltip: &'static str, text: String| {
            Button::new(id)
                .ghost()
                .xsmall()
                .icon(IconName::Copy)
                .tooltip(tooltip)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.copy_server_text(&text, cx);
                }))
        };
        let name = server.plain_name();
        let has_name = !name.trim().is_empty();
        // The map's picture, its place kept until it is read; none for a map
        // the game has no picture of. Lower for an own server: its console
        // needs the room.
        let map = server.map.to_lowercase();
        self.want_map_picture(&map);
        let picture = self.map_picture.of(&map);
        let pictured = self.install.is_some() && !map.is_empty() && !matches!(picture, Some(None));
        let banner = pictured.then(|| {
            let shade = linear_gradient(
                0.,
                linear_color_stop(gpui_kit::black().opacity(0.8), 0.),
                linear_color_stop(gpui_kit::black().opacity(0.), 0.7),
            );
            let picture = picture.flatten().map(|image| {
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(px(9.))
            });
            div()
                .relative()
                .flex_none()
                .w_full()
                .h(sc(if mine { 84. } else { 128. }))
                .rounded_t(px(9.))
                .overflow_hidden()
                .bg(rgb(0x24201e))
                .children(picture)
                .child(div().absolute().inset_0().rounded_t(px(9.)).bg(shade))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .px_4()
                        .py_2()
                        .truncate()
                        .text_size(sc(17.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui_kit::white())
                        .child(server.map.clone()),
                )
        });
        let details = v_flex()
            .id("server-card")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(banner)
            .child(
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_start()
                            .gap_2()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if has_name {
                                        quake_text(&server.name, palette)
                                    } else {
                                        StyledText::new(addr.to_string())
                                    }),
                            )
                            .when(has_name, |d| {
                                d.child(copy_button(
                                    "copy-server-name",
                                    tr!("Copy the server name", "Скопировать имя сервера"),
                                    name,
                                ))
                            })
                            .child(
                                Button::new("close-card")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::X)
                                    .tooltip(tr!("Hide server card", "Скрыть карточку сервера"))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if full {
                                            this.set_console_card(false, cx);
                                            return;
                                        }
                                        this.selected_server = None;
                                        this.console.server_changed();
                                        this.console.full = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(5.))
                                    .bg(palette.tint(mode_color))
                                    .text_color(mode_color)
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(mode.label()),
                            )
                            .when_some(country, |d, c| {
                                d.child(
                                    h_flex()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(palette.ink2)
                                        .child(match flags::flag(c, 12.) {
                                            Some(flag) => flag,
                                            None => Icon::new(IconName::Globe)
                                                .size(sc(12.))
                                                .into_any_element(),
                                        })
                                        .child(c.name()),
                                )
                            })
                            .when(server.password, |d| {
                                d.child(
                                    h_flex()
                                        .gap_1()
                                        .text_xs()
                                        .text_color(palette.warn)
                                        .child(Icon::new(IconName::Lock).size(px(12.)))
                                        .child(tr!("password", "пароль")),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_5()
                            // The picture has its name on it.
                            .when(!pictured, |d| {
                                d.child(fact(
                                    tr!("Map", "Карта"),
                                    server.map.clone().into_any_element(),
                                ))
                            })
                            .child(fact(
                                tr!("Players", "Игроки"),
                                format!("{} / {}", server.humans(), server.max_players)
                                    .into_any_element(),
                            ))
                            .child(fact(
                                tr!("Ping", "Пинг"),
                                div()
                                    .text_color(palette.ping(server.ping))
                                    .child(
                                        server
                                            .ping
                                            .map(|p| tr!(format!("{p} ms"), format!("{p} мс")))
                                            .unwrap_or("—".into()),
                                    )
                                    .into_any_element(),
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(
                                div()
                                    .flex_1()
                                    .font_family("Consolas")
                                    .text_sm()
                                    .text_color(palette.ink2)
                                    .child(addr.to_string()),
                            )
                            .child(copy_button(
                                "copy-addr",
                                tr!("Copy the connect command", "Скопировать команду connect"),
                                format!("connect {addr}"),
                            ))
                            .when(self.prefs.game_client == GameClient::QuakeZero, |d| {
                                d.child(Button::new("steam-join")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::ExternalLink)
                                    .tooltip(tr!("Open in Steam", "Открыть в Steam"))
                                    .on_click(move |_, _, _| {
                                        crate::win::shell_open(steam::launch_uri(Some(addr)));
                                    }))
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("connect")
                                    .primary()
                                    .flex_1()
                                    .icon(IconName::Play)
                                    .label(tr!("Connect", "Подключиться"))
                                    .tooltip(self.prefs.game_client.name())
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.play(Some(addr), cx)),
                                    ),
                            )
                            .child(
                                Button::new("favorite")
                                    .outline()
                                    .icon(q_mark(favorite))
                                    .tooltip(if favorite {
                                        tr!("Remove from the favourites", "Убрать из избранного")
                                    } else {
                                        tr!("Add to the favourites", "Добавить в избранное")
                                    })
                                    .when(favorite, |b| b.text_color(palette.accent))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.toggle_favorite(addr, cx)
                                    })),
                            )
                            .child(self.watch_button(addr, palette, cx))
                            .when(!mine, |d| {
                                d.child(
                                    Button::new("add-rcon")
                                        .outline()
                                        .icon(IconName::KeyRound)
                                        .tooltip(tr!(
                                            "Add to my servers with its RCON password…",
                                            "Добавить в мои серверы с RCON-паролем…"
                                        ))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.open_server_form(Some(addr), window, cx)
                                        })),
                                )
                            }),
                    )
                    .child(div().h(px(1.)).bg(palette.stroke))
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.ink2)
                                    .child(tr!("PLAYERS", "ИГРОКИ")),
                            )
                            .child(
                                h_flex()
                                    .when(ask_watching, |d| {
                                        d.child(
                                            Button::new("ask-watching")
                                                .ghost()
                                                .xsmall()
                                                .icon(IconName::Eye)
                                                .tooltip(tr!(
                                                    "Show who is a spectator (connects the console)",
                                                    "Показать, кто в зрителях (подключит консоль)"
                                                ))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.rcon_connect(addr, cx)
                                                })),
                                        )
                                    })
                                    .child(
                                        Button::new("refresh-players")
                                            .ghost()
                                            .xsmall()
                                            .icon(IconName::RefreshCw)
                                            .tooltip(tr!("Ask again", "Опросить снова"))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_server(addr, cx)
                                            })),
                                    ),
                            ),
                    )
                    .child(players_list)
                    .when(!tags.is_empty(), |d| {
                        d.child(div().h(px(1.)).bg(palette.stroke)).child(
                            h_flex()
                                .flex_wrap()
                                .gap_1()
                                .children(tags.into_iter().take(16).map(|t| {
                                    div()
                                        .px_1p5()
                                        .rounded(px(4.))
                                        .bg(palette.hover)
                                        .text_xs()
                                        .text_color(palette.ink3)
                                        .child(t)
                                })),
                        )
                    }),
            );
        v_flex()
            .w(sc(CARD_WIDTH))
            .flex_none()
            .h_full()
            .rounded(px(10.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke)
            .child(details)
            .children(console)
    }
}
