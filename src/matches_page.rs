//! The Matches page: the matches played in Quake Zero on the left, the report
//! of the chosen one on the right (`matches.rs`): the map's picture with the
//! result, the numbers of a player (one's own until another is clicked in the
//! table), the items, the course of the match, the table and the weapons.
//! What matters differs by the mode: `columns` and `tiles` choose the numbers,
//! a duel compares its two players, a team mode its teams (`render_versus`).

use std::collections::HashMap;
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar};
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::match_demos::{self, Links, Media};
use crate::matches::{
    self, ASSISTS, CAPTURES, DEFENDS, Details, Encounter, Item, ItemStats, Match, Outcome, Player,
    Rival, Weapon, WeaponStats,
};
use crate::servers::{Mode, strip_colors};
use crate::servers_page::quake_text;
use crate::settings::Page;
use crate::theme::{Palette, sc};

/// How many players the chart follows besides the chosen one.
const FOLLOWED: usize = 3;
/// The accuracy of how many weapons a duel compares.
const COMPARED_WEAPONS: usize = 5;
/// The least room for a name in the table, and the gap between its columns.
const NAME_WIDTH: f32 = 85.;
const COLUMN_GAP: f32 = 8.;

pub struct Matches {
    /// The last one first.
    pub list: Arc<Vec<Match>>,
    /// The demos the game noted of the matches.
    media: Media,
    /// Which demo of the Demos page holds which match.
    pub demos: Links,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    /// The GUID of the match shown.
    selected: Option<String>,
    /// What its files hold, once read.
    details: Option<(String, Result<Details, String>)>,
    /// The player whose numbers are shown, by the place in the table; one's
    /// own without a choice.
    player: Option<usize>,
    /// The summary (`match_stats_page.rs`) is shown in place of a match.
    pub summary: bool,
    /// All the maps of the summary, not only the most played.
    pub all_maps: bool,
    /// Whom the player met, by the GUID of the match; read for the summary.
    pub met: HashMap<String, Vec<Encounter>>,
    /// It is being read.
    pub meeting: bool,
}

/// The picture of the map shown, in a report or in a server's card. Only the
/// last one is kept: unpacked it takes 8 MB.
#[derive(Default)]
pub struct MapPicture {
    /// The map it is wanted of.
    map: String,
    /// The last one read, none where the game has no picture.
    image: Option<(String, Option<Arc<Image>>)>,
}

impl MapPicture {
    /// None until it is read, `Some(None)` for a map without a picture.
    pub fn of(&self, map: &str) -> Option<Option<Arc<Image>>> {
        let (_, image) = self.image.as_ref().filter(|(of, _)| of == map)?;
        Some(image.clone())
    }
}

impl Matches {
    pub fn new(window: &mut Window, cx: &mut Context<QzApp>) -> (Self, Subscription) {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("Map, mode, server", "Карта, режим, сервер"))
        });
        let changed = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let matches = Self {
            list: Default::default(),
            media: Media::new(),
            demos: Links::default(),
            search,
            scroll: UniformListScrollHandle::new(),
            selected: None,
            details: None,
            player: None,
            summary: false,
            all_maps: false,
            met: HashMap::new(),
            meeting: false,
        };
        (matches, changed)
    }

    fn shown(&self) -> Option<&Match> {
        let guid = self.selected.as_ref()?;
        self.list.iter().find(|m| &m.guid == guid)
    }
}

impl QzApp {
    pub fn scan_matches(&self) {
        let Some(dir) = matches::dir() else {
            return;
        };
        self.work(move |tx| {
            let list = matches::list(&dir);
            let _ = tx.send_blocking(Msg::Matches(list, match_demos::media(&dir)));
        });
    }

    pub fn take_matches(&mut self, list: Vec<Match>, media: Media, cx: &mut Context<Self>) {
        let last = |list: &[Match]| list.first().map(|m| m.guid.clone());
        let newest = last(&list);
        // A match just played is shown, else the one chosen stays.
        if newest != last(&self.matches.list) || self.matches.shown().is_none() {
            self.matches.selected = newest;
            self.matches.player = None;
            self.matches.summary = false;
        }
        self.matches.list = Arc::new(list);
        self.matches.media = media;
        self.link_demos();
        self.load_encounters();
        self.load_match(cx);
    }

    /// Finds the matches of the demos anew, after either list is read.
    pub fn link_demos(&mut self) {
        let of = &self.matches;
        self.matches.demos = Links::new(of.list.clone(), &self.demos, &of.media);
    }

    /// Opens the report of the match `guid` from another page.
    pub fn open_match(&mut self, guid: String, window: &mut Window, cx: &mut Context<Self>) {
        self.set_page(Page::Matches, cx);
        // A search left there could hide it in the list.
        self.search_matches("", window, cx);
        if let Some(row) = self.matches.list.iter().position(|m| m.guid == guid) {
            self.matches
                .scroll
                .scroll_to_item(row, ScrollStrategy::Center);
        }
        self.select_match(guid, cx);
    }

    pub fn select_match(&mut self, guid: String, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.matches.summary) {
            cx.notify();
        }
        if self.matches.selected.as_ref() != Some(&guid) {
            self.matches.selected = Some(guid);
            self.matches.player = None;
            self.load_match(cx);
        }
    }

    /// Puts `text` into the list's search.
    pub fn search_matches(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_owned();
        self.matches.search.update(cx, |search, cx| {
            search.set_value(text, window, cx);
        });
        cx.notify();
    }

    /// Reads what the page needs of the chosen match and does not have yet.
    fn load_match(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.prefs.page != Page::Matches {
            return;
        }
        let Some((guid, map)) = self
            .matches
            .shown()
            .map(|m| (m.guid.clone(), m.map.clone()))
        else {
            return;
        };
        if self.matches.details.as_ref().map(|(g, _)| g) != Some(&guid)
            && let Some(dir) = matches::dir()
        {
            self.work(move |tx| {
                let details = matches::details(&dir, &guid);
                let _ = tx.send_blocking(Msg::MatchDetails(guid, details));
            });
        }
        self.want_map_picture(&map);
    }

    /// Reads the picture of `map` for the page shown, unless it is there or
    /// being read.
    pub fn want_map_picture(&mut self, map: &str) {
        let Some(install) = &self.install else {
            return;
        };
        if self.map_picture.map == map {
            return;
        }
        self.map_picture.map = map.to_owned();
        let (base, map) = (install.base(), map.to_owned());
        self.work(move |tx| {
            let data = matches::picture(&base, &map);
            let _ = tx.send_blocking(Msg::MapPicture(map, data));
        });
    }

    pub fn take_match_details(&mut self, guid: String, details: Result<Details, String>) {
        // Another one was chosen meanwhile.
        if self.matches.selected.as_ref() == Some(&guid) {
            if let Err(e) = &details {
                log::warn!("match report: {e}");
            }
            self.matches.details = Some((guid, details));
        }
    }

    pub fn take_map_picture(&mut self, map: String, data: Option<Vec<u8>>, cx: &mut App) {
        // Another one is wanted meanwhile.
        if self.map_picture.map != map {
            return;
        }
        let image = data.map(|data| Arc::new(Image::from_bytes(ImageFormat::Jpeg, data)));
        let old = self.map_picture.image.replace((map, image));
        if let Some((_, Some(old))) = old {
            old.remove_asset(cx);
        }
    }

    pub fn render_matches(
        &mut self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // The columns that can be missed go first in a narrow window.
        let width = window.viewport_size().width;
        let wide = width >= sc(1080.);
        // What the navigation, the list and the margins leave for a table.
        let room = width / sc(1.) - if wide { 595. } else { 537. };
        let card = |d: Div| {
            d.h_full()
                .rounded(px(10.))
                .bg(palette.layer)
                .border_1()
                .border_color(palette.stroke)
        };
        if self.matches.list.is_empty() {
            return card(v_flex())
                .w_full()
                .child(Self::empty_state(
                    palette,
                    IconName::Swords,
                    tr!("No matches yet", "Матчей пока нет"),
                    tr!(
                        "Quake Zero saves a report when a match ends; it appears here",
                        "Quake Zero сохраняет отчёт в конце матча, и он появляется здесь"
                    )
                    .into(),
                ))
                .into_any_element();
        }
        let report = match self.matches.shown() {
            _ if self.matches.summary => {
                let search = self.matches.search.read(cx).value().trim().to_owned();
                let words = search.to_lowercase();
                let list = self.matches.list.clone();
                let shown: Vec<&Match> = list.iter().filter(|m| m.matches(&words)).collect();
                self.render_match_stats(&shown, &search, wide, palette, cx)
            }
            Some(shown) => self.render_report(shown, wide, room, palette, cx),
            None => div().into_any_element(),
        };
        h_flex()
            .size_full()
            .gap_3()
            .items_start()
            .child(
                card(v_flex())
                    .flex_none()
                    .w(sc(if wide { 290. } else { 232. }))
                    .child(self.render_match_list(palette, cx)),
            )
            .child(
                card(div())
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(report),
            )
            .into_any_element()
    }

    fn render_match_list(&self, palette: &Palette, cx: &mut Context<Self>) -> Div {
        let search = self.matches.search.read(cx).value().to_lowercase();
        let list = self.matches.list.clone();
        let rows: Vec<usize> = (0..list.len())
            .filter(|&i| list[i].matches(&search))
            .collect();
        let wins = rows
            .iter()
            .filter(|&&i| list[i].outcome == Outcome::Win)
            .count() as u64;
        let total = rows.len() as u64;
        let summary = tr!(
            format!(
                "{} · {}",
                crate::i18n::count(total, ["match", "matches"], ["", "", ""]),
                crate::i18n::count(wins, ["win", "wins"], ["", "", ""])
            ),
            format!(
                "{} · {}",
                crate::i18n::count(total, ["", ""], ["матч", "матча", "матчей"]),
                crate::i18n::count(wins, ["", ""], ["победа", "победы", "побед"])
            )
        );
        v_flex()
            .size_full()
            .child(
                div().p_3().child(
                    Input::new(&self.matches.search)
                        .small()
                        .prefix(
                            Icon::new(IconName::Search)
                                .size(px(14.))
                                .text_color(palette.ink3),
                        )
                        .cleanable(true),
                ),
            )
            .child(
                h_flex()
                    .id("match-summary")
                    .flex_none()
                    .mx_1p5()
                    .mb_1()
                    .h(sc(38.))
                    .px_2()
                    .gap_2()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.ink)
                    .map(|d| {
                        if self.matches.summary {
                            d.bg(palette.layer_strong)
                        } else {
                            d.hover(|d| d.bg(palette.hover))
                        }
                    })
                    .child(
                        Icon::new(IconName::ChartColumn)
                            .size(px(16.))
                            .text_color(palette.accent),
                    )
                    .child(tr!("Summary", "Сводка"))
                    .on_click(cx.listener(|this, _, _, cx| this.show_match_stats(cx))),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        uniform_list(
                            "matches",
                            rows.len(),
                            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                                let palette = Palette::get(cx);
                                range
                                    .filter_map(|i| rows.get(i))
                                    .map(|&i| this.render_match_row(i, &list[i], &palette, cx))
                                    .collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.matches.scroll)
                        .size_full()
                        .px_1p5(),
                    )
                    .child(Scrollbar::vertical(&self.matches.scroll)),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(palette.stroke)
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(summary),
            )
    }

    fn render_match_row(
        &self,
        row: usize,
        m: &Match,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = !self.matches.summary && self.matches.selected.as_ref() == Some(&m.guid);
        let guid = m.guid.clone();
        let color = outcome_color(m, palette);
        let when = crate::files::local_time(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(m.at),
        );
        let line = |d: Div| d.w_full().justify_between().gap_2();
        h_flex()
            .id(("match", row))
            .w_full()
            .h(sc(52.))
            .px_2()
            .gap_2p5()
            .rounded(px(7.))
            .cursor_pointer()
            .when(selected, |d| d.bg(palette.layer_strong))
            .when(!selected, |d| d.hover(|d| d.bg(palette.hover)))
            .child(
                div()
                    .flex_none()
                    .w(px(3.))
                    .h(sc(30.))
                    .rounded_full()
                    .bg(color),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        line(h_flex())
                            .text_sm()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.ink)
                                    .child(m.map.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(color)
                                    .child(result(m)),
                            ),
                    )
                    .child(
                        line(h_flex())
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_color(palette.mode(m.mode))
                                            .child(m.mode.short()),
                                    )
                                    .child(div().truncate().child(when)),
                            )
                            .children(own_numbers(m).map(|n| div().flex_none().child(n))),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_match(guid.clone(), cx)))
            .into_any_element()
    }

    fn render_report(
        &self,
        m: &Match,
        wide: bool,
        room: f32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let details = self
            .matches
            .details
            .as_ref()
            .filter(|(guid, _)| *guid == m.guid)
            .map(|(_, details)| details);
        let my_id = m.me.as_ref().map(|me| me.id.as_str());
        let read = details.and_then(|d| d.as_ref().ok());
        let players = read.map_or(&[][..], |d| &d.players);
        let mine = players.iter().position(|p| Some(p.id.as_str()) == my_id);
        let chosen = self.matches.player.or(mine);
        // One's own numbers are in the match itself, before the rest is read.
        let player = chosen.and_then(|i| players.get(i)).or(m.me.as_ref());

        let duel = duelists(m, players, mine);
        let all = Player::sum(players.iter());
        let body = v_flex()
            .p_4()
            .gap_5()
            .children(duel.map(|pair| self.render_duel(players, pair, chosen, wide, palette, cx)))
            .children(player.and_then(|p| {
                let own = my_id == Some(p.id.as_str());
                let star = (!own && !matches!(p.id.as_str(), "" | "0"))
                    .then(|| self.friend_button("friend", &p.name, palette, cx));
                render_player(m, p, own, duel.is_some(), star, read, palette)
            }))
            .children(
                player
                    .filter(|_| duel.is_none())
                    .and_then(|p| render_items(p, &all, wide, m.teams.is_none() || !wide, palette)),
            )
            .children(
                m.teams
                    .filter(|_| !players.is_empty())
                    .map(|_| render_teams(m, players, wide, palette)),
            )
            .children(read.and_then(|d| {
                let chosen = duel.map_or(chosen, |pair| Some(pair[0]));
                render_course(m, d, chosen, palette)
            }))
            // Two players are compared above already.
            .when(
                !players.is_empty() && (duel.is_none() || players.len() > 2),
                |d| {
                    let columns = columns(m.mode, room, &all);
                    d.child(self.render_players(m, players, &columns, chosen, mine, palette, cx))
                },
            )
            .children(
                player
                    .filter(|p| !p.weapons.is_empty() && m.mode != Mode::Race)
                    .map(|p| render_weapons(p, wide, palette)),
            )
            .when(matches!(details, Some(Err(_))), |d| {
                d.child(div().text_sm().text_color(palette.ink2).child(tr!(
                    "The players of this match could not be read",
                    "Не удалось прочитать игроков этого матча"
                )))
            });
        // By the match, so that another one opens at its beginning.
        v_flex()
            .id(SharedString::from(format!("report-{}", m.guid)))
            .size_full()
            .overflow_y_scrollbar()
            .child(self.render_banner(m, cx))
            .child(body)
            .into_any_element()
    }

    /// The map's picture with the result over it; the text is white in the
    /// light theme too, as it lies on a shade.
    fn render_banner(&self, m: &Match, cx: &mut Context<Self>) -> Div {
        let picture = self.map_picture.of(&m.map).flatten();
        let white = gpui_kit::white();
        let when = crate::files::local_time(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(m.at),
        );
        let facts = [when, clock(m.length), m.end.clone()];
        let facts: Vec<_> = facts.into_iter().filter(|f| !f.is_empty()).collect();
        let shade = linear_gradient(
            0.,
            linear_color_stop(gpui_kit::black().opacity(0.88), 0.),
            linear_color_stop(gpui_kit::black().opacity(0.12), 1.),
        );
        let demo = self.matches.demos.demo(&m.guid).map(|name| {
            let name = name.to_owned();
            Button::new("match-demo")
                .small()
                .primary()
                .icon(IconName::Play)
                .label(tr!("Watch the demo", "Смотреть демку"))
                .tooltip(name.clone())
                .on_click(cx.listener(move |this, _, _, cx| this.play_demo_file(name.clone(), cx)))
        });
        let score = |points: i32, color: u32| {
            div()
                .px_3()
                .py_1()
                .rounded(px(8.))
                .bg(Hsla::from(rgb(color)).opacity(0.85))
                .child(points.to_string())
        };
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(sc(190.))
            .rounded_t(px(9.))
            .overflow_hidden()
            .bg(rgb(0x24201e))
            .children(picture.map(|image| {
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(px(9.))
            }))
            .child(div().absolute().inset_0().rounded_t(px(9.)).bg(shade))
            .children(demo.map(|button| div().absolute().top_3().right_3().child(button)))
            .child(
                h_flex()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .p_4()
                    .gap_4()
                    .items_end()
                    .text_color(white)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(pill(result(m), banner_color(m)))
                                    .child(pill(m.mode.label().into(), white.opacity(0.22))),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(sc(28.))
                                    .line_height(sc(36.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(m.map.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .child(strip_colors(&m.server).trim().to_owned()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(white.opacity(0.75))
                                    .child(facts.join(" · ")),
                            ),
                    )
                    .children(m.teams.map(|(red, blue)| {
                        h_flex()
                            .flex_none()
                            .gap_2()
                            .text_size(sc(26.))
                            .font_weight(FontWeight::BOLD)
                            .child(score(red, RED))
                            .child(score(blue, BLUE))
                    })),
            )
    }

    /// The two of a duel against each other; a click on a name shows their
    /// medals and weapons below.
    fn render_duel(
        &self,
        players: &[Player],
        pair: [usize; 2],
        chosen: Option<usize>,
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let [a, b] = pair.map(|i| &players[i]);
        let colors = [palette.accent, palette.mode(Mode::Duel)];
        let head = |side: usize| {
            let i = pair[side];
            let p = &players[i];
            let name = h_flex()
                .id(("duelist", side))
                .min_w_0()
                .px_2()
                .py_1()
                .gap_2()
                .rounded(px(6.))
                .cursor_pointer()
                .when(chosen == Some(i), |d| d.bg(palette.layer_strong))
                .hover(|d| d.bg(palette.hover))
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(colors[side]),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(quake_text(&p.name, palette)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.matches.player = Some(i);
                    cx.notify();
                }));
            let score = div()
                .flex_none()
                .text_size(sc(26.))
                .line_height(sc(32.))
                .font_weight(FontWeight::BOLD)
                .child(p.score.to_string());
            let half = h_flex().flex_1().min_w_0().gap_3().justify_between();
            if side == 0 {
                half.child(name).child(score)
            } else {
                half.child(score).child(name)
            }
        };
        let head = h_flex()
            .w_full()
            .gap_3()
            .text_color(palette.ink)
            .child(head(0))
            .child(div().flex_none().text_color(palette.ink3).child(":"))
            .child(head(1));

        let numbers = vec![
            compared(tr!("Damage", "Урон"), None, [a.dealt, b.dealt]),
            compared(
                tr!("Best streak", "Лучшая серия"),
                None,
                [a.streak, b.streak],
            ),
        ];
        let accuracy = |p: &Player, weapon| {
            let stats = p.weapons.iter().find(|w| w.weapon == weapon)?;
            stats.accuracy()
        };
        let mut weapons: Vec<(Weapon, u32)> = Vec::new();
        for w in a.weapons.iter().chain(&b.weapons) {
            match weapons.iter_mut().find(|(weapon, _)| *weapon == w.weapon) {
                Some((_, dealt)) => *dealt += w.dealt,
                None => weapons.push((w.weapon, w.dealt)),
            }
        }
        weapons.retain(|&(weapon, dealt)| {
            dealt > 0 && (accuracy(a, weapon).is_some() || accuracy(b, weapon).is_some())
        });
        weapons.sort_by_key(|&(_, dealt)| std::cmp::Reverse(dealt));
        let weapons = weapons.iter().take(COMPARED_WEAPONS).map(|&(weapon, _)| {
            let shares = [accuracy(a, weapon), accuracy(b, weapon)];
            Compared {
                label: weapon.label().into(),
                dot: Some(weapon_color(weapon, palette)),
                values: shares.map(|share| share.unwrap_or(0.)),
                texts: shares.map(|s| s.map_or("—".into(), |s| format!("{:.0} %", s * 100.))),
                notes: Default::default(),
                bars: shares.map(|share| share.unwrap_or(0.)),
            }
        });
        block(palette, tr!("The duel", "Дуэль").into())
            .child(head)
            .child(render_versus(numbers, None, colors, wide, palette))
            .children(compared_items(a, b, colors, wide, palette))
            .child(render_versus(
                weapons.collect(),
                Some(tr!("Accuracy", "Точность")),
                colors,
                wide,
                palette,
            ))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_players(
        &self,
        m: &Match,
        players: &[Player],
        columns: &[Column],
        chosen: Option<usize>,
        mine: Option<usize>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut table = v_flex().child(
            row_of(palette, 28.)
                .text_xs()
                .text_color(palette.ink3)
                .child(cell(30., "#"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(tr!("Player", "Игрок")),
                )
                .children(columns.iter().map(|c| {
                    number(c.width(), c.title()).when_some(c.item(), |d, item| {
                        d.font_weight(FontWeight::SEMIBOLD)
                            .text_color(item_color(item, palette))
                    })
                })),
        );
        for (team, members) in groups(m, players) {
            table = table.children(team.map(|team| team_head(m, team, palette)));
            for (place, i) in members.into_iter().enumerate() {
                let p = &players[i];
                // In a team the place is the one in it.
                let place = match team {
                    Some(_) => p.rank.map(|_| place as u32 + 1),
                    None => p.rank,
                };
                let row = self.render_player_row(i, p, place, columns, chosen, mine, palette, cx);
                table = table.child(row);
            }
        }
        block(palette, tr!("Players", "Игроки").into()).child(table)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_player_row(
        &self,
        i: usize,
        p: &Player,
        place: Option<u32>,
        columns: &[Column],
        chosen: Option<usize>,
        mine: Option<usize>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let left = p.rank.is_none();
        row_of(palette, 34.)
            .id(("match-player", i))
            .rounded(px(6.))
            .cursor_pointer()
            .text_sm()
            .text_color(if left { palette.ink3 } else { palette.ink })
            .when(mine == Some(i), |d| d.bg(palette.tint(palette.accent)))
            .when(chosen == Some(i), |d| d.bg(palette.layer_strong))
            .hover(|d| d.bg(palette.hover))
            .child(cell(30., place.map_or("—".into(), |r| r.to_string())).text_color(palette.ink3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(left, |d| d.opacity(0.55))
                    .when(mine == Some(i), |d| d.font_weight(FontWeight::BOLD))
                    .child(quake_text(&p.name, palette)),
            )
            .children(columns.iter().map(|&c| {
                let value = c.value(p);
                let none = c.item().is_some() && value == "0";
                number(c.width(), value)
                    .when(matches!(c, Column::Score | Column::Time), |d| {
                        d.font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(none, |d| d.text_color(palette.ink3))
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.matches.player = Some(i);
                cx.notify();
            }))
    }
}

/// A number of the table of players.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Column {
    Score,
    /// The best time of a race.
    Time,
    Kills,
    Deaths,
    /// Both in one, for a narrow window.
    KillsDeaths,
    Ratio,
    Dealt,
    Taken,
    Captures,
    /// The captures of Harvester.
    Skulls,
    Defends,
    Assists,
    Thaws,
    Item(Item),
}

impl Column {
    fn width(self) -> f32 {
        match self {
            Self::Score => 48.,
            Self::Time => 90.,
            Self::Kills | Self::Ratio => 44.,
            Self::Deaths => 52.,
            Self::KillsDeaths => 62.,
            Self::Dealt | Self::Taken => 60.,
            Self::Captures | Self::Skulls | Self::Defends | Self::Assists => 62.,
            Self::Thaws => 74.,
            Self::Item(_) => 28.,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Score => tr!("Score", "Счёт"),
            Self::Time => tr!("Best time", "Лучшее время"),
            Self::Kills => tr!("Kills", "Фраги"),
            Self::Deaths => tr!("Deaths", "Смерти"),
            Self::KillsDeaths => tr!("K / D", "Ф / С"),
            Self::Ratio => "K/D",
            Self::Dealt => tr!("Dealt", "Нанёс"),
            Self::Taken => tr!("Taken", "Получил"),
            Self::Captures => tr!("Captures", "Захваты"),
            Self::Skulls => tr!("Skulls", "Черепа"),
            Self::Defends => tr!("Defends", "Защиты"),
            Self::Assists => tr!("Assists", "Помощь"),
            Self::Thaws => tr!("Thawed", "Разморозил"),
            Self::Item(item) => item.short(),
        }
    }

    fn value(self, p: &Player) -> String {
        match self {
            Self::Score => p.score.to_string(),
            Self::Time => race_clock(p.race_time()),
            Self::Kills => p.kills.to_string(),
            Self::Deaths => p.deaths.to_string(),
            Self::KillsDeaths => format!("{} / {}", p.kills, p.deaths),
            Self::Ratio => format!("{:.2}", p.ratio()),
            Self::Dealt => p.dealt.to_string(),
            Self::Taken => p.taken.to_string(),
            Self::Captures | Self::Skulls => p.medal(CAPTURES).to_string(),
            Self::Defends => p.medal(DEFENDS).to_string(),
            Self::Assists => p.medal(ASSISTS).to_string(),
            Self::Thaws => p.thaws.to_string(),
            Self::Item(item) => p.item(item).map_or(0, |i| i.times).to_string(),
        }
    }

    fn item(self) -> Option<Item> {
        match self {
            Self::Item(item) => Some(item),
            _ => None,
        }
    }
}

/// What the table shows in a mode; of the items those that `all` have taken.
/// The columns that can be missed go one by one until the rest fits `room`.
fn columns(mode: Mode, room: f32, all: &Player) -> Vec<Column> {
    use Column::*;
    const GREEN: Column = Item(matches::Item::GreenArmor);
    const YELLOW: Column = Item(matches::Item::YellowArmor);
    let mut columns = match mode {
        Mode::Race => vec![Time],
        Mode::ClanArena => vec![Score, Dealt, Taken, Kills, Deaths, Ratio],
        Mode::CaptureTheFlag | Mode::OneFlag | Mode::AttackDefend => {
            vec![Score, Captures, Defends, Assists, Kills, Deaths, Dealt]
        }
        Mode::Harvester => vec![Score, Skulls, Defends, Assists, Kills, Deaths, Dealt],
        Mode::FreezeTag => vec![Score, Kills, Deaths, Thaws, Dealt, Taken],
        Mode::Duel | Mode::TeamDeathmatch => {
            let great = [
                Item(matches::Item::MegaHealth),
                Item(matches::Item::RedArmor),
                YELLOW,
                GREEN,
            ];
            let taken = |c: &Column| c.item().is_some_and(|i| all.item(i).is_some());
            let mut columns = vec![Score, Kills, Deaths, Dealt, Taken];
            columns.extend(great.into_iter().filter(taken));
            columns
        }
        _ => vec![Score, Kills, Deaths, Ratio, Dealt, Taken],
    };
    // Clan Arena is about the damage, the other modes about the frags.
    let less: &[Column] = if mode == Mode::ClanArena {
        &[Ratio, Taken, Kills, KillsDeaths, Dealt]
    } else {
        &[
            Ratio,
            Taken,
            Kills,
            Dealt,
            Assists,
            Defends,
            GREEN,
            KillsDeaths,
            YELLOW,
        ]
    };
    let room = room - NAME_WIDTH - 30. - COLUMN_GAP * 3.;
    for &column in less {
        let width: f32 = columns.iter().map(|c| c.width() + COLUMN_GAP).sum();
        if width <= room {
            break;
        }
        // The kills and the deaths are put into one before they go.
        if column == Kills {
            columns.retain(|&c| c != Deaths);
            if let Some(kills) = columns.iter_mut().find(|c| **c == Kills) {
                *kills = KillsDeaths;
            }
        } else {
            columns.retain(|&c| c != column);
        }
    }
    columns
}

/// The places in the table by teams, the winning one first and those of no
/// team last; all together in a mode without teams.
fn groups(m: &Match, players: &[Player]) -> Vec<(Option<u8>, Vec<usize>)> {
    let Some((red, blue)) = m.teams else {
        return vec![(None, (0..players.len()).collect())];
    };
    let order = if blue > red { [2, 1, 0] } else { [1, 2, 0] };
    order
        .into_iter()
        .map(|team| {
            let members = (0..players.len()).filter(|&i| players[i].team == team);
            (Some(team), members.collect::<Vec<_>>())
        })
        .filter(|(_, members)| !members.is_empty())
        .collect()
}

/// The two who played a duel, oneself first.
fn duelists(m: &Match, players: &[Player], mine: Option<usize>) -> Option<[usize; 2]> {
    if m.mode != Mode::Duel {
        return None;
    }
    let played = |p: &Player| p.rank.is_some() || p.kills + p.deaths + p.dealt > 0;
    let mut pair: Vec<usize> = (0..players.len())
        .filter(|&i| played(&players[i]))
        .collect();
    // Stable, so the others stay by their places.
    pair.sort_by_key(|&i| Some(i) != mine);
    match pair[..] {
        [a, b, ..] => Some([a, b]),
        _ => None,
    }
}

const RED: u32 = 0xd83a34;
const BLUE: u32 = 0x2f7fd6;

/// A team's colour for text and lines.
fn team_color(team: u8, palette: &Palette) -> Hsla {
    let (light, dark) = match team {
        1 => (0xc4281f, 0xff6a5f),
        2 => (0x1a6fc4, 0x6cb8ff),
        _ => return palette.ink3,
    };
    rgb(if palette.dark { dark } else { light }).into()
}

fn team_name(team: u8) -> &'static str {
    match team {
        1 => tr!("Red", "Красные"),
        2 => tr!("Blue", "Синие"),
        _ => tr!("No team", "Вне команд"),
    }
}

/// The line over a team's players: its name and score.
fn team_head(m: &Match, team: u8, palette: &Palette) -> Div {
    let color = team_color(team, palette);
    let score = match (team, m.teams) {
        (1, Some((red, _))) => Some(red),
        (2, Some((_, blue))) => Some(blue),
        _ => None,
    };
    h_flex()
        .w_full()
        .h(sc(30.))
        .mt_2()
        .px_2()
        .gap_2()
        .rounded(px(6.))
        .bg(palette.tint(color))
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(div().flex_1().min_w_0().truncate().child(team_name(team)))
        .children(score.map(|score| div().flex_none().child(score.to_string())))
}

/// Among many who play for themselves a lower place is not a defeat: the
/// second and the third are marked, the rest left plain.
pub(crate) fn outcome_color(m: &Match, palette: &Palette) -> Hsla {
    match (m.outcome, m.me.as_ref().and_then(|me| me.rank)) {
        (Outcome::Win, _) => palette.good,
        (Outcome::Loss, _) if m.has_sides() => palette.bad,
        (Outcome::Loss, Some(2 | 3)) => palette.warn,
        _ => palette.idle,
    }
}

/// Under white text.
fn banner_color(m: &Match) -> Hsla {
    let color = match (m.outcome, m.me.as_ref().and_then(|me| me.rank)) {
        (Outcome::Win, _) => 0x1f8f4e,
        (Outcome::Loss, _) if m.has_sides() => 0xb8322c,
        (Outcome::Loss, Some(2 | 3)) => 0xa16207,
        _ => 0x6b6560,
    };
    rgb(color).into()
}

/// `Win`, or the place where many play for themselves.
pub(crate) fn result(m: &Match) -> String {
    let place = m.me.as_ref().and_then(|me| me.rank);
    match (m.outcome, place) {
        (Outcome::Quit, _) => tr!("Left", "Выход").into(),
        (_, Some(place)) if !m.has_sides() => tr!(
            format!("{} place", ordinal(place)),
            format!("{place}-е место")
        ),
        (Outcome::Win, _) => tr!("Win", "Победа").into(),
        (Outcome::Loss, _) => tr!("Loss", "Поражение").into(),
    }
}

/// The player's kills and deaths, or the time of a race; none for a match left.
pub(crate) fn own_numbers(m: &Match) -> Option<String> {
    let me = m.me.as_ref()?;
    Some(if m.mode == Mode::Race {
        race_clock(me.race_time())
    } else {
        format!("{} / {}", me.kills, me.deaths)
    })
}

/// `1st`, `22nd`, `13th`.
fn ordinal(n: u32) -> String {
    let end = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// `6:58`, `1:02:03`.
pub(crate) fn clock(seconds: u32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// `42.345`, `1:02.345`; a dash for who did not finish.
fn race_clock(time: Option<u32>) -> String {
    let Some(ms) = time else {
        return "—".into();
    };
    let (minutes, seconds, ms) = (ms / 60_000, ms / 1000 % 60, ms % 1000);
    if minutes > 0 {
        format!("{minutes}:{seconds:02}.{ms:03}")
    } else {
        format!("{seconds}.{ms:03}")
    }
}

/// How long an item lay there: `3.2 s`.
fn waited(item: Option<&ItemStats>) -> String {
    let Some(ms) = item.and_then(|i| i.delay) else {
        return String::new();
    };
    let seconds = format!("{:.1}", ms as f32 / 1000.);
    tr!(
        format!("{seconds} s"),
        format!("{} с", seconds.replace('.', ","))
    )
}

pub(crate) fn pill(text: String, color: Hsla) -> Div {
    div()
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(color)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

pub(crate) fn block(palette: &Palette, title: String) -> Div {
    v_flex().w_full().gap_2().child(
        div()
            .truncate()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.ink)
            .child(title),
    )
}

pub(crate) fn row_of(palette: &Palette, height: f32) -> Div {
    h_flex()
        .w_full()
        .h(sc(height))
        .px_2()
        .gap_2()
        .border_b_1()
        .border_color(palette.stroke)
}

pub(crate) fn cell(width: f32, text: impl Into<SharedString>) -> Div {
    div().flex_none().w(sc(width)).child(text.into())
}

pub(crate) fn number(width: f32, value: impl ToString) -> Div {
    cell(width, value.to_string()).text_right()
}

/// Two sides by one number.
struct Compared {
    label: SharedString,
    /// The colour of what is compared: an item, a weapon.
    dot: Option<Hsla>,
    values: [f32; 2],
    texts: [String; 2],
    notes: [String; 2],
    /// The bars, 0–1.
    bars: [f32; 2],
}

/// The bars of a count are the shares of the two in their sum.
fn compared(label: &'static str, dot: Option<Hsla>, counts: [u32; 2]) -> Compared {
    let values = counts.map(|n| n as f32);
    let sum = (values[0] + values[1]).max(1.);
    Compared {
        label: label.into(),
        dot,
        values,
        texts: counts.map(|n| n.to_string()),
        notes: Default::default(),
        bars: values.map(|n| n / sum),
    }
}

/// Lines with the bars of two sides growing from the middle, where the name
/// of what is compared stands; nothing without lines. A narrow window has no
/// room for the notes.
fn render_versus(
    lines: Vec<Compared>,
    title: Option<&'static str>,
    colors: [Hsla; 2],
    wide: bool,
    palette: &Palette,
) -> Div {
    if lines.is_empty() {
        return div();
    }
    let lines = lines.into_iter().map(|line| {
        let half = |side: usize| {
            let leads = line.values[side] >= line.values[1 - side];
            let bar = div()
                .flex()
                .flex_1()
                .h(px(8.))
                .rounded_full()
                .bg(palette.hover)
                .when(side == 0, |d| d.justify_end())
                .child(
                    div()
                        .h_full()
                        .w(relative(line.bars[side].clamp(0., 1.)))
                        .rounded_full()
                        .bg(colors[side].opacity(if leads { 1. } else { 0.5 })),
                );
            let value = cell(48., line.texts[side].clone())
                .when(side == 0, |d| d.text_right())
                .text_color(if leads { palette.ink } else { palette.ink2 })
                .when(leads, |d| d.font_weight(FontWeight::BOLD));
            let note = wide.then(|| {
                cell(44., line.notes[side].clone())
                    .when(side == 1, |d| d.text_right())
                    .text_xs()
                    .text_color(palette.ink3)
            });
            let half = h_flex().flex_1().min_w_0().gap_2();
            if side == 0 {
                half.children(note).child(value).child(bar)
            } else {
                half.child(bar).child(value).children(note)
            }
        };
        h_flex()
            .w_full()
            .h(sc(28.))
            .gap_2()
            .text_sm()
            .child(half(0))
            .child(
                h_flex()
                    .flex_none()
                    .w(sc(132.))
                    .gap_1p5()
                    .justify_center()
                    .text_xs()
                    .text_color(palette.ink2)
                    .children(
                        line.dot
                            .map(|dot| div().flex_none().size(px(8.)).rounded_full().bg(dot)),
                    )
                    .child(div().min_w_0().truncate().child(line.label.clone())),
            )
            .child(half(1))
    });
    v_flex()
        .w_full()
        .children(title.map(|title| {
            div()
                .pb_1()
                .text_xs()
                .text_center()
                .text_color(palette.ink3)
                .child(title)
        }))
        .children(lines)
}

/// Who took the items, of two sides; none on a map without them.
fn compared_items(
    a: &Player,
    b: &Player,
    colors: [Hsla; 2],
    wide: bool,
    palette: &Palette,
) -> Option<Div> {
    let lines: Vec<Compared> = Item::ALL
        .iter()
        .filter(|(item, _)| a.item(*item).is_some() || b.item(*item).is_some())
        .map(|&(item, _)| {
            let taken = [a.item(item), b.item(item)];
            let counts = taken.map(|i| i.map_or(0, |i| i.times));
            Compared {
                notes: taken.map(waited),
                ..compared(item.label(), Some(item_color(item, palette)), counts)
            }
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    let timed = wide && lines.iter().any(|l| l.notes.iter().any(|n| !n.is_empty()));
    Some(
        v_flex()
            .w_full()
            .gap_1()
            .child(render_versus(
                lines,
                Some(tr!("Items taken", "Взято предметов")),
                colors,
                wide,
                palette,
            ))
            .when(timed, |d| d.child(delay_note(palette).text_center())),
    )
}

fn delay_note(palette: &Palette) -> Div {
    div().text_xs().text_color(palette.ink3).child(tr!(
        "Seconds: how long after an item returned it was taken, on average",
        "Секунды: через сколько после появления предмет в среднем забирали"
    ))
}

/// The teams against each other.
fn render_teams(m: &Match, players: &[Player], wide: bool, palette: &Palette) -> Div {
    let [red, blue] = [1, 2].map(|team| Player::sum(players.iter().filter(|p| p.team == team)));
    let colors = [1, 2].map(|team| team_color(team, palette));
    let of =
        |label, number: fn(&Player) -> u32| compared(label, None, [number(&red), number(&blue)]);
    let captures = |p: &Player| p.medal(CAPTURES);
    let mut lines = Vec::new();
    match m.mode {
        Mode::CaptureTheFlag | Mode::OneFlag | Mode::AttackDefend => lines.extend([
            of(tr!("Captures", "Захваты флага"), captures),
            of(tr!("Flags taken", "Взято флагов"), |p| p.flags),
            of(tr!("Defends", "Защиты"), |p| p.medal(DEFENDS)),
            of(tr!("Assists", "Помощь"), |p| p.medal(ASSISTS)),
        ]),
        Mode::Harvester => lines.push(of(tr!("Skulls", "Черепа"), captures)),
        Mode::FreezeTag => lines.push(of(tr!("Thawed", "Разморожено"), |p| p.thaws)),
        _ => {}
    }
    lines.push(of(tr!("Kills", "Фраги"), |p| p.kills));
    lines.push(of(tr!("Damage", "Урон"), |p| p.dealt));
    let name = |side: usize| {
        div()
            .font_weight(FontWeight::BOLD)
            .text_color(colors[side])
            .child(team_name(side as u8 + 1))
    };
    block(palette, tr!("Teams", "Команды").into())
        .child(
            h_flex()
                .w_full()
                .justify_between()
                .text_sm()
                .child(name(0))
                .child(name(1)),
        )
        .child(render_versus(lines, None, colors, wide, palette))
        .children(compared_items(&red, &blue, colors, wide, palette))
}

/// The colour of an item in the game, readable on the theme's ground.
fn item_color(item: Item, palette: &Palette) -> Hsla {
    let (light, dark) = match item {
        Item::MegaHealth => (0x1a7fd1, 0x6cb8ff),
        Item::RedArmor => (0xc4281f, 0xff5a4f),
        Item::YellowArmor => (0xa16207, 0xf5c04a),
        Item::GreenArmor => (0x1f8f4e, 0x56d68f),
        Item::Quad => (0x4b3fe0, 0x9a95ff),
        Item::BattleSuit => (0x95600a, 0xe8b45a),
        Item::Haste => (0xc2570c, 0xff9a40),
        Item::Invisibility => (0x6b6560, 0xb8b2ab),
        Item::Regeneration => (0xc42b6a, 0xff6fa8),
    };
    rgb(if palette.dark { dark } else { light }).into()
}

/// How much of the items of the match a player had; none on a map without
/// them (and in the modes that take them away). `note`: with a line on what
/// the seconds are; the teams' comparison has it too.
fn render_items(
    p: &Player,
    all: &Player,
    wide: bool,
    note: bool,
    palette: &Palette,
) -> Option<Div> {
    let tiles: Vec<Div> = Item::ALL
        .iter()
        .filter_map(|&(item, _)| {
            let total = all.item(item)?.times;
            let color = item_color(item, palette);
            let times = p.item(item).map_or(0, |i| i.times);
            let share = times as f32 / total.max(1) as f32;
            Some(
                v_flex()
                    .min_w_0()
                    .px_2p5()
                    .py_2()
                    .gap_1()
                    .rounded(px(8.))
                    .bg(palette.hover)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .text_xs()
                            .text_color(palette.ink2)
                            .child(div().flex_none().size(px(8.)).rounded_full().bg(color))
                            .child(div().min_w_0().truncate().child(item.label())),
                    )
                    .child(
                        h_flex()
                            .items_baseline()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(sc(20.))
                                    .line_height(sc(26.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(palette.ink)
                                    .child(times.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(palette.ink3)
                                    .child(tr!(format!("of {total}"), format!("из {total}"))),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(palette.ink2)
                                    .child(waited(p.item(item))),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(palette.stroke)
                            .child(div().h_full().w(relative(share)).rounded_full().bg(color)),
                    ),
            )
        })
        .collect();
    if tiles.is_empty() {
        return None;
    }
    let title = tr!("Items", "Предметы");
    let timed = p.items.iter().any(|i| i.delay.is_some());
    Some(
        block(palette, format!("{title} · {}", strip_colors(&p.name)))
            .child(
                div()
                    .grid()
                    .grid_cols(if wide { 4 } else { 2 })
                    .w_full()
                    .gap_2()
                    .children(tiles),
            )
            .when(note && timed, |d| d.child(delay_note(palette))),
    )
}

/// The numbers of a player that matter in the mode: `(name, value, colour)`.
fn tiles(
    m: &Match,
    p: &Player,
    details: Option<&Details>,
    palette: &Palette,
) -> Vec<(&'static str, String, Hsla)> {
    // Which of the two is the larger tells at a glance.
    let compare = |a: u32, b: u32| {
        if a >= b { palette.good } else { palette.bad }
    };
    let tile = |column: Column| {
        let color = match column {
            Column::Ratio => compare(p.kills, p.deaths),
            Column::Dealt => compare(p.dealt, p.taken),
            _ => palette.ink,
        };
        (column.title(), column.value(p), color)
    };
    let streak = (tr!("Streak", "Серия"), p.streak.to_string(), palette.ink);
    use Column::*;
    let of = |columns: &[Column]| columns.iter().map(|&c| tile(c)).collect::<Vec<_>>();
    match m.mode {
        Mode::Race => {
            let times = details.map_or(&[][..], |d| &d.players).iter();
            let best = times.filter_map(Player::race_time).min();
            let mut tiles = of(&[Time]);
            if let (Some(best), Some(own)) = (best, p.race_time()) {
                let behind = own.saturating_sub(best);
                if behind > 0 {
                    tiles.push((
                        tr!("Behind the best", "Отставание от лучшего"),
                        format!("+{}", race_clock(Some(behind))),
                        palette.ink,
                    ));
                }
            }
            tiles
        }
        Mode::ClanArena => {
            let mut tiles = of(&[Dealt, Taken, Kills, Deaths, Ratio]);
            tiles.push(streak);
            tiles
        }
        Mode::CaptureTheFlag | Mode::OneFlag | Mode::AttackDefend => {
            of(&[Captures, Defends, Assists, Kills, Deaths, Dealt])
        }
        Mode::Harvester => of(&[Skulls, Defends, Assists, Kills, Deaths, Dealt]),
        Mode::FreezeTag => of(&[Kills, Deaths, Thaws, Ratio, Dealt, Taken]),
        _ => {
            let mut tiles = of(&[Kills, Deaths, Ratio, Dealt, Taken]);
            tiles.push(streak);
            tiles
        }
    }
}

/// The numbers of a player, the medals and the rivals; of a duel, whose
/// numbers are compared above, only the medals, if any.
fn render_player(
    m: &Match,
    p: &Player,
    own: bool,
    duel: bool,
    star: Option<Button>,
    details: Option<&Details>,
    palette: &Palette,
) -> Option<Div> {
    if duel && p.medals.is_empty() {
        return None;
    }
    let tile = |label: &'static str, value: String, color: Hsla| {
        v_flex()
            .flex_1()
            .min_w(sc(66.))
            .px_2p5()
            .py_2()
            .rounded(px(8.))
            .bg(palette.hover)
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(label),
            )
            .child(
                div()
                    .text_size(sc(20.))
                    .line_height(sc(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(color)
                    .child(value),
            )
    };
    let (victim, killer) = details
        .filter(|_| !duel)
        .map_or((None, None), |d| d.rivals(&p.id));
    let rival = |label: &'static str, rival: Rival| {
        h_flex()
            .min_w_0()
            .gap_1p5()
            .text_sm()
            .child(div().flex_none().text_color(palette.ink3).child(label))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(quake_text(&rival.name, palette)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(palette.ink2)
                    .child(format!("× {}", rival.times)),
            )
    };
    let title = if duel {
        let medals = tr!("Medals", "Медали");
        format!("{medals} · {}", strip_colors(&p.name))
    } else if own {
        tr!("Your result", "Ваш результат").to_owned()
    } else {
        strip_colors(&p.name)
    };
    let numbers = if duel {
        Vec::new()
    } else {
        tiles(m, p, details, palette)
    };
    let title = h_flex()
        .gap_1()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.ink)
                .child(title),
        )
        .children(star);
    let shown = v_flex()
        .w_full()
        .gap_2()
        .child(title)
        .when(!numbers.is_empty(), |d| {
            d.child(
                h_flex().w_full().flex_wrap().gap_2().children(
                    numbers
                        .into_iter()
                        .map(|(label, value, color)| tile(label, value, color)),
                ),
            )
        })
        .when(!p.medals.is_empty(), |d| {
            d.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_1p5()
                    .children(p.medals.iter().map(|(name, times)| {
                        h_flex()
                            .gap_1p5()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(palette.tint(palette.warn))
                            .text_xs()
                            .text_color(palette.ink)
                            .child(
                                Icon::new(IconName::Medal)
                                    .size(px(12.))
                                    .text_color(palette.warn),
                            )
                            .child(*name)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("× {times}")),
                            )
                    })),
            )
        })
        .when(victim.is_some() || killer.is_some(), |d| {
            d.child(
                h_flex()
                    .w_full()
                    .flex_wrap()
                    .gap_x_5()
                    .gap_y_1()
                    .children(victim.map(|r| rival(tr!("Favourite victim:", "Любимая жертва:"), r)))
                    .children(killer.map(|r| rival(tr!("Nemesis:", "Главный обидчик:"), r))),
            )
        });
    Some(shown)
}

/// The frags as they came: of the chosen player and of the best ones, or of
/// the player and of the teams. A race has none.
fn render_course(
    m: &Match,
    details: &Details,
    chosen: Option<usize>,
    palette: &Palette,
) -> Option<Div> {
    if m.mode == Mode::Race {
        return None;
    }
    // Every bot has the id 0, so their frags cannot be told apart.
    let known = |&i: &usize| !matches!(details.players[i].id.as_str(), "" | "0");
    let of = |i: usize, color: Hsla| {
        let p = &details.players[i];
        (strip_colors(&p.name), color, details.progress(&p.id))
    };
    let own = chosen.filter(known);
    type Line = (String, Hsla, Vec<(u32, i32)>);
    let mut lines: Vec<Line> = if m.teams.is_some() {
        // The accent may be the red of a team.
        [2, 1]
            .map(|team| {
                let name = team_name(team).to_owned();
                (name, team_color(team, palette), details.team_progress(team))
            })
            .into_iter()
            .chain(own.map(|i| of(i, palette.ink)))
            .collect()
    } else {
        let colors = [
            palette.mode(Mode::Duel),
            palette.mode(Mode::FreeForAll),
            palette.mode(Mode::TeamDeathmatch),
        ];
        (0..details.players.len())
            .filter(|&i| Some(i) != chosen)
            .filter(known)
            .take(FOLLOWED)
            .zip(colors)
            .chain(own.map(|i| (i, palette.accent)))
            .map(|(i, color)| of(i, color))
            .collect()
    };
    lines.retain(|(_, _, line)| line.len() > 1);
    if lines.is_empty() || m.length == 0 {
        return None;
    }
    let values = || {
        lines
            .iter()
            .flat_map(|(_, _, line)| line.iter().map(|p| p.1))
    };
    let (low, high) = (values().min()?, values().max()?.max(1));
    let steps: Vec<_> = lines
        .iter()
        .map(|(_, color, line)| (*color, steps(line, m.length, low, high)))
        .collect();
    // The chosen one is drawn last, over the others, and named first.
    lines.reverse();
    let legend = lines.iter().map(|(name, color, _)| {
        h_flex()
            .min_w_0()
            .max_w(sc(190.))
            .gap_1p5()
            .text_xs()
            .text_color(palette.ink2)
            .child(
                div()
                    .flex_none()
                    .w(px(12.))
                    .h(px(3.))
                    .rounded_full()
                    .bg(*color),
            )
            .child(div().min_w_0().truncate().child(name.clone()))
    });
    let small = |text: String| div().text_xs().text_color(palette.ink3).child(text);
    Some(
        block(
            palette,
            tr!("Frags over the match", "Фраги по ходу матча").into(),
        )
        .child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_x_4()
                .gap_y_1()
                .children(legend),
        )
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .items_stretch()
                .child(
                    v_flex()
                        .flex_none()
                        .w(sc(24.))
                        .justify_between()
                        .items_end()
                        .child(small(high.to_string()))
                        .child(small(low.to_string())),
                )
                .child(course_chart(steps, palette.stroke).flex_1().h(sc(150.))),
        )
        .child(
            h_flex()
                .w_full()
                .pl(sc(32.))
                .justify_between()
                .child(small("0:00".into()))
                .child(small(clock(m.length / 2)))
                .child(small(clock(m.length))),
        ),
    )
}

/// The corners of a line that changes in steps, 0–1 both ways from the
/// bottom left, lasting until the end of the match.
fn steps(line: &[(u32, i32)], length: u32, low: i32, high: i32) -> Vec<(f32, f32)> {
    let x = |at: u32| (at as f32 / length.max(1) as f32).min(1.);
    let y = |frags: i32| (frags - low) as f32 / (high - low).max(1) as f32;
    let mut corners: Vec<(f32, f32)> = Vec::with_capacity(line.len() * 2);
    for &(at, frags) in line {
        if let Some(&(_, before)) = corners.last() {
            corners.push((x(at), before));
        }
        corners.push((x(at), y(frags)));
    }
    if let Some(&(_, last)) = corners.last() {
        corners.push((1., last));
    }
    corners
}

fn course_chart(lines: Vec<(Hsla, Vec<(f32, f32)>)>, grid: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let inset = px(2.);
            let (width, height) = (
                bounds.size.width - inset * 2.,
                bounds.size.height - inset * 2.,
            );
            for i in 0..=4 {
                let y = bounds.top() + inset + height * (i as f32 / 4.);
                let line = Bounds::new(point(bounds.left(), y), size(bounds.size.width, px(1.)));
                window.paint_quad(fill(line, grid));
            }
            let last = lines.len().saturating_sub(1);
            for (i, (color, corners)) in lines.into_iter().enumerate() {
                let mut path = PathBuilder::stroke(px(if i == last { 2.25 } else { 1.5 }));
                for (n, (x, y)) in corners.into_iter().enumerate() {
                    let p = point(
                        bounds.left() + inset + width * x,
                        bounds.bottom() - inset - height * y,
                    );
                    if n == 0 {
                        path.move_to(p);
                    } else {
                        path.line_to(p);
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
}

/// The colour of a weapon in the game, readable on the theme's ground.
pub(crate) fn weapon_color(weapon: Weapon, palette: &Palette) -> Hsla {
    let (light, dark) = match weapon {
        Weapon::Gauntlet => (0x1a7fd1, 0x6cb8ff),
        Weapon::MachineGun => (0xa16207, 0xf5e04a),
        Weapon::Shotgun => (0xc2570c, 0xff9a40),
        Weapon::Grenade => (0x3f7d20, 0x7ccf4e),
        Weapon::Rocket => (0xc4281f, 0xff5a4f),
        Weapon::Lightning => (0x8a7a10, 0xfff3a0),
        Weapon::Railgun => (0x0f8a5f, 0x3fe3a4),
        Weapon::Plasma => (0x8b34d6, 0xc98cff),
        Weapon::HeavyMachineGun => (0x95600a, 0xe8b45a),
        Weapon::Nailgun => (0x0a8bbd, 0x46cff4),
        Weapon::Proximity => (0xc42b6a, 0xff6fa8),
        Weapon::Chaingun => (0x6b6560, 0xb8b2ab),
        Weapon::Bfg => (0x1f8f4e, 0x56d68f),
    };
    rgb(if palette.dark { dark } else { light }).into()
}

fn render_weapons(p: &Player, wide: bool, palette: &Palette) -> Div {
    let mut weapons: Vec<&WeaponStats> = p.weapons.iter().collect();
    weapons.sort_by_key(|w| std::cmp::Reverse(w.dealt));
    let head = row_of(palette, 28.)
        .text_xs()
        .text_color(palette.ink3)
        .child(cell(130., tr!("Weapon", "Оружие")))
        .child(div().flex_1().min_w_0().truncate().child(if wide {
            tr!("Accuracy", "Точность")
        } else {
            tr!("Acc.", "Точн.")
        }))
        .when(wide, |d| {
            d.child(number(96., tr!("Hits / shots", "Попал / всего")))
        })
        .child(number(44., tr!("Kills", "Фраги")))
        .child(number(62., tr!("Damage", "Урон")));
    let rows = weapons.into_iter().map(|w| {
        let color = weapon_color(w.weapon, palette);
        let accuracy = w.accuracy();
        row_of(palette, 34.)
            .text_sm()
            .text_color(palette.ink)
            .child(
                h_flex()
                    .flex_none()
                    .w(sc(130.))
                    .gap_2()
                    .child(div().flex_none().size(px(8.)).rounded_full().bg(color))
                    .child(div().min_w_0().truncate().child(w.weapon.label())),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .children(accuracy.filter(|_| wide).map(|share| {
                        div()
                            .flex_1()
                            .h(px(6.))
                            .rounded_full()
                            .bg(palette.hover)
                            .child(div().h_full().w(relative(share)).rounded_full().bg(color))
                    }))
                    .children(accuracy.map(|share| {
                        let text = cell(40., format!("{:.0} %", share * 100.));
                        text.when(wide, |d| d.text_right())
                    }))
                    .when(accuracy.is_none(), |d| {
                        d.child(div().text_color(palette.ink3).child("—"))
                    }),
            )
            .when(wide, |d| {
                let text = accuracy.map_or(String::new(), |_| format!("{} / {}", w.hits, w.shots));
                d.child(number(96., text).text_color(palette.ink2))
            })
            .child(number(44., w.kills))
            .child(number(62., w.dealt))
    });
    let title = tr!("Weapons", "Оружие");
    block(palette, format!("{title} · {}", strip_colors(&p.name)))
        .child(v_flex().child(head).children(rows))
}

#[cfg(test)]
mod tests {
    use super::{Column, clock, columns, duelists, groups, ordinal, race_clock, steps};
    use crate::matches::{Item, ItemStats, Match, Outcome, Player};
    use crate::servers::Mode;

    fn a_match(mode: Mode, teams: Option<(i32, i32)>) -> Match {
        Match {
            guid: String::new(),
            map: String::new(),
            mode,
            server: String::new(),
            end: String::new(),
            at: 0,
            length: 0,
            teams,
            outcome: Outcome::Quit,
            me: None,
        }
    }

    fn of_team(team: u8, rank: Option<u32>) -> Player {
        Player {
            team,
            rank,
            ..Default::default()
        }
    }

    #[test]
    fn the_columns_go_by_the_mode() {
        let taken = |item| ItemStats {
            item,
            times: 1,
            delay: None,
        };
        let all = Player {
            items: vec![taken(Item::Quad), taken(Item::RedArmor)],
            ..Default::default()
        };
        let red = Column::Item(Item::RedArmor);
        for room in [2000., 510., 300.] {
            assert!(columns(Mode::TeamDeathmatch, room, &all).ends_with(&[red]));
            assert!(!columns(Mode::ClanArena, room, &all).contains(&red));
            assert!(columns(Mode::ClanArena, room, &all).contains(&Column::Dealt));
            assert!(columns(Mode::CaptureTheFlag, room, &all).contains(&Column::Captures));
            assert_eq!(columns(Mode::Race, room, &all), [Column::Time]);
        }
        assert_eq!(
            columns(Mode::FreeForAll, 300., &all),
            [Column::Score, Column::KillsDeaths]
        );
        assert_eq!(
            columns(Mode::CaptureTheFlag, 510., &all),
            [
                Column::Score,
                Column::Captures,
                Column::Defends,
                Column::Assists,
                Column::KillsDeaths
            ]
        );
    }

    #[test]
    fn the_winning_team_goes_first() {
        let players = [
            of_team(1, Some(1)),
            of_team(2, Some(2)),
            of_team(0, None),
            of_team(1, Some(3)),
        ];
        let by = |teams| groups(&a_match(Mode::ClanArena, teams), &players);
        let (red, blue) = ((Some(1), vec![0, 3]), (Some(2), vec![1]));
        let rest = (Some(0), vec![2]);
        assert_eq!(by(Some((4, 10))), [blue.clone(), red.clone(), rest.clone()]);
        assert_eq!(by(Some((10, 4))), [red, blue, rest]);
        assert_eq!(by(None), [(None, vec![0, 1, 2, 3])]);
    }

    #[test]
    fn a_duel_is_of_two_who_played() {
        let duel = a_match(Mode::Duel, None);
        let players = [of_team(0, Some(1)), of_team(0, None), of_team(0, Some(2))];
        assert_eq!(duelists(&duel, &players, Some(2)), Some([2, 0]));
        assert_eq!(duelists(&duel, &players, None), Some([0, 2]));
        assert_eq!(duelists(&duel, &players[..2], None), None);
        let other = a_match(Mode::FreeForAll, None);
        assert_eq!(duelists(&other, &players, None), None);
    }

    #[test]
    fn a_line_goes_in_steps_until_the_end() {
        let line = [(0, 0), (5, 1), (10, -1)];
        assert_eq!(
            steps(&line, 20, -1, 1),
            [
                (0., 0.5),
                (0.25, 0.5),
                (0.25, 1.),
                (0.5, 1.),
                (0.5, 0.),
                (1., 0.)
            ]
        );
        assert!(steps(&[], 20, 0, 0).is_empty());
        // Kills told after the end, a match without length.
        assert!(steps(&[(0, 0), (9, 1)], 0, 0, 1).iter().all(|p| p.0 <= 1.));
    }

    #[test]
    fn writes_places_and_times() {
        let places: Vec<_> = [1, 2, 3, 4, 11, 12, 13, 21, 22, 113].map(ordinal).into();
        assert_eq!(
            places.join(" "),
            "1st 2nd 3rd 4th 11th 12th 13th 21st 22nd 113th"
        );
        assert_eq!(
            [clock(5), clock(418), clock(3723)],
            ["0:05", "6:58", "1:02:03"]
        );
        assert_eq!(
            [Some(42_005), Some(62_345), None].map(race_clock),
            ["42.005", "1:02.345", "—"]
        );
    }
}
