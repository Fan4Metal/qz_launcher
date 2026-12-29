//! A separate polling task per watched address. Only its consecutive samples
//! are compared, so partial Steam results and manual refreshes cannot fire alerts.

use super::*;
use crate::a2s::{self, Info, Player};
use crate::settings::{Page, ServerWatch, WatchInterval, WatchRule};
use gpui_kit::component::notification::Notification;
use std::num::NonZeroU8;
use std::time::Instant;

pub(crate) struct WatchTask {
    _task: Task<()>,
    reschedule: smol::channel::Sender<()>,
}

impl WatchRule {
    pub(super) fn label(self) -> String {
        match self {
            Self::EachJoin => tr!("Every join", "Каждый вход").into(),
            Self::Friends => tr!("Friends only", "Только знакомые").into(),
            Self::AtLeast(n) => {
                let n = n.get();
                tr!(
                    format!("At least {n} {}", if n == 1 { "player" } else { "players" }),
                    format!(
                        "От {n} {}",
                        crate::i18n::ru_plural(n as u64, "игрока", "игроков", "игроков")
                    )
                )
            }
        }
    }
}

pub(super) fn watch_menu(
    app: WeakEntity<QzApp>,
    addr: SocketAddrV4,
) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu {
    move |menu, _, cx| {
        let Some(entity) = app.upgrade() else {
            return menu;
        };
        let state = entity.read(cx);
        let current = state.prefs.server_watches.get(&addr).map(|w| w.rule);
        let max = state
            .servers
            .iter()
            .find(|s| s.addr == addr)
            .map(|s| s.max_players)
            .filter(|&n| n > 0)
            .unwrap_or(64);
        let choice = |rule: Option<WatchRule>| {
            let app = app.clone();
            let label = rule
                .map(WatchRule::label)
                .unwrap_or_else(|| tr!("Off", "Выключено").to_owned());
            PopupMenuItem::new(label)
                .checked(current == rule)
                .on_click(move |_, window, cx| {
                    app.update(cx, |this, cx| this.set_watch(addr, rule, window, cx))
                        .ok();
                })
        };
        let mut menu = menu
            .scrollable(true)
            .max_h(sc(330.))
            .item(choice(None))
            .item(choice(Some(WatchRule::EachJoin)))
            .item(choice(Some(WatchRule::Friends)))
            .separator()
            .label(tr!("When the count reaches", "При достижении порога"));
        let selected = match current {
            Some(WatchRule::AtLeast(n)) => n.get(),
            _ => 0,
        };
        let limit = max.min(u8::MAX as u32) as u8;
        for n in (1..=limit.max(selected)).filter_map(NonZeroU8::new) {
            menu = menu.item(choice(Some(WatchRule::AtLeast(n))));
        }
        menu
    }
}

#[derive(Debug)]
struct Occupancy {
    humans: u32,
    // Missing or incomplete player lists can only tell us about net increases.
    // Each name with its seconds on the server.
    names: Option<Vec<(String, f32)>>,
    at: Instant,
}

/// How far a player's time on the server may stray from ours between polls.
const TIME_SLACK: f32 = 3.;

impl Occupancy {
    fn new(info: &Info, players: Option<&[Player]>, at: Instant) -> Self {
        let humans = info.players.saturating_sub(info.bots);
        let names = players
            .map(|list| {
                list.iter()
                    .filter(|p| !p.is_bot())
                    .map(|p| (servers::strip_colors(&p.name).trim().to_owned(), p.time))
                    .collect::<Vec<_>>()
            })
            .filter(|names| {
                names.len() == humans as usize && names.iter().all(|(n, _)| !n.is_empty())
            });
        Self { humans, names, at }
    }

    /// Who is here and was not before; none unless both lists are whole.
    fn joined(&self, before: &Self) -> Option<Vec<&str>> {
        let (Some(old), Some(new)) = (&before.names, &self.names) else {
            return None;
        };
        // Count identical nicknames separately and ignore order and colour.
        let mut remaining = old.iter().collect::<Vec<_>>();
        let mut joined = Vec::new();
        for player in new {
            if let Some(i) = remaining.iter().position(|old| old.0 == player.0) {
                remaining.swap_remove(i);
            } else {
                joined.push(player);
            }
        }
        // A new name whose time goes on from that of a name now gone is
        // the same player renamed. A server that gives no times, or has
        // started them anew, leaves it a join.
        let passed = self.at.duration_since(before.at).as_secs_f32();
        joined.retain(|(_, time)| {
            let renamed = remaining.iter().position(|(_, old)| {
                *time > TIME_SLACK && (time - (old + passed)).abs() <= TIME_SLACK
            });
            if let Some(i) = renamed {
                remaining.swap_remove(i);
            }
            renamed.is_none()
        });
        Some(joined.into_iter().map(|(name, _)| name.as_str()).collect())
    }

    fn total(&self) -> String {
        let count = self.humans;
        tr!(
            format!(
                "{count} {} online",
                if count == 1 { "player" } else { "players" }
            ),
            format!(
                "На сервере {count} {}",
                crate::i18n::ru_plural(count as u64, "игрок", "игрока", "игроков")
            )
        )
    }

    /// What to tell by `rule`.
    fn alert(&self, before: &Self, rule: WatchRule) -> Option<String> {
        let (count, total) = (self.humans, self.total());
        match rule {
            WatchRule::Friends => return None,
            WatchRule::AtLeast(n) => {
                let n = u32::from(n.get());
                return (before.humans < n && count >= n).then_some(total);
            }
            WatchRule::EachJoin => {}
        }
        if let Some(joined) = self.joined(before) {
            if joined.is_empty() {
                return None;
            }
            let names = joined.join(", ");
            let verb = if joined.len() == 1 {
                "Зашёл"
            } else {
                "Зашли"
            };
            return Some(tr!(
                format!("Joined: {names} · {total}"),
                format!("{verb} {names} · {total}")
            ));
        }
        (count > before.humans).then_some(total)
    }
}

struct Sample {
    info: Info,
    ping: u32,
    players: Option<Vec<Player>>,
    at: Instant,
}

#[derive(Default)]
struct Tracker {
    previous: Option<Occupancy>,
    // Some servers report fewer bots than their player lists contain.
    // On these, losing the list must not look like a sudden influx of humans.
    needs_roster: bool,
    // The names seen here last, for the friends. Apart from `previous`, which
    // knows no names while somebody is still connecting without one.
    here: Option<Vec<String>>,
}

impl Tracker {
    /// The friends who are here and were not before; nobody the first time.
    fn friends_joined(&mut self, sample: &Sample, friends: &[String]) -> Vec<String> {
        let Some(list) = &sample.players else {
            return Vec::new();
        };
        let mut names: Vec<String> = list
            .iter()
            .filter(|p| !p.is_bot())
            .map(|p| servers::strip_colors(&p.name).trim().to_owned())
            .collect();
        let whole = names.len() >= sample.info.players.saturating_sub(sample.info.bots) as usize
            && names.iter().all(|n| !n.is_empty());
        names.retain(|n| !n.is_empty());
        let joined = match &self.here {
            Some(before) => names
                .iter()
                .filter(|n| !before.contains(n) && crate::friends::is_friend(friends, n))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        match &mut self.here {
            // Who is missing from a part of the list may be here all the same.
            Some(here) if !whole => here.extend(names),
            here => *here = Some(names),
        }
        joined
    }

    /// What to tell of the server by `rule`; a friend who joined, by any.
    fn observe(
        &mut self,
        sample: &mut Sample,
        rule: WatchRule,
        friends: &[String],
    ) -> Option<String> {
        let known = self.friends_joined(sample, friends);
        let alert = self.observe_all(sample, rule);
        if known.is_empty() {
            return alert;
        }
        let names = known.join(", ");
        let (en, ru) = if known.len() == 1 {
            ("Friend joined", "Знакомый на сервере")
        } else {
            ("Friends joined", "Знакомые на сервере")
        };
        let mut text = tr!(format!("{en}: {names}"), format!("{ru}: {names}"));
        if let Some(now) = &self.previous {
            text = format!("{text} · {}", now.total());
        }
        Some(text)
    }

    fn observe_all(&mut self, sample: &mut Sample, rule: WatchRule) -> Option<String> {
        let listed = sample.players.as_deref();
        if self.needs_roster && listed.map_or(0, <[Player]>::len) < sample.info.players as usize {
            // The row takes these numbers: no more humans than last known.
            if let Some(before) = &self.previous {
                let others = sample.info.players.saturating_sub(before.humans);
                sample.info.bots = sample.info.bots.max(others);
            }
            return None;
        }
        let reported = sample.info.bots;
        sample.info.check_bots(listed.unwrap_or_default());
        self.needs_roster |= sample.info.bots > reported;
        let current = Occupancy::new(&sample.info, listed, sample.at);
        let alert = self
            .previous
            .as_ref()
            .and_then(|old| current.alert(old, rule));
        self.previous = Some(current);
        alert
    }
}

/// A lost datagram must not show the server as unreachable until the next
/// poll, which may be ten minutes away: each query is repeated once.
fn poll(query: std::net::SocketAddr) -> Result<Sample, String> {
    let (info, ping) = a2s::info(query).or_else(|_| a2s::info(query))?;
    let players = if info.players == 0 {
        Some(Vec::new())
    } else {
        a2s::players(query).or_else(|_| a2s::players(query)).ok()
    };
    Ok(Sample {
        info,
        ping,
        players,
        at: Instant::now(),
    })
}

impl QzApp {
    pub(crate) fn set_watch_interval(&mut self, interval: WatchInterval) {
        if self.prefs.watch_interval != interval {
            self.prefs.watch_interval = interval;
            for watch in self.watch_tasks.values() {
                // A pending signal already makes the task read the latest value.
                let _ = watch.reschedule.try_send(());
            }
        }
    }

    pub(super) fn watch_button(
        &self,
        addr: SocketAddrV4,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let watch = self.prefs.server_watches.get(&addr);
        let label = tr!("Watch server", "Отслеживание сервера");
        Button::new("watch-server")
            .outline()
            .icon(IconName::Bell)
            .when(watch.is_some(), |b| b.text_color(palette.accent))
            .tooltip(
                watch
                    .map(|w| format!("{label} · {}", w.rule.label()))
                    .unwrap_or_else(|| label.into()),
            )
            .dropdown_menu(watch_menu(cx.entity().downgrade(), addr))
    }

    pub(crate) fn restore_watches(&mut self, window: &Window, cx: &mut Context<Self>) {
        for (&addr, &watch) in &self.prefs.server_watches {
            let server = match self.servers.iter_mut().find(|s| s.addr == addr) {
                Some(server) => server,
                None => {
                    self.servers.push(Server::placeholder(addr));
                    self.servers.last_mut().unwrap()
                }
            };
            server.query_port = watch.query_port;
            self.watch_tasks
                .insert(addr, watch_task(addr, watch, window, cx));
        }
    }

    fn set_watch(
        &mut self,
        addr: SocketAddrV4,
        rule: Option<WatchRule>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefs.server_watches.get(&addr).map(|w| w.rule) == rule {
            return;
        }
        self.watch_tasks.remove(&addr);
        if let Some(rule) = rule {
            let query_port = self
                .servers
                .iter()
                .find(|s| s.addr == addr)
                .map_or(addr.port(), |s| s.query_port);
            let watch = ServerWatch { query_port, rule };
            self.prefs.server_watches.insert(addr, watch);
            self.watch_tasks
                .insert(addr, watch_task(addr, watch, window, cx));
            let label = rule.label();
            self.notify_info(tr!(
                format!("Watching {addr} · {label}"),
                format!("Отслеживание {addr} · {label}")
            ));
        } else {
            self.prefs.server_watches.remove(&addr);
            if self.prefs.server_watches.is_empty() && self.prefs.server_tab == ServerTab::Watched {
                self.prefs.server_tab = ServerTab::All;
            }
            self.notify_info(tr!(
                format!("Stopped watching {addr}"),
                format!("Отслеживание {addr} выключено")
            ));
        }
        self.prefs.save();
        self.rebuild_servers();
        cx.notify();
    }
}

fn notify_join(server: &Server, message: String, window: &mut Window, cx: &mut Context<QzApp>) {
    let addr = server.addr;
    let name = server.plain_name();
    let target = cx.entity().downgrade();
    let note = Notification::info(message)
        .id1::<ServerWatch>(SharedString::from(addr.to_string()))
        .title(if name.trim().is_empty() {
            addr.to_string()
        } else {
            name
        })
        .icon(IconName::Bell)
        .on_click(move |_, _, cx| {
            target
                .update(cx, |app, cx| {
                    app.set_page(Page::Servers, cx);
                    app.select_server(addr, cx);
                })
                .ok();
        });
    // GPUI posts a silent Windows toast. Play the chosen sound separately.
    window.push_notification(note.system(), cx);
}

fn watch_task(
    addr: SocketAddrV4,
    watch: ServerWatch,
    window: &Window,
    cx: &Context<QzApp>,
) -> WatchTask {
    let (reschedule, changes) = smol::channel::bounded(1);
    let task = cx.spawn_in(window, async move |this, cx| {
        let mut tracker = Tracker::default();
        loop {
            let Ok(query) = this.read_with(cx, |app, _| {
                app.servers
                    .iter()
                    .find(|s| s.addr == addr)
                    .map(Server::query_addr)
                    .unwrap_or_else(|| SocketAddrV4::new(*addr.ip(), watch.query_port).into())
            }) else {
                break;
            };
            let result = smol::unblock(move || poll(query)).await;
            let updated = cx.update(|window, cx| {
                this.update(cx, |app, cx| {
                    let Some(server) = app.servers.iter_mut().find(|s| s.addr == addr) else {
                        return;
                    };
                    // In place, the rows not sorted again: they must not move
                    // from under the pointer with every poll.
                    let mut joined = false;
                    match result {
                        Ok(mut sample) => {
                            let alert =
                                tracker.observe(&mut sample, watch.rule, &app.prefs.friends);
                            server.apply_info(&sample.info, sample.ping);
                            if let Some(players) = sample.players {
                                app.players.insert(addr, Ok(players));
                            }
                            if let Some(message) = alert {
                                notify_join(server, message, window, cx);
                                joined = true;
                            }
                        }
                        Err(_) => server.ping = None,
                    }
                    if joined {
                        app.play_watch_sound(false);
                    }
                    cx.notify();
                })
            });
            if !matches!(updated, Ok(Ok(()))) {
                break;
            }
            // Recalculate from the last query, preserving the previous roster
            // and threshold when the user changes the interval mid-wait.
            let finished = Instant::now();
            loop {
                let Ok(interval) = this.read_with(cx, |app, _| app.prefs.watch_interval) else {
                    return;
                };
                let remaining = interval.duration().saturating_sub(finished.elapsed());
                if remaining.is_zero() {
                    break;
                }
                let timer = cx.background_executor().timer(remaining);
                let changed = smol::future::or(async { changes.recv().await.is_ok() }, async {
                    timer.await;
                    false
                })
                .await;
                if !changed {
                    break;
                }
            }
        }
    });
    WatchTask {
        _task: task,
        reschedule,
    }
}

#[cfg(test)]
mod tests {
    use super::{Info, Player, Sample, Tracker, WatchRule, poll};

    fn sample(names: &[&str]) -> Sample {
        Sample {
            info: Info {
                players: names.len() as u32,
                ..Info::default()
            },
            ping: 42,
            players: Some(
                names
                    .iter()
                    .map(|name| Player {
                        name: name.to_string(),
                        score: 0,
                        time: 0.,
                    })
                    .collect(),
            ),
            at: std::time::Instant::now(),
        }
    }

    #[test]
    fn a_new_name_is_not_a_join_when_the_time_goes_on() {
        let start = std::time::Instant::now();
        let mut tracker = Tracker::default();
        let mut poll = |after: u64, players: &[(&str, f32)]| {
            let names: Vec<_> = players.iter().map(|p| p.0).collect();
            let mut sample = sample(&names);
            for (player, (_, time)) in sample.players.iter_mut().flatten().zip(players) {
                player.time = *time;
            }
            sample.at = start + std::time::Duration::from_secs(after);
            tracker.observe(&mut sample, WatchRule::EachJoin, &[])
        };
        assert!(poll(0, &[("Sam", 100.), ("Lee", 40.)]).is_none());
        assert!(poll(15, &[("Sam2", 115.5), ("Lee", 55.)]).is_none());
        // One renamed, one gone and another in.
        let alert = poll(30, &[("Sam3", 130.), ("Kim", 8.)]).unwrap();
        assert!(alert.contains("Kim") && !alert.contains("Sam3"));
        // The times started anew: nothing to tell by.
        assert!(poll(45, &[("Sam4", 5.), ("Kim", 5.)]).is_some());
        // Nobody has gone, so a long time does not make it a rename.
        assert!(poll(60, &[("Sam4", 20.), ("Kim", 20.), ("Ann", 20.)]).is_some());
    }

    #[test]
    fn a_lost_datagram_is_asked_again() {
        let socket = std::net::UdpSocket::bind(("127.0.0.1", 0)).unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(10)))
            .unwrap();
        let addr = socket.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut buf = [0; 64];
            socket.recv_from(&mut buf).unwrap();
            // Nothing for the first, an empty server for the second.
            let (_, from) = socket.recv_from(&mut buf).unwrap();
            let mut answer = vec![0xff, 0xff, 0xff, 0xff, 0x49, 17];
            answer.extend(b"Test\0campgrounds\0baseq3\0Duel\0");
            answer.extend([0, 0, 0, 16, 0, b'd', b'w', 0, 0]);
            answer.extend(b"1\0");
            socket.send_to(&answer, from).unwrap();
        });
        let sample = poll(addr).unwrap();
        server.join().unwrap();
        assert_eq!(sample.info.name, "Test");
        assert_eq!(sample.players.map(|p| p.len()), Some(0));
    }

    #[test]
    fn joins_ignore_first_poll_departures_order_colours_and_bots() {
        let mut tracker = Tracker::default();
        let mut poll =
            |names: &[&str]| tracker.observe(&mut sample(names), WatchRule::EachJoin, &[]);
        assert!(poll(&["^1Sam", "Lee"]).is_none());
        assert!(poll(&["Lee", "^3Sam", "(Bot) Crash"]).is_none());
        assert!(poll(&["Lee"]).is_none());
        assert!(poll(&["Kim"]).unwrap().contains("Kim"));
        assert!(poll(&["Kim", "Kim"]).unwrap().contains("Kim"));
        assert!(poll(&["Kim", "Kim"]).is_none());
    }

    #[test]
    fn a_friend_is_told_of_by_any_rule() {
        let friends = ["Kim".to_owned()];
        for rule in [
            WatchRule::Friends,
            WatchRule::AtLeast(9.try_into().unwrap()),
            WatchRule::EachJoin,
        ] {
            let mut tracker = Tracker::default();
            let mut poll = |names: &[&str]| tracker.observe(&mut sample(names), rule, &friends);
            // Here already when the watching begins.
            assert!(poll(&["Kim", "Lee"]).is_none());
            assert!(poll(&["Lee"]).is_none());
            // Somebody still without a name; then it is the friend's.
            let _ = poll(&["Lee", ""]);
            assert!(poll(&["Lee", "^2kim"]).unwrap().contains("kim"));
            // A part of the list says nothing of the others.
            let mut part = sample(&["Lee"]);
            part.info.players = 2;
            assert!(tracker.observe(&mut part, rule, &friends).is_none());
            let again = tracker.observe(&mut sample(&["Lee", "kim"]), rule, &friends);
            assert!(again.is_none_or(|text| !text.contains("riend") && !text.contains("наком")));
        }
        // Others are not told of by the rule of the friends.
        let mut tracker = Tracker::default();
        let mut poll =
            |names: &[&str]| tracker.observe(&mut sample(names), WatchRule::Friends, &friends);
        assert!(poll(&[]).is_none());
        assert!(poll(&["Sam", "(Bot) Kim"]).is_none());
    }

    #[test]
    fn threshold_only_fires_on_an_upward_crossing() {
        let mut tracker = Tracker::default();
        let mut poll = |names: &[&str]| {
            tracker.observe(
                &mut sample(names),
                WatchRule::AtLeast(2.try_into().unwrap()),
                &[],
            )
        };
        assert!(poll(&["a", "b"]).is_none());
        assert!(poll(&["a", "(Bot) Crash"]).is_none());
        assert!(poll(&["a", "c", "d"]).is_some());
        assert!(poll(&["a", "b", "c", "d"]).is_none());
        assert!(poll(&["a", "b"]).is_none());
        assert!(poll(&[]).is_none());
        assert!(poll(&["a", "b"]).is_some());
    }

    #[test]
    fn missing_roster_uses_counts_but_never_turns_known_bots_into_joins() {
        let mut tracker = Tracker::default();
        let rule = WatchRule::EachJoin;
        let mut partial = sample(&["a"]);
        partial.players = None;
        assert!(tracker.observe(&mut partial, rule, &[]).is_none());
        partial.info.players = 2;
        assert!(tracker.observe(&mut partial, rule, &[]).is_some());
        assert!(
            tracker
                .observe(&mut sample(&["a", "(Bot) Crash"]), rule, &[])
                .is_none()
        );
        assert!(tracker.observe(&mut partial, rule, &[]).is_none());
        // Nor may its row show the known bot as a player.
        assert_eq!((partial.info.players, partial.info.bots), (2, 1));
        assert!(
            tracker
                .observe(&mut sample(&["a", "Lee"]), rule, &[])
                .unwrap()
                .contains("Lee")
        );
    }
}
