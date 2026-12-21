//! What the launcher knows of one of the player's servers while it runs: the
//! connection, the console, the commands typed, the players for the
//! suggestions.
//!
//! On every connection `players` is sent unseen, before anything the user
//! typed, and the output is held back until the server echoes another
//! command (it echoes each one) or `QUIET` is over. A command may be typed
//! without a connection: it is sent as soon as there is one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use super::client::{self, Client, Event, Failure, Sink, Target};
use super::orders::{self, Missed, Order, Outcome};
use super::scrollback::Scrollback;
use super::text::{self, Dump, Line, Player, Tone};

/// Lines kept a server.
const MAX_LINES: usize = 10_000;
/// Commands kept in a server's history.
const MAX_HISTORY: usize = 500;
/// The longest the output after connecting is held back.
const QUIET: Duration = Duration::from_secs(2);
/// Sent unseen on connecting.
const GREETING: &[&str] = &["players"];
/// The fresh list an order waits for is complete when no row has come for
/// this long: nothing marks its end.
const SETTLED: Duration = Duration::from_millis(300);
/// The longest an order waits for it.
const LIST_WAIT: Duration = Duration::from_secs(3);

/// The state of the connection, as the list and the card show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Offline,
    Connecting {
        attempt: u32,
    },
    Connected,
    /// Lost; the next attempt is due.
    Lost,
    Failed(Failure),
}

impl Link {
    /// A client is running (connected, or trying to be).
    pub fn is_active(&self) -> bool {
        matches!(self, Link::Connecting { .. } | Link::Connected | Link::Lost)
    }
}

/// How server output is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputOptions {
    /// Hide the server's echo of each command.
    pub hide_echo: bool,
    /// Take off the `print "…\n"` wrappers.
    pub clean: bool,
}

/// The time after connecting, while the output is held back.
struct Quiet {
    until: Instant,
    held: Vec<String>,
}

/// An order for the player of that name, and the fresh list it waits for.
struct Waiting {
    name: String,
    order: Order,
}

pub struct Session {
    client: Option<(Client, u64)>,
    pub link: Link,
    pub console: Scrollback,
    history: Vec<String>,
    /// Where Up and Down are in `history`; `history.len()` is the line
    /// being typed.
    history_pos: usize,
    players: BTreeMap<String, Player>,
    /// Last seen in this server's player lists, including players who left.
    pub known_names: HashMap<u64, String>,
    quiet: Option<Quiet>,
    /// A command of the user's went to this connection.
    asked: bool,
    orders: Vec<Waiting>,
    /// When the orders give up; not before there is a connection.
    orders_until: Option<Instant>,
    /// The list they asked for has begun.
    listed: bool,
    /// When its last row came.
    row_at: Option<Instant>,
    /// Lists asked for unseen whose echo has not come yet.
    unseen_lists: usize,
    /// Lists asked for without a connection: the client sends them when
    /// there is one, also those of orders given up since.
    kept_lists: usize,
    /// The output is that of an unseen list, until the next echo.
    in_unseen_list: bool,
    /// Ask who is watching once the fresh list is complete.
    look: bool,
    /// The `dumpvars` sent unseen whose echo has not come yet.
    unseen_dumps: HashSet<String>,
    /// The output is that of one of them, until another echo.
    in_unseen_dump: bool,
    /// Whose dump the lines are.
    dump_of: Option<String>,
    /// Whether the players, by name, only watch, as last told.
    watching: HashMap<String, bool>,
    outcomes: Vec<Outcome>,
    /// Output came while the console was not shown.
    pub unseen: bool,
    /// The failure last told while retrying to connect.
    retry_failure: Option<Failure>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            client: None,
            link: Link::Offline,
            console: Scrollback::new(MAX_LINES),
            history: Vec::new(),
            history_pos: 0,
            players: BTreeMap::new(),
            known_names: HashMap::new(),
            quiet: None,
            asked: false,
            orders: Vec::new(),
            orders_until: None,
            listed: false,
            row_at: None,
            unseen_lists: 0,
            kept_lists: 0,
            in_unseen_list: false,
            look: false,
            unseen_dumps: HashSet::new(),
            in_unseen_dump: false,
            dump_of: None,
            watching: HashMap::new(),
            outcomes: Vec::new(),
            unseen: false,
            retry_failure: None,
        }
    }
}

impl Session {
    /// The generation of the running client, whose events are taken;
    /// those of an earlier one are stale.
    pub fn generation(&self) -> Option<u64> {
        self.client.as_ref().map(|(_, g)| *g)
    }

    /// Starts a client; its events must come back tagged with `generation`.
    pub fn connect(
        &mut self,
        host: String,
        port: u16,
        password: String,
        sink: Sink,
        generation: u64,
    ) {
        self.status_line(
            Tone::Warn,
            tr!(
                format!("connecting to {host}:{port}"),
                format!("подключение к {host}:{port}")
            ),
        );
        let target = Target {
            host,
            port,
            password,
            greeting: GREETING,
        };
        self.client = Some((Client::start(target, sink), generation));
        self.link = Link::Connecting { attempt: 0 };
        self.asked = false;
        self.kept_lists = 0;
        self.retry_failure = None;
    }

    pub fn disconnect(&mut self) {
        if self.client.take().is_some() || self.link != Link::Offline {
            self.link = Link::Offline;
            self.orders.clear();
            self.forget_server();
            self.status_line(Tone::Muted, tr!("disconnected", "отключено"));
        }
    }

    /// Sends `command` typed by the user: shown, kept in the history.
    /// False when there is no client to send it.
    pub fn send(&mut self, command: &str) -> bool {
        let Some((client, _)) = &self.client else {
            return false;
        };
        // Expand minqlx shorthand only on the wire. Keep the user's input
        // in the console and history, including when a command is recalled.
        if command.starts_with('!') {
            client.send(&format!("qlx {command}"));
        } else {
            client.send(command);
        }
        self.asked = true;
        self.show_command(command);
        true
    }

    /// Gives `order` to the player called `name`, as soon as a fresh list
    /// tells their slot; `take_outcomes` tells how it went. False when
    /// there is no client.
    pub fn order(&mut self, name: String, order: Order, now: Instant) -> bool {
        if !self.ask_list(now) {
            return false;
        }
        self.orders.push(Waiting { name, order });
        true
    }

    /// Asks for a fresh list, unseen; only what is listed from now on
    /// counts.
    fn ask_list(&mut self, now: Instant) -> bool {
        let Some((client, _)) = &self.client else {
            return false;
        };
        client.send("players");
        self.players.clear();
        self.listed = false;
        self.row_at = None;
        if self.link == Link::Connected {
            self.unseen_lists += 1;
            self.orders_until = Some(now + LIST_WAIT);
        } else {
            self.kept_lists += 1;
        }
        true
    }

    /// Asks again who is playing and who watches, when connected.
    pub fn look_at_players(&mut self, now: Instant) {
        if self.link == Link::Connected && !self.look {
            self.look = self.ask_list(now);
        }
    }

    /// Whether the player of that name (without colours) only watches.
    pub fn is_watching(&self, name: &str) -> Option<bool> {
        self.watching.get(name).copied()
    }

    pub fn take_outcomes(&mut self) -> Vec<Outcome> {
        std::mem::take(&mut self.outcomes)
    }

    /// When the orders waiting are to be carried out or given up.
    fn orders_due(&self) -> Option<Instant> {
        if self.orders.is_empty() && !self.look {
            return None;
        }
        let settled = self.row_at.map(|at| at + SETTLED);
        match (settled, self.orders_until) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    fn carry_out_orders(&mut self) {
        let answered = self.listed || !self.players.is_empty();
        if !answered {
            // Or the user's next list would go unseen.
            self.unseen_lists = 0;
        }
        for Waiting { name, order } in std::mem::take(&mut self.orders) {
            let result = if answered {
                orders::find(&name, self.players.values()).cloned()
            } else {
                Err(Missed::NoAnswer)
            };
            if let (Ok(player), Some((client, _))) = (&result, &self.client)
                && let Some(command) = order.command(player.slot)
            {
                client.send(&command);
                self.asked = true;
                // Not for the history: the slot may be another's by then.
                self.console.push(Line::runs([
                    (Tone::Command, "› "),
                    (Tone::Command, command.as_str()),
                    (
                        Tone::Muted,
                        &format!("  {} · {}", player.name, player.steam_id),
                    ),
                ]));
            }
            self.outcomes.push(Outcome {
                name,
                order,
                result,
            });
        }
        if std::mem::take(&mut self.look)
            && let Some((client, _)) = &self.client
        {
            for player in self.players.values() {
                let command = format!("dumpvars {}", player.slot);
                client.send(&command);
                self.unseen_dumps.insert(command);
            }
        }
        self.orders_until = None;
    }

    fn fail_orders(&mut self) {
        for Waiting { name, order } in self.orders.drain(..) {
            self.outcomes.push(Outcome {
                name,
                order,
                result: Err(Missed::NoConnection),
            });
        }
        self.orders_until = None;
    }

    /// Puts a command sent in the console and the history.
    fn show_command(&mut self, command: &str) {
        if self.history.last().is_none_or(|last| last != command) {
            self.history.push(command.to_owned());
            if self.history.len() > MAX_HISTORY {
                self.history.remove(0);
            }
        }
        self.history_pos = self.history.len();
        self.console.push(Line::runs([
            (Tone::Command, "› "),
            (Tone::Command, command),
        ]));
    }

    /// The players last listed by `players`, by slot: for the suggestions
    /// of the commands that take one.
    pub fn players(&self) -> Vec<&Player> {
        let mut players: Vec<&Player> = self.players.values().collect();
        players.sort_by_key(|p| p.slot);
        players
    }

    /// The command before (`back`) or after the one shown, for Up and
    /// Down; `None` past the newest (an empty line).
    pub fn history_step(&mut self, back: bool) -> Option<String> {
        if back {
            self.history_pos = self.history_pos.saturating_sub(1);
        } else {
            self.history_pos = (self.history_pos + 1).min(self.history.len());
        }
        self.history.get(self.history_pos).cloned()
    }

    pub fn history_is_empty(&self) -> bool {
        self.history.is_empty()
    }

    /// Takes an event of the current client.
    pub fn apply(&mut self, event: Event, options: OutputOptions, now: Instant) {
        match event {
            // Each attempt is not told: the failures are (`Retrying`).
            Event::Connecting { attempt } => self.link = Link::Connecting { attempt },
            Event::Connected => {
                self.link = Link::Connected;
                self.retry_failure = None;
                self.forget_server();
                // The greeting's list, and those the orders asked for.
                self.unseen_lists = GREETING.len() + std::mem::take(&mut self.kept_lists);
                self.orders_until = Some(now + LIST_WAIT);
                self.look = true;
                self.status_line(Tone::Good, tr!("connected", "подключено"));
                self.quiet = Some(Quiet {
                    until: now + QUIET,
                    held: Vec::new(),
                });
            }
            Event::Lines(lines) => {
                for line in lines {
                    self.output_line(line, options, now);
                }
            }
            Event::Lost { why, retry_in } => {
                self.link = Link::Lost;
                self.forget_server();
                self.fail_orders();
                self.status_line(
                    Tone::Bad,
                    tr!(
                        format!("connection lost ({why}); retrying in {retry_in} s"),
                        format!("соединение потеряно ({why}); повтор через {retry_in} с")
                    ),
                );
            }
            Event::Retrying { failure, retry_in } => {
                self.link = Link::Lost;
                self.fail_orders();
                // Told once, not every ten seconds, until the reason changes.
                if self.retry_failure.as_ref() != Some(&failure) {
                    let why = failure_text(&failure);
                    self.status_line(
                        Tone::Bad,
                        tr!(
                            format!(
                                "cannot connect: {why}; trying again in {retry_in} s, and on until stopped"
                            ),
                            format!(
                                "не удаётся подключиться: {why}; повтор через {retry_in} с и далее, пока не остановить"
                            )
                        ),
                    );
                    self.retry_failure = Some(failure);
                }
            }
            Event::Failed(failure) => {
                self.client = None;
                self.forget_server();
                self.fail_orders();
                self.status_line(Tone::Bad, failure_text(&failure));
                self.link = Link::Failed(failure);
            }
        }
    }

    /// Carries out the orders whose list has come and ends the quiet time
    /// after connecting when it is over; returns when the next of them is
    /// due, so that the app wakes then.
    pub fn tick(&mut self, now: Instant, options: OutputOptions) -> Option<Instant> {
        if self.orders_due().is_some_and(|due| now >= due) {
            self.carry_out_orders();
        }
        let quiet = self.tick_quiet(now, options);
        [self.orders_due(), quiet].into_iter().flatten().min()
    }

    fn tick_quiet(&mut self, now: Instant, options: OutputOptions) -> Option<Instant> {
        let until = self.quiet.as_ref()?.until;
        if now < until {
            return Some(until);
        }
        let held = self.quiet.take().map(|q| q.held).unwrap_or_default();
        // A command was sent and its echo never came: what was held back
        // may be its answer.
        if self.asked {
            for line in held {
                self.show_line(&line, options);
            }
        }
        None
    }

    fn forget_server(&mut self) {
        self.players.clear();
        self.quiet = None;
        self.row_at = None;
        self.unseen_lists = 0;
        self.in_unseen_list = false;
        self.look = false;
        self.unseen_dumps.clear();
        self.in_unseen_dump = false;
        self.watching.clear();
    }

    /// Takes what a line of `dumpvars` tells; false for any other line.
    fn take_dump(&mut self, raw: &str) -> bool {
        let Some(dump) = text::parse_dump_line(raw) else {
            return false;
        };
        match dump {
            Dump::Name(name) => self.dump_of = Some(name),
            Dump::Watching(watching) => {
                if let (Some(name), Some(watching)) = (self.dump_of.take(), watching) {
                    self.watching.insert(name, watching);
                }
            }
            Dump::Rest => {}
        }
        true
    }

    fn output_line(&mut self, raw: String, options: OutputOptions, now: Instant) {
        let echoed = text::rcon_echo(&raw);
        if let Some(command) = echoed {
            self.in_unseen_dump = self.unseen_dumps.remove(command);
        }
        if echoed == Some("players") {
            // A new list follows: those who left are not in it.
            self.players.clear();
            self.listed = true;
            self.row_at = None;
            self.in_unseen_list = self.unseen_lists > 0;
            self.unseen_lists = self.unseen_lists.saturating_sub(1);
        } else if echoed.is_some() {
            self.in_unseen_list = false;
        }
        let mut unseen = echoed.is_some() || matches!(raw.trim(), "" | "\"");
        unseen |= self.take_dump(&raw) && self.in_unseen_dump;
        if let Some(player) = text::parse_players_line(&raw) {
            if let Ok(id) = player.steam_id.parse() {
                self.known_names.insert(id, player.name.clone());
            }
            self.players.insert(player.steam_id.clone(), player);
            self.row_at = Some(now);
            unseen |= self.in_unseen_list;
        }
        if unseen && (self.in_unseen_list || self.in_unseen_dump) {
            return;
        }
        if let Some(quiet) = &mut self.quiet {
            if echoed.is_some_and(|c| !GREETING.contains(&c)) {
                self.quiet = None;
            } else {
                quiet.held.push(raw);
                return;
            }
        }
        self.show_line(&raw, options);
    }

    fn show_line(&mut self, raw: &str, options: OutputOptions) {
        if options.hide_echo && text::rcon_echo(raw).is_some() {
            return;
        }
        let shown = if options.clean && !text::is_cvar_response(raw) {
            let cleaned = text::clean_output_line(raw);
            if cleaned.trim().is_empty() {
                return;
            }
            cleaned
        } else {
            raw.to_owned()
        };
        self.console.push(Line::from_quake(&shown));
        self.unseen = true;
    }

    /// A line of the launcher's own: a coloured mark and the text.
    fn status_line(&mut self, tone: Tone, text: impl AsRef<str>) {
        let mark = if tone == Tone::Bad { "× " } else { "• " };
        self.console
            .push(Line::runs([(tone, mark), (tone, text.as_ref())]));
    }
}

/// Why a connection failed, for the console.
pub(super) fn failure_text(failure: &Failure) -> String {
    let secs = client::CONNECT_TIMEOUT.as_secs();
    match failure {
        Failure::Auth(reason) if !reason.is_empty() => tr!(
            format!("the RCON password was refused ({reason})"),
            format!("RCON-пароль отклонён ({reason})")
        ),
        Failure::Auth(_) => tr!(
            "the RCON password was refused: check it in the server's settings".into(),
            "RCON-пароль отклонён: проверьте его в настройках сервера".into()
        ),
        Failure::NeedsPassword => tr!(
            "the server asks for an RCON password, and none is set".into(),
            "сервер требует RCON-пароль, а он не задан".into()
        ),
        Failure::NoPasswordWanted => tr!(
            "the server closed the connection: it seems to have no RCON password (zmq_rcon_password)".into(),
            "сервер закрыл соединение: похоже, RCON-пароль на нём не задан (zmq_rcon_password)".into()
        ),
        Failure::Timeout => tr!(
            format!("no answer within {secs} s: check the address and the port"),
            format!("нет ответа за {secs} с: проверьте адрес и порт")
        ),
        Failure::Refused => tr!(
            "the connection was refused: check the port (zmq_rcon_port) and that zmq_rcon_enable is 1".into(),
            "в соединении отказано: проверьте порт (zmq_rcon_port) и что zmq_rcon_enable равен 1".into()
        ),
        Failure::Resolve(e) => tr!(
            format!("the address could not be resolved ({e})"),
            format!("не удалось определить адрес ({e})")
        ),
        Failure::Other(e) => tr!(
            format!("could not connect: {e}"),
            format!("не удалось подключиться: {e}")
        ),
    }
}

#[cfg(test)]
mod tests {
    use crate::rcon::zmtp;
    use std::net::{TcpListener, TcpStream};
    use std::sync::Arc;

    use super::*;

    const SHOW: OutputOptions = OutputOptions {
        hide_echo: true,
        clean: true,
    };

    fn texts(s: &Session) -> Vec<String> {
        (0..s.console.len())
            .filter_map(|i| s.console.line(i).map(|l| l.text.clone()))
            .collect()
    }

    fn lines(rows: &[&str]) -> Event {
        Event::Lines(rows.iter().map(|r| r.to_string()).collect())
    }

    #[test]
    fn a_server_that_cannot_be_reached_is_waited_for_and_told_once() {
        let mut s = Session::default();
        let t0 = Instant::now();
        let retry = |failure| Event::Retrying {
            failure,
            retry_in: 10,
        };
        s.apply(retry(Failure::Refused), SHOW, t0);
        assert_eq!(s.link, Link::Lost);
        assert!(s.link.is_active(), "it can be stopped");
        for attempt in 1..4 {
            s.apply(Event::Connecting { attempt }, SHOW, t0);
            s.apply(retry(Failure::Refused), SHOW, t0);
        }
        s.apply(retry(Failure::Timeout), SHOW, t0);
        assert_eq!(s.console.len(), 2, "{:?}", texts(&s));
    }

    #[test]
    fn the_greeting_is_unseen_and_the_first_command_s_answer_is_not() {
        let mut s = Session::default();
        let t0 = Instant::now();
        s.apply(Event::Connected, SHOW, t0);
        assert_eq!(s.tick(t0, SHOW), Some(t0 + QUIET));
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 0 76561190000000001 A Player One\\n\"",
                "zmq RCON command from x: status",
                "print \"map: campgrounds\\n\"",
                "\"",
            ]),
            SHOW,
            t0,
        );
        // The quiet time is over; the list is left to be complete.
        assert_eq!(s.tick(t0, SHOW), Some(t0 + SETTLED));
        assert_eq!(texts(&s)[1..], ["map: campgrounds"]);
        assert_eq!(s.players().len(), 1);
        // Departed players leave the active list, but their names stay
        // available for identifying a ban on this server.
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 1 76561190000000002 B Player Two\\n\"",
            ]),
            SHOW,
            t0,
        );
        assert_eq!(s.players().len(), 1);
        assert_eq!(s.players()[0].name, "Player Two");
        assert_eq!(s.known_names[&76561190000000001], "Player One");
    }

    #[test]
    fn an_answer_without_an_echo_is_not_lost() {
        let t0 = Instant::now();
        for asked in [false, true] {
            let mut s = Session::default();
            s.apply(Event::Connected, SHOW, t0);
            s.asked = asked;
            s.apply(lines(&["map: campgrounds"]), SHOW, t0);
            assert_eq!(s.console.len(), 1);
            assert_eq!(s.tick(t0 + QUIET, SHOW), Some(t0 + LIST_WAIT));
            assert_eq!(s.console.len(), 1 + usize::from(asked));
            assert_eq!(s.tick(t0 + LIST_WAIT, SHOW), None, "no list came");
        }
    }

    /// A connected session whose quiet time is over, and what it sends.
    fn connected(t0: Instant) -> Session {
        let mut s = Session::default();
        // Nothing listens there; what is sent only waits.
        s.connect("127.0.0.1".into(), 1, String::new(), Arc::new(|_| {}), 1);
        s.apply(Event::Connected, SHOW, t0);
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 1 76561190000000002   Slamsex\\n\"",
            ]),
            SHOW,
            t0,
        );
        s.tick(t0 + SETTLED, SHOW);
        s.apply(lines(&["zmq RCON command from x: dumpvars 1"]), SHOW, t0);
        s.tick(t0 + QUIET, SHOW);
        s
    }

    #[test]
    fn who_is_watching_is_asked_unseen() {
        let t0 = Instant::now();
        let t1 = t0 + QUIET;
        let mut s = connected(t0);
        let shown = s.console.len();
        assert_eq!(s.is_watching("Slamsex"), None);
        s.look_at_players(t1);
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 1 76561190000000002   Slamsex\\n\"",
                "print \" 2 76561190000000003   Newcomer\\n\"",
            ]),
            SHOW,
            t1,
        );
        assert_eq!(s.tick(t1 + SETTLED, SHOW), None);
        s.apply(
            lines(&[
                "zmq RCON command from x: dumpvars 1",
                "Data Dump: (^1Slam^7sex)",
                // They follow the other one.
                "clientNum: 2",
                "pm_type: 0x00000002",
                "pm_flags: 0x00001000",
                "zmq RCON command from x: dumpvars 2",
                "Data Dump: (Newcomer)",
                "clientNum: 2",
                "pm_type: 0x00000000",
                "broadcast: print \"hello\\n\"",
            ]),
            SHOW,
            t1,
        );
        assert_eq!(s.is_watching("Slamsex"), Some(true));
        assert_eq!(s.is_watching("Newcomer"), Some(false));
        assert_eq!(s.console.len(), shown + 1, "{:?}", texts(&s));
        // The user's own is shown, and counts as well.
        s.apply(
            lines(&[
                "zmq RCON command from x: dumpvars 1",
                "Data Dump: (Slamsex)",
                "pm_type: 0x00000000",
            ]),
            SHOW,
            t1,
        );
        assert_eq!(s.console.len(), shown + 3);
        assert_eq!(s.is_watching("Slamsex"), Some(false));
    }

    #[test]
    fn an_order_goes_to_the_slot_of_a_fresh_list() {
        let t0 = Instant::now();
        let t1 = t0 + QUIET;
        let mut s = connected(t0);
        let shown = s.console.len();
        assert!(s.order("^1Slam^7sex".into(), Order::Kick, t1));
        assert_eq!(s.tick(t1, SHOW), Some(t1 + LIST_WAIT));
        // Their slot has changed since.
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 1 76561190000000003   Newcomer\\n\"",
                "\"",
                "print \" 4 76561190000000002   Slamsex\\n\"",
                "\"",
            ]),
            OutputOptions {
                hide_echo: false,
                clean: false,
            },
            t1,
        );
        assert_eq!(s.tick(t1, SHOW), Some(t1 + SETTLED));
        assert!(s.take_outcomes().is_empty(), "the list may go on");
        assert_eq!(s.tick(t1 + SETTLED, SHOW), None);
        let outcomes = s.take_outcomes();
        assert_eq!(outcomes[0].result.as_ref().unwrap().slot, 4);
        assert_eq!(
            texts(&s)[shown..],
            ["› clientkick 4  Slamsex · 76561190000000002"],
            "the list itself is unseen"
        );
        assert!(s.history_is_empty());
        // The user's own list is shown as ever.
        s.apply(
            lines(&[
                "zmq RCON command from x: clientkick 4",
                "zmq RCON command from x: players",
                "print \" 1 76561190000000003   Newcomer\\n\"",
            ]),
            SHOW,
            t1,
        );
        assert_eq!(s.console.len(), shown + 2);
    }

    #[test]
    fn an_order_for_no_one_or_without_an_answer_goes_nowhere() {
        let t0 = Instant::now();
        let t1 = t0 + QUIET;
        let mut s = connected(t0);
        let shown = s.console.len();
        let given_up = |s: &mut Session, answer: &[&str]| {
            s.order("Slamsex".into(), Order::Ban, t1);
            s.apply(lines(answer), SHOW, t1);
            s.tick(t1 + LIST_WAIT, SHOW);
            s.take_outcomes().remove(0).result.unwrap_err()
        };
        // The slot known before is not used.
        assert_eq!(given_up(&mut s, &[]), Missed::NoAnswer);
        let echo = "zmq RCON command from x: players";
        assert_eq!(given_up(&mut s, &[echo]), Missed::Gone);
        let other = "print \" 1 76561190000000003   Newcomer\\n\"";
        assert_eq!(given_up(&mut s, &[echo, other]), Missed::Gone);
        assert_eq!(s.console.len(), shown);

        s.order("Newcomer".into(), Order::Kick, t1);
        s.apply(
            Event::Lost {
                why: "closed".into(),
                retry_in: 1,
            },
            SHOW,
            t1,
        );
        assert_eq!(
            s.take_outcomes()[0].result,
            Err(Missed::NoConnection),
            "nothing is kept for a later connection"
        );
    }

    #[test]
    fn an_order_may_make_the_connection() {
        let t0 = Instant::now();
        let mut s = Session::default();
        assert!(!s.order("Slamsex".into(), Order::Mute, t0), "no client");
        s.connect("127.0.0.1".into(), 1, String::new(), Arc::new(|_| {}), 1);
        assert!(s.order("Slamsex".into(), Order::Mute, t0));
        assert_eq!(s.tick(t0, SHOW), None, "it waits for the connection");
        let t1 = t0 + Duration::from_secs(4);
        s.apply(Event::Connected, SHOW, t1);
        let list = [
            "zmq RCON command from x: players",
            "print \" 1 76561190000000002   Slamsex\\n\"",
        ];
        s.apply(lines(&list), SHOW, t1);
        s.apply(lines(&list), SHOW, t1);
        s.tick(t1 + SETTLED, SHOW);
        assert_eq!(s.take_outcomes()[0].result.as_ref().unwrap().slot, 1);
        assert_eq!(texts(&s)[2..], ["› mute 1  Slamsex · 76561190000000002"]);
    }

    #[test]
    fn the_list_of_an_order_given_up_is_unseen_too() {
        let t0 = Instant::now();
        let mut s = Session::default();
        s.connect("127.0.0.1".into(), 1, String::new(), Arc::new(|_| {}), 1);
        s.order("Slamsex".into(), Order::Mute, t0);
        // The server is down: told at once, but the client keeps the
        // `players` to send when it is back.
        s.apply(
            Event::Retrying {
                failure: Failure::Refused,
                retry_in: 1,
            },
            SHOW,
            t0,
        );
        assert_eq!(s.take_outcomes()[0].result, Err(Missed::NoConnection));
        s.apply(Event::Connected, SHOW, t0);
        s.tick(t0 + QUIET, SHOW);
        let shown = s.console.len();
        let list = [
            "zmq RCON command from x: players",
            "print \" 1 76561190000000002   Slamsex\\n\"",
        ];
        s.apply(lines(&list), SHOW, t0 + QUIET);
        s.apply(lines(&list), SHOW, t0 + QUIET);
        assert_eq!(s.console.len(), shown, "{:?}", texts(&s));
        // The user's own is shown.
        s.apply(lines(&list), SHOW, t0 + QUIET);
        assert_eq!(s.console.len(), shown + 1);
    }

    fn local_session() -> (Session, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut s = Session::default();
        s.connect(
            "127.0.0.1".into(),
            listener.local_addr().unwrap().port(),
            "pw".into(),
            Arc::new(|_| {}),
            1,
        );
        (s, listener)
    }

    fn accept_session(listener: TcpListener) -> TcpStream {
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        zmtp::tests::serve_plain(&mut peer, |_, p| p == "pw", false).unwrap();
        for expected in ["register", "players"] {
            expect_command(&mut peer, expected);
        }
        peer
    }

    fn expect_command(peer: &mut TcpStream, expected: &str) {
        assert_eq!(zmtp::read_message(peer).unwrap(), [expected.as_bytes()]);
    }

    #[test]
    fn whispers_reach_the_player_as_separate_colored_lines() {
        let (mut s, listener) = local_session();
        let mut peer = accept_session(listener);
        let now = Instant::now();
        s.apply(Event::Connected, SHOW, now);
        for (color, text) in [(2, "First"), (5, "Second")] {
            let order = Order::Tell {
                color,
                text: text.into(),
            };
            assert!(s.order("Test Player".into(), order, now));
            expect_command(&mut peer, "players");
        }
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 3 76561190000000002   Test Player\"",
            ]),
            SHOW,
            now,
        );
        s.tick(now + SETTLED, SHOW);
        expect_command(&mut peer, "tell 3 \"^2First\n\"");
        expect_command(&mut peer, "tell 3 \"^5Second\n\"");
    }

    #[test]
    fn silence_actions_use_the_fresh_slot_and_keep_the_plugin_reply() {
        let (mut s, listener) = local_session();
        let mut peer = accept_session(listener);
        let now = Instant::now();
        s.apply(Event::Connected, SHOW, now);
        for order in [
            Order::silence("30", orders::SilenceUnit::Minutes, "Спам").unwrap(),
            Order::CheckSilence,
            Order::Unsilence,
        ] {
            assert!(s.order("Player".into(), order, now));
            expect_command(&mut peer, "players");
        }
        s.apply(
            lines(&[
                "zmq RCON command from x: players",
                "print \" 9 76561190000000001   Player\"",
            ]),
            SHOW,
            now,
        );
        s.tick(now + SETTLED, SHOW);
        expect_command(&mut peer, "qlx !silence 9 30 minutes Спам");
        expect_command(&mut peer, "qlx !checksilence 9");
        expect_command(&mut peer, "qlx !unsilence 9");
        s.apply(
            lines(&[
                "zmq RCON command from x: qlx !checksilence 9",
                "^6Player^7 is silenced until 12:00.",
            ]),
            SHOW,
            now + SETTLED,
        );
        assert_eq!(texts(&s).last().unwrap(), "Player is silenced until 12:00.");
    }

    #[test]
    fn minqlx_shorthand_expands_only_on_the_wire() {
        let (mut s, listener) = local_session();
        assert!(s.send("!info 3"));
        assert_eq!(s.history_step(true).as_deref(), Some("!info 3"));
        assert_eq!(texts(&s).last().unwrap(), "› !info 3");
        let mut peer = accept_session(listener);
        expect_command(&mut peer, "qlx !info 3");
        for (input, expected) in [
            ("!time", "qlx !time"),
            ("qlx !id", "qlx !id"),
            ("say !time", "say !time"),
            ("status", "status"),
        ] {
            assert!(s.send(input));
            expect_command(&mut peer, expected);
        }
    }

    #[test]
    fn the_history_steps_back_and_forth() {
        let mut s = Session::default();
        assert!(!s.send("status"), "no client, nothing sent");
        s.show_command("a");
        s.show_command("b");
        s.show_command("b");
        assert_eq!(s.history_step(true).as_deref(), Some("b"));
        assert_eq!(s.history_step(true).as_deref(), Some("a"));
        assert_eq!(s.history_step(true).as_deref(), Some("a"));
        assert_eq!(s.history_step(false).as_deref(), Some("b"));
        assert_eq!(s.history_step(false), None);
    }
}
