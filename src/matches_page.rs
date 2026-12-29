//! The Matches page: the matches played in Quake Zero on the left, the report
//! of the chosen one on the right (`matches.rs`): the map's picture with the
//! result, the numbers of a player (one's own until another is clicked in the
//! table), the course of the match, the table and the weapons.

use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::scroll::{ScrollableElement as _, Scrollbar};
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::matches::{self, Details, Match, Outcome, Player, Rival, Weapon, WeaponStats};
use crate::servers::{Mode, strip_colors};
use crate::servers_page::quake_text;
use crate::settings::Page;
use crate::theme::{Palette, sc};

/// How many players the chart follows besides the chosen one.
const FOLLOWED: usize = 3;

pub struct Matches {
    /// The last one first.
    pub list: Arc<Vec<Match>>,
    search: Entity<InputState>,
    scroll: UniformListScrollHandle,
    /// The GUID of the match shown.
    selected: Option<String>,
    /// What its files hold, once read.
    details: Option<(String, Result<Details, String>)>,
    /// The player whose numbers are shown, by the place in the table; one's
    /// own without a choice.
    player: Option<usize>,
    /// The picture of the map shown, if the game has one. Only the last one
    /// is kept: unpacked it takes 8 MB.
    picture: Option<(String, Option<Arc<Image>>)>,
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
            search,
            scroll: UniformListScrollHandle::new(),
            selected: None,
            details: None,
            player: None,
            picture: None,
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
            let _ = tx.send_blocking(Msg::Matches(matches::list(&dir)));
        });
    }

    pub fn take_matches(&mut self, list: Vec<Match>, cx: &mut Context<Self>) {
        let last = |list: &[Match]| list.first().map(|m| m.guid.clone());
        let newest = last(&list);
        // A match just played is shown, else the one chosen stays.
        if newest != last(&self.matches.list) || self.matches.shown().is_none() {
            self.matches.selected = newest;
            self.matches.player = None;
        }
        self.matches.list = Arc::new(list);
        self.load_match(cx);
    }

    fn select_match(&mut self, guid: String, cx: &mut Context<Self>) {
        if self.matches.selected.as_ref() != Some(&guid) {
            self.matches.selected = Some(guid);
            self.matches.player = None;
            self.load_match(cx);
        }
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
        if self.matches.picture.as_ref().map(|(m, _)| m) != Some(&map)
            && let Some(install) = &self.install
        {
            let base = install.base();
            self.work(move |tx| {
                let data = matches::picture(&base, &map);
                let _ = tx.send_blocking(Msg::MapPicture(map, data));
            });
        }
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
        if self.matches.shown().is_none_or(|m| m.map != map) {
            return;
        }
        let image = data.map(|data| Arc::new(Image::from_bytes(ImageFormat::Jpeg, data)));
        let old = self.matches.picture.replace((map, image));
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
        let wide = window.viewport_size().width >= sc(1080.);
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
            Some(shown) => self.render_report(shown, wide, palette, cx),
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
        let selected = self.matches.selected.as_ref() == Some(&m.guid);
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
                            .children(m.me.as_ref().map(|me| {
                                div()
                                    .flex_none()
                                    .child(format!("{} / {}", me.kills, me.deaths))
                            })),
                    ),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_match(guid.clone(), cx)))
            .into_any_element()
    }

    fn render_report(
        &self,
        m: &Match,
        wide: bool,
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

        let body = v_flex()
            .p_4()
            .gap_5()
            .children(player.map(|p| {
                let own = my_id == Some(p.id.as_str());
                render_player(p, own, read, palette)
            }))
            .children(read.and_then(|d| render_course(m, d, chosen, palette)))
            .when(!players.is_empty(), |d| {
                d.child(self.render_players(players, chosen, mine, wide, palette, cx))
            })
            .children(
                player
                    .filter(|p| !p.weapons.is_empty())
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
            .child(self.render_banner(m))
            .child(body)
            .into_any_element()
    }

    /// The map's picture with the result over it; the text is white in the
    /// light theme too, as it lies on a shade.
    fn render_banner(&self, m: &Match) -> Div {
        let picture = self
            .matches
            .picture
            .as_ref()
            .filter(|(map, _)| *map == m.map)
            .and_then(|(_, image)| image.clone());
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

    fn render_players(
        &self,
        players: &[Player],
        chosen: Option<usize>,
        mine: Option<usize>,
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let head = row_of(palette, 28.)
            .text_xs()
            .text_color(palette.ink3)
            .child(cell(30., "#"))
            .child(div().flex_1().min_w_0().child(tr!("Player", "Игрок")))
            .child(number(52., tr!("Score", "Счёт")))
            .map(|d| {
                if !wide {
                    return d.child(number(64., tr!("K / D", "Ф / С")));
                }
                d.child(number(44., tr!("Kills", "Фраги")))
                    .child(number(56., tr!("Deaths", "Смерти")))
                    .child(number(44., "K/D"))
                    .child(number(62., tr!("Dealt", "Нанёс")))
                    .child(number(66., tr!("Taken", "Получил")))
            });
        let rows = players.iter().enumerate().map(|(i, p)| {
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
                .child(
                    cell(30., p.rank.map_or("—".into(), |r| r.to_string()))
                        .text_color(palette.ink3),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .children(team_color(p.team).map(|color| {
                            div().flex_none().size(px(8.)).rounded_full().bg(rgb(color))
                        }))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .when(left, |d| d.opacity(0.55))
                                .when(mine == Some(i), |d| d.font_weight(FontWeight::BOLD))
                                .child(quake_text(&p.name, palette)),
                        ),
                )
                .child(number(52., p.score).font_weight(FontWeight::SEMIBOLD))
                .map(|d| {
                    if !wide {
                        return d.child(number(64., format!("{} / {}", p.kills, p.deaths)));
                    }
                    d.child(number(44., p.kills))
                        .child(number(56., p.deaths))
                        .child(number(44., format!("{:.2}", p.ratio())))
                        .child(number(62., p.dealt))
                        .child(number(66., p.taken))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.matches.player = Some(i);
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        block(palette, tr!("Players", "Игроки").into()).child(v_flex().child(head).children(rows))
    }
}

const RED: u32 = 0xd83a34;
const BLUE: u32 = 0x2f7fd6;

fn team_color(team: u8) -> Option<u32> {
    match team {
        1 => Some(RED),
        2 => Some(BLUE),
        _ => None,
    }
}

/// Whether a match is won or lost by all of a side, not a race for places.
fn has_sides(m: &Match) -> bool {
    m.teams.is_some() || m.mode == Mode::Duel
}

/// Among many who play for themselves a lower place is not a defeat: the
/// second and the third are marked, the rest left plain.
fn outcome_color(m: &Match, palette: &Palette) -> Hsla {
    match (m.outcome, m.me.as_ref().and_then(|me| me.rank)) {
        (Outcome::Win, _) => palette.good,
        (Outcome::Loss, _) if has_sides(m) => palette.bad,
        (Outcome::Loss, Some(2 | 3)) => palette.warn,
        _ => palette.idle,
    }
}

/// Under white text.
fn banner_color(m: &Match) -> Hsla {
    let color = match (m.outcome, m.me.as_ref().and_then(|me| me.rank)) {
        (Outcome::Win, _) => 0x1f8f4e,
        (Outcome::Loss, _) if has_sides(m) => 0xb8322c,
        (Outcome::Loss, Some(2 | 3)) => 0xa16207,
        _ => 0x6b6560,
    };
    rgb(color).into()
}

/// `Win`, or the place where many play for themselves.
fn result(m: &Match) -> String {
    let place = m.me.as_ref().and_then(|me| me.rank);
    match (m.outcome, place) {
        (Outcome::Quit, _) => tr!("Left", "Выход").into(),
        (_, Some(place)) if !has_sides(m) => tr!(
            format!("{} place", ordinal(place)),
            format!("{place}-е место")
        ),
        (Outcome::Win, _) => tr!("Win", "Победа").into(),
        (Outcome::Loss, _) => tr!("Loss", "Поражение").into(),
    }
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
fn clock(seconds: u32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

fn pill(text: String, color: Hsla) -> Div {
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

fn block(palette: &Palette, title: String) -> Div {
    v_flex().w_full().gap_2().child(
        div()
            .truncate()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.ink)
            .child(title),
    )
}

fn row_of(palette: &Palette, height: f32) -> Div {
    h_flex()
        .w_full()
        .h(sc(height))
        .px_2()
        .gap_2()
        .border_b_1()
        .border_color(palette.stroke)
}

fn cell(width: f32, text: impl Into<SharedString>) -> Div {
    div().flex_none().w(sc(width)).child(text.into())
}

fn number(width: f32, value: impl ToString) -> Div {
    cell(width, value.to_string()).text_right()
}

/// The numbers of a player, the medals and the rivals.
fn render_player(p: &Player, own: bool, details: Option<&Details>, palette: &Palette) -> Div {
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
    // Which of the two is the larger tells at a glance.
    let compare = |a: u32, b: u32| {
        if a >= b { palette.good } else { palette.bad }
    };
    let (victim, killer) = details.map_or((None, None), |d| d.rivals(&p.id));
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
    let title = if own {
        tr!("Your result", "Ваш результат").to_owned()
    } else {
        strip_colors(&p.name)
    };
    block(palette, title)
        .child(
            h_flex()
                .w_full()
                .flex_wrap()
                .gap_2()
                .child(tile(
                    tr!("Kills", "Фраги"),
                    p.kills.to_string(),
                    palette.ink,
                ))
                .child(tile(
                    tr!("Deaths", "Смерти"),
                    p.deaths.to_string(),
                    palette.ink,
                ))
                .child(tile(
                    "K/D",
                    format!("{:.2}", p.ratio()),
                    compare(p.kills, p.deaths),
                ))
                .child(tile(
                    tr!("Dealt", "Нанёс"),
                    p.dealt.to_string(),
                    compare(p.dealt, p.taken),
                ))
                .child(tile(
                    tr!("Taken", "Получил"),
                    p.taken.to_string(),
                    palette.ink,
                ))
                .child(tile(
                    tr!("Streak", "Серия"),
                    p.streak.to_string(),
                    palette.ink,
                )),
        )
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
        })
}

/// The frags of the chosen player and of the best ones as they came.
fn render_course(
    m: &Match,
    details: &Details,
    chosen: Option<usize>,
    palette: &Palette,
) -> Option<Div> {
    let others = (0..details.players.len()).filter(|&i| Some(i) != chosen);
    // Every bot has the id 0, so their frags cannot be told apart.
    let known = |&i: &usize| !matches!(details.players[i].id.as_str(), "" | "0");
    let colors = [
        palette.mode(Mode::Duel),
        palette.mode(Mode::FreeForAll),
        palette.mode(Mode::TeamDeathmatch),
    ];
    type Line<'a> = (&'a Player, Hsla, Vec<(u32, i32)>);
    let mut lines: Vec<Line> = others
        .filter(known)
        .take(FOLLOWED)
        .zip(colors)
        .chain(chosen.filter(known).map(|i| (i, palette.accent)))
        .map(|(i, color)| {
            let p = &details.players[i];
            (p, color, details.progress(&p.id))
        })
        .filter(|(_, _, line)| line.len() > 1)
        .collect();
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
    let legend = lines.iter().map(|(p, color, _)| {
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
            .child(div().min_w_0().truncate().child(strip_colors(&p.name)))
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
fn weapon_color(weapon: Weapon, palette: &Palette) -> Hsla {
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
    use super::{clock, ordinal, steps};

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
    }
}
