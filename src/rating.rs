//! The player's rating on QLStats (`qlstats.rs`): the card over the game's,
//! with the number, its change and a small chart, the window with all modes
//! that a click on it opens, and when the site is asked. All of it is there
//! only with `Prefs::elo` on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Selectable, Sizable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::{Msg, QzApp, scans_servers_by_itself};
use crate::i18n::count;
use crate::qlstats::{
    self, ChartSpan, Extremes, Point as Seen, Problem, RatedMode, RatingInterval, RatingList,
};
use crate::qlstats::{Record, Store};
use crate::self_update::now;
use crate::settings::{Prefs, SettingsPage};
use crate::theme::{Palette, sc};

/// The changes the small charts show.
const SPARK_POINTS: usize = 30;
/// A chart spans at least this much, or a change of 1 would look like a leap.
const MIN_RANGE: i32 = 20;
/// The radius of a chart's dot.
const DOT: f32 = 2.5;
/// The large chart marks each change while they are at least this far apart.
const DOTS_APART: f32 = 9.;
/// A game that quits sooner after the last request asks for nothing.
const AFTER_GAME: u64 = 120;

/// What a request brought.
pub struct Answer {
    /// The account asked about; `None` when Steam has none.
    account: Option<u64>,
    list: RatingList,
    result: Result<qlstats::Ratings, Problem>,
}

#[derive(Default)]
pub struct Ratings {
    /// `None` until the rating is turned on.
    store: Option<Store>,
    /// The Steam accounts of this computer, listed when Settings are opened.
    pub accounts: Vec<u64>,
    loading: bool,
    /// The number of the last request: an answer to an earlier one, for
    /// another account or list, is out of date.
    request: u64,
    /// Unix seconds of the last request, answered or not.
    asked: u64,
    problem: Option<Problem>,
    /// The next request; dropped, it does not come.
    timer: Option<Task<()>>,
}

pub fn mode_label(mode: Option<RatedMode>) -> &'static str {
    match mode {
        None => tr!("The most played", "Где больше игр"),
        Some(mode) => mode.mode().label(),
    }
}

impl QzApp {
    /// The account whose rating is shown: the one set, else the one found.
    fn rating_account(&self) -> Option<u64> {
        qlstats::steam_id(&self.prefs.elo_account)
            .or_else(|| self.rating.store.as_ref().and_then(|s| s.account))
    }

    fn rating_record(&self) -> Option<&Record> {
        let store = self.rating.store.as_ref()?;
        store.record(self.rating_account()?, self.prefs.elo_list)
    }

    /// At start: the last answer shows at once, the site is asked when due.
    pub fn start_rating(&mut self, cx: &mut Context<Self>) {
        if self.prefs.elo {
            self.rating.store = Some(Store::load());
            self.schedule_rating(cx);
        }
    }

    /// How long until the site is to be asked by itself.
    fn rating_wait(&self) -> Option<Duration> {
        let checked = self.rating_record().map_or(0, |r| r.checked);
        let asked = self.rating.asked.max(checked);
        self.prefs.elo_interval.wait(asked, now())
    }

    fn schedule_rating(&mut self, cx: &mut Context<Self>) {
        self.rating.timer = None;
        if !self.prefs.elo || self.rating.loading || !scans_servers_by_itself() {
            return;
        }
        self.rating.timer = self.rating_wait().map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                this.update(cx, |this, cx| this.check_rating(cx)).ok();
            })
        });
    }

    pub fn check_rating(&mut self, cx: &mut Context<Self>) {
        if !self.prefs.elo {
            return;
        }
        self.rating.request += 1;
        self.rating.loading = true;
        self.rating.asked = now();
        let request = self.rating.request;
        let chosen = qlstats::steam_id(&self.prefs.elo_account);
        let list = self.prefs.elo_list;
        self.work(move |tx| {
            let account = chosen.or_else(|| qlstats::accounts().first().copied());
            let result = account
                .ok_or(Problem::NoAccount)
                .and_then(|id| qlstats::fetch(id, list));
            let answer = Answer {
                account,
                list,
                result,
            };
            let _ = tx.send_blocking(Msg::Rating(request, answer));
        });
        cx.notify();
    }

    pub fn take_rating(&mut self, request: u64, answer: Answer, cx: &mut Context<Self>) {
        if request != self.rating.request || !self.prefs.elo {
            return;
        }
        self.rating.loading = false;
        let keep_history = self.prefs.elo_history;
        let chosen = qlstats::steam_id(&self.prefs.elo_account).is_some();
        if let (Some(store), Some(account)) = (&mut self.rating.store, answer.account) {
            let found = (!chosen).then_some(account);
            let mut changed = found.is_some() && store.account != found;
            store.account = found.or(store.account);
            if let Ok(ratings) = &answer.result {
                store.take(account, answer.list, ratings.clone(), now(), keep_history);
                changed = true;
            }
            if changed {
                store.save();
            }
        }
        self.rating.problem = answer.result.err();
        if let Some(problem) = &self.rating.problem {
            log::warn!("qlstats: {problem:?}");
        }
        self.schedule_rating(cx);
    }

    /// The game started here has quit: its matches may have changed the rating.
    pub fn rating_after_game(&mut self, cx: &mut Context<Self>) {
        if self.prefs.elo
            && self.prefs.elo_interval != RatingInterval::Manual
            && scans_servers_by_itself()
            && now().saturating_sub(self.rating.asked) >= AFTER_GAME
        {
            self.check_rating(cx);
        }
    }

    pub fn list_steam_accounts(&self) {
        self.work(|tx| {
            let _ = tx.send_blocking(Msg::SteamAccounts(qlstats::accounts()));
        });
    }

    // Its settings.

    pub fn set_rating_shown(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.elo = on;
        self.prefs.save();
        if on {
            if self.rating.store.is_none() {
                self.rating.store = Some(Store::load());
            }
            self.rating_source_changed(cx);
        } else {
            self.rating.timer = None;
            self.rating.loading = false;
        }
        cx.notify();
    }

    /// Another account or list is shown: asked for now unless its last
    /// answer is recent.
    fn rating_source_changed(&mut self, cx: &mut Context<Self>) {
        self.rating.problem = None;
        self.rating.asked = 0;
        // An answer under way is for what was shown before.
        self.rating.request += 1;
        self.rating.loading = false;
        if !self.prefs.elo {
            return;
        }
        if self.rating_record().is_none() || self.rating_wait() == Some(Duration::ZERO) {
            self.check_rating(cx);
        } else {
            self.schedule_rating(cx);
        }
    }

    pub fn set_rating_account(&mut self, account: Option<u64>, cx: &mut Context<Self>) {
        let account = account.map(|id| id.to_string()).unwrap_or_default();
        if self.prefs.elo_account != account {
            self.prefs.elo_account = account;
            self.prefs.save();
            self.rating_source_changed(cx);
            cx.notify();
        }
    }

    pub fn set_rating_list(&mut self, list: RatingList, cx: &mut Context<Self>) {
        if self.prefs.elo_list != list {
            self.prefs.elo_list = list;
            self.prefs.save();
            self.rating_source_changed(cx);
            cx.notify();
        }
    }

    pub fn set_rating_interval(&mut self, interval: RatingInterval, cx: &mut Context<Self>) {
        self.prefs.elo_interval = interval;
        self.schedule_rating(cx);
    }

    pub fn set_rating_history(&mut self, on: bool, cx: &mut Context<Self>) {
        self.prefs.elo_history = on;
        self.prefs.save();
        // The rating known already is where the history begins.
        if on
            && let Some(account) = self.rating_account()
            && let Some(record) = self.rating_record().cloned()
            && let Some(store) = &mut self.rating.store
        {
            let list = self.prefs.elo_list;
            store.take(account, list, record.now, record.checked, true);
            store.save();
        }
        cx.notify();
    }

    /// Settings → Reset; the history kept so far stays.
    pub fn reset_rating(&mut self, cx: &mut Context<Self>) {
        let defaults = Prefs::default();
        self.prefs.elo_account = defaults.elo_account;
        self.prefs.elo_mode = defaults.elo_mode;
        self.prefs.elo_list = defaults.elo_list;
        self.prefs.elo_interval = defaults.elo_interval;
        self.prefs.elo_history = defaults.elo_history;
        self.prefs.elo_change = defaults.elo_change;
        self.prefs.elo_chart = defaults.elo_chart;
        self.set_rating_shown(defaults.elo, cx);
    }

    fn open_rating(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let app = cx.entity();
        let view = cx.new(|cx| RatingView {
            app: weak,
            mode: None,
            picked: None,
            chart: Rc::default(),
            _observe: cx.observe(&app, |_, _, cx| cx.notify()),
        });
        window.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title(tr!("My rating", "Мой рейтинг"))
                .width(sc(560.))
                .child(view.clone())
        });
    }

    fn refresh_rating_button(&self, id: &'static str, cx: &mut Context<Self>) -> Button {
        Button::new(id)
            .ghost()
            .xsmall()
            .icon(IconName::RefreshCw)
            .loading(self.rating.loading)
            .tooltip(tr!("Ask QLStats now", "Запросить QLStats сейчас"))
            .on_click(cx.listener(|this, _, _, cx| this.check_rating(cx)))
    }

    /// The card over the game's; none unless turned on.
    pub fn render_rating_card(
        &mut self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.prefs.elo {
            return None;
        }
        let chosen = self.prefs.elo_mode;
        let record = self.rating_record();
        let mode = record.and_then(|r| r.shown_mode(chosen)).or(chosen);

        let app = cx.entity().downgrade();
        let title = mode.map_or("QLStats", |m| m.mode().label());
        let modes = Button::new("rating-mode")
            .ghost()
            .small()
            .compact()
            .font_weight(FontWeight::SEMIBOLD)
            .label(title)
            .dropdown_caret(true)
            .tooltip(tr!("The mode shown", "Какой режим показывать"))
            .dropdown_menu(move |menu, _, _| {
                std::iter::once(None)
                    .chain(RatedMode::ALL.map(Some))
                    .fold(menu, |menu, choice| {
                        let app = app.clone();
                        menu.item(
                            PopupMenuItem::new(mode_label(choice))
                                .checked(choice == chosen)
                                .on_click(move |_, _, cx| {
                                    app.update(cx, |this, cx| {
                                        this.prefs.elo_mode = choice;
                                        this.prefs.save();
                                        cx.notify();
                                    })
                                    .ok();
                                }),
                        )
                    })
            });

        let body = match (record, mode) {
            (Some(record), Some(mode)) => self.rating_body(record, mode, palette, cx),
            _ => self.no_rating(record.is_some(), palette, cx),
        };
        Some(
            v_flex()
                .flex_none()
                .p_3()
                .gap_1()
                .rounded(px(10.))
                .bg(palette.layer)
                .border_1()
                .border_color(palette.stroke)
                .child(
                    h_flex()
                        .justify_between()
                        .child(modes)
                        .child(self.refresh_rating_button("rating-refresh", cx)),
                )
                .child(body)
                .into_any_element(),
        )
    }

    fn rating_body(
        &self,
        record: &Record,
        mode: RatedMode,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let history = self.prefs.elo_history;
        let span = self.prefs.elo_change;
        let change = history.then(|| record.change(mode, span, now())).flatten();
        let rating = record.now.get(&mode);
        let caption = match (rating, change) {
            (None, _) => tr!("no games in this mode", "нет игр в этом режиме").to_owned(),
            (Some(_), Some(0)) => tr!(
                format!("no change {}", span.caption()),
                format!("без изменений {}", span.caption())
            ),
            (Some(_), Some(_)) => span.caption().to_owned(),
            (Some(rating), None) => games(rating.games),
        };
        let mut tip = match rating {
            Some(rating) => format!("{} · {}", mode.mode().label(), games(rating.games)),
            None => mode.mode().label().to_owned(),
        };
        tip.push_str(&format!("\nQLStats, {}", moment(record.checked)));
        // The numbers stay when the site fails; why they are old is told here.
        if let Some(problem) = &self.rating.problem {
            tip.push_str(&format!("\n{}", problem.text()));
        }
        let color = palette.mode(mode.mode());
        let spark = Some(record.points(mode)).filter(|p| history && p.len() > 1);
        let extremes = history.then(|| spread(record, mode)).flatten();
        if let Some(Extremes { low, high }) = extremes {
            tip.push_str(&tr!(
                format!(
                    "\nHighest: {} ({})\nLowest: {} ({})",
                    high.elo,
                    date(high.at),
                    low.elo,
                    date(low.at)
                ),
                format!(
                    "\nМаксимум: {} ({})\nМинимум: {} ({})",
                    high.elo,
                    date(high.at),
                    low.elo,
                    date(low.at)
                )
            ));
        }
        let scale = extremes
            .zip(rating)
            .map(|(e, r)| range_scale(e, r.elo, color, palette));
        let numbers = h_flex()
            .gap_2()
            .justify_between()
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(sc(26.))
                                    .line_height(sc(30.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if rating.is_some() {
                                        palette.ink
                                    } else {
                                        palette.ink3
                                    })
                                    .child(rating.map_or("—".into(), |r| r.elo.to_string())),
                            )
                            .children(change_pill(change, palette)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(palette.ink3)
                            .child(caption),
                    ),
            )
            .children(spark.map(|points| {
                chart(spark_line(points), color)
                    .flex_none()
                    .w(sc(58.))
                    .h(sc(32.))
            }));
        v_flex()
            .id("rating-open")
            .px_1p5()
            .py_1()
            .gap_1p5()
            .rounded(px(7.))
            .cursor_pointer()
            .hover(|d| d.bg(palette.hover))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.open_rating(window, cx)))
            .child(numbers)
            .children(scale)
            .into_any_element()
    }

    /// In place of the number while there is none.
    fn no_rating(&self, answered: bool, palette: &Palette, cx: &Context<Self>) -> AnyElement {
        let problem = self.rating.problem.as_ref();
        let text = if self.rating.loading {
            tr!("Asking QLStats…", "Запрашиваем QLStats…")
        } else if let Some(problem) = problem {
            problem.text()
        } else if answered {
            tr!("No rated games yet", "Рейтинговых игр пока нет")
        } else {
            tr!("Not asked yet", "Ещё не запрашивали")
        };
        let needs_account = !self.rating.loading && problem == Some(&Problem::NoAccount);
        v_flex()
            .px_1p5()
            .gap_1p5()
            .items_start()
            .child(div().text_xs().text_color(palette.ink2).child(text))
            .when(needs_account, |d| {
                d.child(
                    Button::new("rating-account")
                        .small()
                        .outline()
                        .label(tr!("Enter a SteamID…", "Указать SteamID…"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.set_settings_page(SettingsPage::Rating, cx);
                            this.open_settings(window, cx);
                        })),
                )
            })
            .into_any_element()
    }
}

/// The window with all the modes and the chart of one.
struct RatingView {
    app: WeakEntity<QzApp>,
    /// The mode picked here; the card's until then.
    mode: Option<RatedMode>,
    /// The change under the mouse, by its place in the large chart.
    picked: Option<usize>,
    /// Where the large chart was drawn last.
    chart: Rc<Cell<Bounds<Pixels>>>,
    _observe: Subscription,
}

impl RatingView {
    fn pick(&mut self, picked: Option<usize>, cx: &mut Context<Self>) {
        if self.picked != picked {
            self.picked = picked;
            cx.notify();
        }
    }

    fn set_span(&mut self, span: ChartSpan, cx: &mut Context<Self>) {
        self.picked = None;
        self.app
            .update(cx, |app, cx| {
                app.prefs.elo_chart = span;
                app.prefs.save();
                cx.notify();
            })
            .ok();
        cx.notify();
    }

    /// How much of the history the chart shows.
    fn render_spans(&self, shown: ChartSpan, palette: &Palette, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_none()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(palette.ink3)
                    .child(tr!("Changes:", "Изменения:")),
            )
            .children(ChartSpan::ALL.map(|span| {
                let on = span == shown;
                Button::new(SharedString::from(format!("rating-span-{span:?}")))
                    .xsmall()
                    .label(span.label())
                    .tooltip(span.tip())
                    .selected(on)
                    .map(|b| if on { b.outline() } else { b.ghost() })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_span(span, cx)))
            }))
    }

    /// The large chart with its bounds, or why there is none yet.
    fn render_history(
        &self,
        record: &Record,
        mode: RatedMode,
        span: ChartSpan,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let points = record.points(mode);
        let frame = v_flex()
            .p_3()
            .gap_2()
            .rounded(px(8.))
            .bg(palette.layer)
            .border_1()
            .border_color(palette.stroke);
        let small = |text: String| div().text_xs().text_color(palette.ink3).child(text);
        if points.len() < 2 {
            return frame.child(small(tr!(
                format!(
                    "{}: the chart begins with the next change of the rating.",
                    mode.mode().label()
                ),
                format!(
                    "{}: график начнётся со следующего изменения рейтинга.",
                    mode.mode().label()
                )
            )));
        }
        // Of what is shown; the row of the mode below tells those of all.
        let from = span.start(points.len());
        let extremes = match from {
            0 => record.extremes(mode),
            _ => Extremes::among(&points[from..]),
        };
        let extremes = extremes.filter(differ).map(|Extremes { low, high }| {
            let (low, low_at, high, high_at) = (low.elo, date(low.at), high.elo, date(high.at));
            small(tr!(
                format!("lowest {low} ({low_at}) · highest {high} ({high_at})"),
                format!("минимум {low} ({low_at}) · максимум {high} ({high_at})")
            ))
        });
        frame
            .child(
                h_flex()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.ink)
                            .child(mode.mode().label()),
                    )
                    .child(self.render_spans(span, palette, cx)),
            )
            .child(self.render_chart(points, from, palette.mode(mode.mode()), palette, cx))
            .child(
                h_flex()
                    .justify_between()
                    .child(small(date(points[from].at)))
                    .children(extremes)
                    .child(small(date(points[points.len() - 1].at))),
            )
    }

    /// The large chart: a dot at each change since the one at `from`, and
    /// what the one nearest to the mouse was.
    fn render_chart(
        &self,
        points: &[Seen],
        from: usize,
        color: Hsla,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let line = change_line(&points[from..]);
        let picked = self.picked.filter(|&i| i < line.len());
        let note = picked.map(|i| change_note(points, from + i, line[i], palette, cx));
        let (count, area) = (line.len(), self.chart.clone());
        div()
            .id("rating-chart")
            .relative()
            .w_full()
            .h(sc(120.))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let area = area.get();
                let x = (event.position.x - area.left()) / area.size.width.max(px(1.));
                this.pick(nearest(x, count), cx);
            }))
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if !over {
                    this.pick(None, cx);
                }
            }))
            .child(dotted_chart(line, picked, color, palette.ink3, self.chart.clone()).size_full())
            .children(note)
    }
}

impl Render for RatingView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::get(cx);
        let Some(app) = self.app.upgrade() else {
            return div();
        };
        let state = app.read(cx);
        let (Some(account), Some(record)) = (state.rating_account(), state.rating_record()) else {
            return div();
        };
        let history = state.prefs.elo_history;
        let span = state.prefs.elo_change;
        let shown = self.mode.or(record.shown_mode(state.prefs.elo_mode));
        let status = match &state.rating.problem {
            Some(problem) => format!("{} · {}", problem.text(), moment(record.checked)),
            None => tr!(
                format!("Updated {}", moment(record.checked)),
                format!("Обновлено {}", moment(record.checked))
            ),
        };

        let mut rows: Vec<_> = record.now.iter().collect();
        rows.sort_by_key(|(_, r)| std::cmp::Reverse(r.games));
        let rows = rows.into_iter().map(|(&mode, rating)| {
            let selected = Some(mode) == shown;
            let color = palette.mode(mode.mode());
            let change = history.then(|| record.change(mode, span, now())).flatten();
            let points = record.points(mode);
            let mut about = games(rating.games);
            if let Some(e) = history.then(|| spread(record, mode)).flatten() {
                let (low, high) = (e.low.elo, e.high.elo);
                about.push_str(&tr!(
                    format!(" · min {low} · max {high}"),
                    format!(" · мин {low} · макс {high}")
                ));
            }
            h_flex()
                .id(SharedString::from(format!("rating-{mode:?}")))
                .h(sc(40.))
                .px_3()
                .gap_3()
                .rounded(px(7.))
                .cursor_pointer()
                .when(selected, |d| d.bg(palette.layer_strong))
                .hover(|d| d.bg(palette.hover))
                .child(div().flex_none().size(px(8.)).rounded_full().bg(color))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.ink)
                                .child(mode.mode().label()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(palette.ink3)
                                .child(about),
                        ),
                )
                .when(history, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .w(sc(90.))
                            .h(sc(22.))
                            .when(points.len() > 1, |d| {
                                d.child(chart(spark_line(points), color).size_full())
                            }),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .w(sc(64.))
                            .justify_end()
                            .children(change_pill(change, &palette)),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .w(sc(56.))
                        .text_right()
                        .text_size(sc(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink)
                        .child(rating.elo.to_string()),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mode = Some(mode);
                    this.picked = None;
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();

        let big = shown
            .filter(|_| history)
            .map(|mode| self.render_history(record, mode, state.prefs.elo_chart, &palette, cx));
        let ask = self.app.clone();
        v_flex()
            .gap_3()
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(palette.ink)
                                    .child(format!("SteamID {account}")),
                            )
                            .child(div().text_xs().text_color(palette.ink3).child(status)),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_2()
                            .child(
                                Button::new("rating-profile")
                                    .small()
                                    .outline()
                                    .icon(IconName::ExternalLink)
                                    .label(tr!("Profile", "Профиль"))
                                    .tooltip(tr!(
                                        "Opens your page on qlstats.net; the site asks to sign in through Steam",
                                        "Открывает вашу страницу на qlstats.net; сайт просит войти через Steam"
                                    ))
                                    .on_click(move |_, _, cx| {
                                        cx.open_url(&qlstats::profile_url(account))
                                    }),
                            )
                            .child(
                                Button::new("rating-ask")
                                    .small()
                                    .outline()
                                    .icon(IconName::RefreshCw)
                                    .loading(state.rating.loading)
                                    .label(tr!("Refresh", "Обновить"))
                                    .on_click(move |_, _, cx| {
                                        ask.update(cx, |app, cx| app.check_rating(cx)).ok();
                                    }),
                            ),
                    ),
            )
            .children(big)
            .when(rows.is_empty(), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(palette.ink2)
                        .child(tr!("No rated games yet", "Рейтинговых игр пока нет")),
                )
            })
            .child(v_flex().gap_0p5().children(rows))
            .when(history, |d| {
                d.child(div().text_xs().text_color(palette.ink3).child(tr!(
                    format!("The change is shown {}.", match span {
                        qlstats::ChangeSpan::Last => "as of the last one seen",
                        _ => span.caption(),
                    }),
                    format!("Изменение показано {}.", match span {
                        qlstats::ChangeSpan::Last => "последнее из замеченных",
                        _ => span.caption(),
                    })
                )))
            })
    }
}

fn games(n: u32) -> String {
    count(n.into(), ["game", "games"], ["игра", "игры", "игр"])
}

/// Unix seconds as local date and time.
fn moment(at: u64) -> String {
    crate::files::local_time(SystemTime::UNIX_EPOCH + Duration::from_secs(at))
}

fn date(at: u64) -> String {
    moment(at).split(' ').next().unwrap_or_default().to_owned()
}

/// The extremes of a mode, once they differ.
fn spread(record: &Record, mode: RatedMode) -> Option<Extremes> {
    record.extremes(mode).filter(differ)
}

fn differ(extremes: &Extremes) -> bool {
    extremes.low.elo < extremes.high.elo
}

/// `min 1480 ──●── max 1620`: where `elo` stands between the extremes.
fn range_scale(extremes: Extremes, elo: i32, color: Hsla, palette: &Palette) -> Div {
    const DOT: f32 = 6.;
    let (low, high) = (extremes.low.elo, extremes.high.elo);
    let place = place_between(low, high, elo);
    let end = |text: String| div().flex_none().child(text);
    h_flex()
        .gap_2()
        .text_xs()
        .text_color(palette.ink3)
        .child(end(tr!(format!("min {low}"), format!("мин {low}"))))
        .child(
            div()
                .relative()
                .flex_1()
                .h(px(2.))
                .rounded_full()
                .bg(palette.stroke)
                .child(
                    div()
                        .absolute()
                        .left(relative(place))
                        .top(px(1. - DOT / 2.))
                        .ml(px(-DOT / 2.))
                        .size(px(DOT))
                        .rounded_full()
                        .bg(color),
                ),
        )
        .child(end(tr!(format!("max {high}"), format!("макс {high}"))))
}

/// 0 at `low`, 1 at `high`; a rating got with the history off may lie outside.
fn place_between(low: i32, high: i32, elo: i32) -> f32 {
    ((elo - low) as f32 / (high - low).max(1) as f32).clamp(0., 1.)
}

/// `▲ 12` or `▼ 8`; nothing for no change.
fn change_pill(change: Option<i32>, palette: &Palette) -> Option<Div> {
    let change = change.filter(|&c| c != 0)?;
    let (arrow, color) = if change > 0 {
        ("▲", palette.good)
    } else {
        ("▼", palette.bad)
    };
    Some(
        h_flex()
            .flex_none()
            .px_1p5()
            .gap_1()
            .rounded_full()
            .bg(palette.tint(color))
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(div().text_size(sc(8.)).child(arrow))
            .child(change.unsigned_abs().to_string()),
    )
}

/// The height of each rating in a chart, 0 at the bottom and 1 at the top.
fn heights(points: &[Seen]) -> Vec<f32> {
    let elo = || points.iter().map(|p| p.elo);
    let (low, high) = (elo().min().unwrap_or(0), elo().max().unwrap_or(0));
    let range = (high - low).max(MIN_RANGE) as f32;
    let middle = (low + high) as f32 / 2.;
    elo().map(|e| 0.5 + (e as f32 - middle) / range).collect()
}

/// The last changes, for the small charts.
fn spark_line(points: &[Seen]) -> Vec<(f32, f32)> {
    change_line(&points[points.len().saturating_sub(SPARK_POINTS)..])
}

/// The changes evenly spaced, not by their time: the rating moves only with
/// the games, and those come in bursts. By time an evening of them is a cliff,
/// and the days between look like a slow change that never was.
fn change_line(points: &[Seen]) -> Vec<(f32, f32)> {
    let steps = points.len().saturating_sub(1).max(1) as f32;
    let place = |(i, y)| (i as f32 / steps, y);
    heights(points).into_iter().enumerate().map(place).collect()
}

/// The change nearest to `x`, 0 at the left edge of the chart and 1 at the right.
fn nearest(x: f32, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some((x.clamp(0., 1.) * last as f32).round() as usize)
}

/// What the change `i` was, beside its dot at `place` and away from it, so
/// that the dot stays in sight.
fn change_note(points: &[Seen], i: usize, place: (f32, f32), palette: &Palette, cx: &App) -> Div {
    const ASIDE: f32 = 12.;
    let (x, y) = place;
    let seen = points[i];
    let change = i.checked_sub(1).map(|before| seen.elo - points[before].elo);
    v_flex()
        .absolute()
        .map(|d| match x <= 0.5 {
            true => d.left(relative(x)).ml(px(ASIDE)),
            false => d.right(relative(1. - x)).mr(px(ASIDE)),
        })
        .map(|d| match y > 0.5 {
            true => d.bottom_0(),
            false => d.top_0(),
        })
        .px_2()
        .py_1()
        .rounded(px(6.))
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .shadow_md()
        .whitespace_nowrap()
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.ink)
                        .child(seen.elo.to_string()),
                )
                .children(change_pill(change, palette)),
        )
        .child(div().text_xs().text_color(palette.ink2).child(format!(
            "{} · {}",
            moment(seen.at),
            games(seen.games)
        )))
}

/// A line through `points` (0–1 both ways, from the bottom left), a fading
/// wash under it and a dot at its end.
pub(crate) fn chart(points: Vec<(f32, f32)>, color: Hsla) -> Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some(&last) = paint_line(&points, bounds, color, window).last() {
                paint_dot(last, DOT, color, window);
            }
        },
    )
}

/// `chart` with a dot at each point, while there is room for them, and the
/// `picked` one marked; `area` is told where it is drawn.
fn dotted_chart(
    points: Vec<(f32, f32)>,
    picked: Option<usize>,
    color: Hsla,
    guide: Hsla,
    area: Rc<Cell<Bounds<Pixels>>>,
) -> Canvas<()> {
    canvas(
        move |bounds, _, _| area.set(bounds),
        move |bounds, _, window, _| {
            let picked = picked.and_then(|i| points.get(i));
            if let Some(&at) = picked {
                let x = place_in(bounds, at).x;
                let line = Bounds::new(point(x, bounds.top()), size(px(1.), bounds.size.height));
                window.paint_quad(fill(line, guide.opacity(0.4)));
            }
            let line = paint_line(&points, bounds, color, window);
            let gaps = line.len().saturating_sub(1).max(1) as f32;
            let apart = bounds.size.width / gaps >= px(DOTS_APART);
            let shown = if apart {
                0
            } else {
                line.len().saturating_sub(1)
            };
            for &dot in &line[shown..] {
                paint_dot(dot, DOT, color, window);
            }
            if let Some(&at) = picked {
                let at = place_in(bounds, at);
                paint_dot(at, DOT * 3., color.opacity(0.25), window);
                paint_dot(at, DOT * 1.6, color, window);
            }
        },
    )
}

/// Where a point of a chart (0–1 both ways) is in `bounds`, with room left
/// for the line's width and the dots.
fn place_in(bounds: Bounds<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    let inset = px(DOT + 0.5);
    point(
        bounds.left() + inset + (bounds.size.width - inset * 2.) * x,
        bounds.bottom() - inset - (bounds.size.height - inset * 2.) * y,
    )
}

fn paint_dot(at: Point<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let dot = Bounds::centered_at(at, size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(fill(dot, color).corner_radii(px(radius)));
}

/// The line and the wash under it; returns where the points are.
fn paint_line(
    points: &[(f32, f32)],
    bounds: Bounds<Pixels>,
    color: Hsla,
    window: &mut Window,
) -> Vec<Point<Pixels>> {
    let line: Vec<_> = points.iter().map(|&p| place_in(bounds, p)).collect();
    let (Some(&first), Some(&last)) = (line.first(), line.last()) else {
        return line;
    };
    let mut wash = PathBuilder::fill();
    wash.move_to(point(first.x, bounds.bottom()));
    let mut stroke = PathBuilder::stroke(px(1.75));
    stroke.move_to(first);
    for (i, &p) in line.iter().enumerate() {
        wash.line_to(p);
        if i > 0 {
            stroke.line_to(p);
        }
    }
    wash.line_to(point(last.x, bounds.bottom()));
    wash.close();
    if let Ok(path) = wash.build() {
        let fade = linear_gradient(
            180.,
            linear_color_stop(color.opacity(0.28), 0.),
            linear_color_stop(color.opacity(0.), 1.),
        );
        window.paint_path(path, fade);
    }
    if let Ok(path) = stroke.build() {
        window.paint_path(path, color);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{
        ChartSpan, Extremes, SPARK_POINTS, Seen, change_line, nearest, place_between, spark_line,
    };

    fn seen(list: &[(u64, i32)]) -> Vec<Seen> {
        let point = |&(at, elo): &(u64, i32)| Seen { at, elo, games: 1 };
        list.iter().map(point).collect()
    }

    #[test]
    fn charts_fill_their_frame() {
        // The time between the changes does not count.
        let points = seen(&[(0, 1000), (10, 1100), (4000, 1050)]);
        assert_eq!(change_line(&points), [(0., 0.), (0.5, 1.), (1., 0.5)]);
        assert_eq!(spark_line(&points), change_line(&points));
        // A small change does not fill the height.
        let (_, y) = spark_line(&seen(&[(0, 1000), (1, 1002)]))[1];
        assert!(y > 0.5 && y < 0.6);
    }

    #[test]
    fn the_large_chart_shows_the_span_chosen() {
        let list: Vec<_> = (0..40).map(|i| (i, 1000 - i as i32)).collect();
        let points = seen(&list);
        let shown = |span: ChartSpan| &points[span.start(points.len())..];
        assert_eq!(shown(ChartSpan::Last30).len(), 30);
        assert_eq!(shown(ChartSpan::Last100).len(), 40);
        assert_eq!(shown(ChartSpan::All).len(), 40);
        let extremes = Extremes::among(shown(ChartSpan::Last30)).unwrap();
        assert_eq!((extremes.low.elo, extremes.high.elo), (961, 990));
        assert!(Extremes::among(&[]).is_none());
    }

    #[test]
    fn the_mouse_picks_the_nearest_change() {
        assert_eq!(nearest(0.1, 5), Some(0));
        assert_eq!(nearest(0.2, 5), Some(1));
        assert_eq!(nearest(1., 5), Some(4));
        // Beside the chart, its ends.
        assert_eq!(nearest(-0.3, 5), Some(0));
        assert_eq!(nearest(1.2, 5), Some(4));
        assert_eq!(nearest(0.7, 1), Some(0));
        assert_eq!(nearest(0.7, 0), None);
    }

    #[test]
    fn a_rating_stays_on_its_scale() {
        assert_eq!(place_between(1500, 1600, 1525), 0.25);
        assert_eq!(place_between(1500, 1600, 1400), 0.);
        assert_eq!(place_between(1500, 1600, 1700), 1.);
        assert_eq!(place_between(1500, 1500, 1500), 0.);
    }

    #[test]
    fn charts_of_little_history_are_whole_numbers() {
        assert_eq!(spark_line(&seen(&[(5, 900)])), [(0., 0.5)]);
        assert!(change_line(&[]).is_empty());
    }

    #[test]
    fn only_the_small_chart_drops_old_changes() {
        let list: Vec<_> = (0..100).map(|i| (i, 1000 + i as i32)).collect();
        let points = seen(&list);
        assert_eq!(spark_line(&points).len(), SPARK_POINTS);
        assert_eq!(change_line(&points).len(), 100);
    }
}
