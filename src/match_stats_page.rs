//! The summary on the Matches page: what the matches of the list come to
//! (`match_stats.rs`), all of them or those the search finds.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp};
use crate::match_stats::{self, FOLLOWED, Record, RecordKind, Stats, Tally};
use crate::matches::{self, Encounter, Match};
use crate::matches_page::{block, cell, number, pill, row_of, weapon_color};
use crate::servers_page::quake_text;
use crate::theme::{Palette, sc};

/// The maps shown before "Show all".
const MAPS: usize = 8;
/// The victims and the killers shown.
const RIVALS: usize = 5;

impl QzApp {
    pub fn show_match_stats(&mut self, cx: &mut Context<Self>) {
        self.matches.summary = true;
        self.load_encounters();
        cx.notify();
    }

    /// Reads whom the player met, of the matches it is not known of yet.
    pub fn load_encounters(&mut self) {
        if !self.matches.summary || self.matches.meeting {
            return;
        }
        let new: Vec<Match> = self
            .matches
            .list
            .iter()
            .filter(|m| m.me.is_some() && !self.matches.met.contains_key(&m.guid))
            .cloned()
            .collect();
        let Some(dir) = matches::dir().filter(|_| !new.is_empty()) else {
            return;
        };
        self.matches.meeting = true;
        self.work(move |tx| {
            let met = new
                .iter()
                .map(|m| (m.guid.clone(), matches::encounters(&dir, m)))
                .collect();
            let _ = tx.send_blocking(Msg::Encounters(met));
        });
    }

    pub fn take_encounters(&mut self, met: Vec<(String, Vec<Encounter>)>) {
        self.matches.meeting = false;
        self.matches.met.extend(met);
        // A match may have ended meanwhile.
        self.load_encounters();
    }

    /// `shown`: the matches the search leaves; `search`: what it is.
    pub fn render_match_stats(
        &self,
        shown: &[&Match],
        search: &str,
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stats = Stats::new(shown.iter().copied());
        let dates = match (shown.last(), shown.first()) {
            (Some(first), Some(last)) => format!("{} – {}", date(first.at), date(last.at)),
            _ => String::new(),
        };
        let what = if search.is_empty() {
            tr!("All matches", "Все матчи").to_owned()
        } else {
            tr!(
                format!("Matches found by “{search}”"),
                format!("Матчи по запросу «{search}»")
            )
        };
        let head = v_flex()
            .child(
                div()
                    .text_size(sc(24.))
                    .line_height(sc(32.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(palette.ink)
                    .child(tr!("Summary", "Сводка")),
            )
            .child(div().truncate().text_sm().text_color(palette.ink3).child(
                if dates.is_empty() {
                    what
                } else {
                    format!("{what} · {dates}")
                },
            ));
        let body = v_flex().p_4().gap_5().child(head);
        if shown.is_empty() {
            return body
                .child(
                    div()
                        .text_sm()
                        .text_color(palette.ink2)
                        .child(tr!("Nothing found", "Ничего не найдено")),
                )
                .into_any_element();
        }
        let met = shown.iter().filter_map(|m| self.matches.met.get(&m.guid));
        let rivals = match_stats::rivals(met);
        let body = body
            .child(render_totals(&stats.all, palette))
            .children(render_weeks(&stats, wide, palette))
            .when(!stats.records.is_empty(), |d| {
                d.child(self.render_records(&stats.records, wide, palette, cx))
            })
            .children(render_rivals(&rivals, palette))
            .when(stats.modes.len() > 1, |d| {
                let modes = stats.modes.iter().map(|(mode, tally)| Line {
                    name: mode.label().into(),
                    color: Some(palette.mode(*mode)),
                    search: mode.short().into(),
                    mark: None,
                    tally: *tally,
                });
                let title = tr!("Modes", "Режимы");
                d.child(self.render_tallies(title, modes.collect(), wide, palette, cx))
            })
            .child(self.render_maps(&stats, wide, palette, cx));
        v_flex()
            .id("match-stats")
            .size_full()
            .overflow_y_scrollbar()
            .child(body)
            .into_any_element()
    }

    fn render_records(
        &self,
        records: &[Record],
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let tiles = records.iter().enumerate().map(|(i, r)| {
            let guid = r.guid.clone();
            tile(palette)
                .id(("record", i))
                .cursor_pointer()
                .hover(|d| d.bg(palette.layer_strong))
                .child(label(record_name(r.kind), palette))
                .child(value(record_value(r), palette.ink))
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(palette.ink3)
                        .child(format!("{} · {}", r.map, short_date(r.at))),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.select_match(guid.clone(), cx)))
        });
        block(palette, tr!("Records", "Рекорды").into()).child(
            div()
                .grid()
                .grid_cols(if wide { 4 } else { 2 })
                .w_full()
                .gap_2()
                .children(tiles),
        )
    }

    fn render_maps(
        &self,
        stats: &Stats,
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let marks = stats.best_and_worst();
        let all = self.matches.all_maps || stats.maps.len() <= MAPS + 1;
        let lines = stats
            .maps
            .iter()
            .enumerate()
            // The best and the worst one are shown always.
            .filter(|&(i, _)| all || i < MAPS || marks.is_some_and(|(b, w)| i == b || i == w))
            .map(|(i, (map, tally))| Line {
                name: map.clone(),
                color: None,
                search: map.clone(),
                mark: match marks {
                    Some((best, _)) if best == i => Some((tr!("best", "лучшая"), palette.good)),
                    Some((_, worst)) if worst == i => Some((tr!("worst", "худшая"), palette.bad)),
                    _ => None,
                },
                tally: *tally,
            })
            .collect();
        self.render_tallies(tr!("Maps", "Карты"), lines, wide, palette, cx)
            .when(!all, |d| {
                d.child(
                    h_flex().child(
                        Button::new("all-maps")
                            .small()
                            .ghost()
                            .label(tr!(
                                format!("Show all {}", stats.maps.len()),
                                format!("Показать все: {}", stats.maps.len())
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.matches.all_maps = true;
                                cx.notify();
                            })),
                    ),
                )
            })
    }

    /// Modes or maps by their numbers; a click searches for one.
    fn render_tallies(
        &self,
        title: &'static str,
        lines: Vec<Line>,
        wide: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let head = row_of(palette, 28.)
            .text_xs()
            .text_color(palette.ink3)
            .child(div().flex_1().min_w_0())
            .child(number(56., tr!("Matches", "Матчи")))
            .child(number(56., tr!("Wins", "Победы")))
            .child(number(44., "K/D"))
            .when(wide, |d| {
                d.child(number(76., tr!("Dmg / min", "Урон / мин")))
            });
        let rows =
            lines.into_iter().map(|line| {
                let Line {
                    name,
                    color,
                    search,
                    mark,
                    tally,
                } = line;
                row_of(palette, 34.)
                    .id(SharedString::from(format!("tally-{search}")))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_sm()
                    .text_color(palette.ink)
                    .hover(|d| d.bg(palette.hover))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .children(color.map(|color| {
                                div().flex_none().size(px(8.)).rounded_full().bg(color)
                            }))
                            .child(div().min_w_0().truncate().child(name))
                            .children(mark.map(|(text, color)| {
                                pill(text.into(), palette.tint(color)).text_color(color)
                            })),
                    )
                    .child(number(56., tally.matches))
                    .child(number(56., percent(tally.win_share())))
                    .child(number(44., format!("{:.2}", tally.ratio())))
                    .when(wide, |d| {
                        let damage = tally.damage_a_minute();
                        d.child(number(
                            76.,
                            damage.map_or("—".into(), |n| format!("{n:.0}")),
                        ))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.search_matches(&search, window, cx);
                    }))
            });
        let rows: Vec<_> = rows.collect();
        block(palette, title.into()).child(v_flex().child(head).children(rows))
    }
}

struct Line {
    name: String,
    color: Option<Hsla>,
    search: String,
    mark: Option<(&'static str, Hsla)>,
    tally: Tally,
}

fn tile(palette: &Palette) -> Div {
    v_flex()
        .min_w_0()
        .px_2p5()
        .py_2()
        .rounded(px(8.))
        .bg(palette.hover)
}

fn label(text: &'static str, palette: &Palette) -> Div {
    div()
        .truncate()
        .text_xs()
        .text_color(palette.ink3)
        .child(text)
}

fn value(text: String, color: Hsla) -> Div {
    div()
        .truncate()
        .text_size(sc(20.))
        .line_height(sc(26.))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(text)
}

fn percent(share: f32) -> String {
    format!("{:.0} %", share * 100.)
}

fn local(at: u64) -> String {
    crate::files::local_time(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at))
}

/// `2026-12-28`.
fn date(at: u64) -> String {
    local(at).chars().take(10).collect()
}

/// `12-28`, `28.12`.
fn short_date(at: u64) -> String {
    let date = date(at);
    match date.split('-').collect::<Vec<_>>()[..] {
        [_, month, day] => tr!(format!("{month}-{day}"), format!("{day}.{month}")),
        _ => date,
    }
}

fn render_totals(all: &Tally, palette: &Palette) -> Div {
    let mut tiles = vec![
        (
            tr!("Matches", "Матчи"),
            all.matches.to_string(),
            palette.ink,
        ),
        (tr!("Wins", "Победы"), percent(all.win_share()), palette.ink),
    ];
    if all.placed > 0 {
        let share = all.top as f32 / all.placed as f32;
        tiles.push((tr!("In the top 3", "В тройке"), percent(share), palette.ink));
    }
    let ratio = all.ratio();
    let color = if ratio >= 1. {
        palette.good
    } else {
        palette.bad
    };
    tiles.push(("K/D", format!("{ratio:.2}"), color));
    if let Some(damage) = all.damage_a_minute() {
        let name = tr!("Damage / min", "Урон / мин");
        tiles.push((name, format!("{damage:.0}"), palette.ink));
    }
    // The minutes of a long time tell nothing and do not fit.
    let hours = all.played / 3600;
    let played = if hours >= 10 {
        tr!(format!("{hours} h"), format!("{hours} ч"))
    } else {
        crate::servers::play_time(all.played as f32)
    };
    tiles.push((tr!("Played", "В игре"), played, palette.ink));
    let tiles = tiles.into_iter().map(|(name, text, color)| {
        tile(palette)
            .child(label(name, palette))
            .child(value(text, color))
    });
    div().grid().grid_cols(3).w_full().gap_2().children(tiles)
}

/// How the numbers go from week to week: that of the last week, the change
/// and the line of all. Nothing of a single week.
fn render_weeks(stats: &Stats, wide: bool, palette: &Palette) -> Option<Div> {
    let (first, last) = match stats.weeks[..] {
        [(first, _), .., (last, _)] => (first, last),
        _ => return None,
    };
    type Of<'a> = Box<dyn Fn(&Tally) -> Option<f32> + 'a>;
    type Show = fn(f32) -> String;
    let whole: Show = |n| format!("{n:.0}");
    let mut kinds: Vec<(&'static str, Hsla, Of, Show)> = vec![
        (
            "K/D",
            palette.accent,
            Box::new(|t| (t.kills > 0).then(|| t.ratio())),
            |n| format!("{n:.2}"),
        ),
        (
            tr!("Kills / min", "Фраги / мин"),
            palette.accent,
            Box::new(Tally::kills_a_minute),
            |n| format!("{n:.1}"),
        ),
        (
            tr!("Damage / min", "Урон / мин"),
            palette.accent,
            Box::new(Tally::damage_a_minute),
            whole,
        ),
    ];
    for (i, (weapon, _)) in FOLLOWED.into_iter().enumerate() {
        kinds.push((
            weapon.label(),
            weapon_color(weapon, palette),
            Box::new(move |t| t.accuracy(i)),
            percent,
        ));
    }
    let tiles: Vec<Div> = kinds
        .into_iter()
        .filter_map(|(name, color, of, show)| {
            let points: Vec<(u64, f32)> = stats
                .weeks
                .iter()
                .filter_map(|(week, tally)| Some((*week, of(tally)?)))
                .collect();
            let &[.., (_, before), (_, now)] = &points[..] else {
                return None;
            };
            // Only a change that the numbers shown have too.
            let change = (show(now) != show(before)).then(|| {
                let up = now > before;
                let (arrow, color) = if up {
                    ("▲", palette.good)
                } else {
                    ("▼", palette.bad)
                };
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(color)
                    .child(format!("{arrow} {}", show((now - before).abs())))
            });
            Some(
                tile(palette)
                    .child(label(name, palette))
                    .child(
                        h_flex()
                            .items_baseline()
                            .justify_between()
                            .gap_2()
                            .child(value(show(now), palette.ink))
                            .children(change),
                    )
                    .child(
                        crate::rating::chart(week_line(&points, first, last), color)
                            .w_full()
                            .h(sc(40.)),
                    ),
            )
        })
        .collect();
    if tiles.is_empty() {
        return None;
    }
    let from = |week| short_date(match_stats::week_start(week) + 43_200);
    Some(
        block(palette, tr!("By weeks", "По неделям").into())
            .child(
                div()
                    .grid()
                    .grid_cols(if wide { 3 } else { 2 })
                    .w_full()
                    .gap_2()
                    .children(tiles),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(tr!(
                        format!(
                            "From the week of {} to that of {}; the number is of the last week with enough to count, the arrow the change from the one before",
                            from(first),
                            from(last)
                        ),
                        format!(
                            "С недели {} по неделю {}; число — за последнюю неделю, где данных хватило, стрелка — изменение к предыдущей",
                            from(first),
                            from(last)
                        )
                    )),
            ),
    )
}

/// The values by their weeks, 0–1 both ways; a small change stays small.
fn week_line(points: &[(u64, f32)], first: u64, last: u64) -> Vec<(f32, f32)> {
    let values = || points.iter().map(|p| p.1);
    let low = values().fold(f32::INFINITY, f32::min);
    let high = values().fold(f32::NEG_INFINITY, f32::max);
    let middle = (low + high) / 2.;
    let range = (high - low).max(middle.abs() * 0.1).max(f32::MIN_POSITIVE);
    let whole = last.saturating_sub(first).max(1) as f32;
    points
        .iter()
        .map(|&(week, value)| {
            let x = week.saturating_sub(first) as f32 / whole;
            (x, 0.5 + (value - middle) / range)
        })
        .collect()
}

fn record_name(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::Kills => tr!("Kills", "Фраги"),
        RecordKind::Streak => tr!("Streak", "Серия"),
        RecordKind::Damage => tr!("Damage", "Урон"),
        RecordKind::Ratio => "K/D",
        RecordKind::Excellent => "Excellent",
        RecordKind::Impressive => "Impressive",
        RecordKind::Lightning => "Lightning Gun",
        RecordKind::Railgun => "Railgun",
    }
}

fn record_value(r: &Record) -> String {
    match r.kind {
        RecordKind::Ratio => format!("{:.2}", r.value),
        RecordKind::Lightning | RecordKind::Railgun => percent(r.value),
        _ => format!("{:.0}", r.value),
    }
}

/// Whom the player killed the most, and who killed the player.
fn render_rivals(rivals: &[Encounter], palette: &Palette) -> Option<Div> {
    let column = |title: &'static str, icon: IconName, color: Hsla, of: fn(&Encounter) -> u32| {
        let list = match_stats::most(rivals, RIVALS, of);
        let rows = list.into_iter().map(|e| {
            row_of(palette, 32.)
                .text_sm()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(palette.ink)
                        .child(quake_text(&e.name, palette)),
                )
                .child(
                    cell(76., format!("{} : {}", e.killed, e.killed_by))
                        .text_right()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if e.killed >= e.killed_by {
                            palette.good
                        } else {
                            palette.bad
                        }),
                )
        });
        v_flex()
            .flex_1()
            .min_w(sc(200.))
            .child(
                h_flex()
                    .pb_1()
                    .gap_1p5()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(Icon::new(icon).size(px(13.)).text_color(color))
                    .child(title),
            )
            .children(rows)
    };
    if rivals.is_empty() {
        return None;
    }
    Some(
        block(palette, tr!("Rivals", "Соперники").into())
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .flex_wrap()
                    .gap_x_5()
                    .gap_y_3()
                    .child(column(
                        tr!("Favourite victims", "Любимые жертвы"),
                        IconName::Crosshair,
                        palette.good,
                        |e| e.killed,
                    ))
                    .child(column(
                        tr!("Nemeses", "Главные обидчики"),
                        IconName::Skull,
                        palette.bad,
                        |e| e.killed_by,
                    )),
            )
            .child(div().text_xs().text_color(palette.ink3).child(tr!(
                "You killed them : they killed you",
                "Вы убили : убили вас"
            ))),
    )
}

#[cfg(test)]
mod tests {
    use super::week_line;

    #[test]
    fn a_line_of_weeks_keeps_a_gap_and_a_small_change() {
        let line = week_line(&[(10, 1.), (11, 2.), (14, 1.5)], 10, 14);
        assert_eq!(line, [(0., 0.), (0.25, 1.), (1., 0.5)]);
        let line = week_line(&[(1, 100.), (2, 101.)], 1, 2);
        assert!(line[1].1 < 0.6 && line[1].1 > 0.5);
        // A number that never changes, and a week before the first one.
        assert_eq!(week_line(&[(1, 0.), (2, 0.)], 1, 2), [(0., 0.5), (1., 0.5)]);
    }
}
