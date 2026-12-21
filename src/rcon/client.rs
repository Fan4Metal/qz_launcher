//! A connection to the RCON port of a Quake Live server, run by a thread
//! of its own (and a second one that reads), so that nothing waits in the
//! interface.
//!
//! The protocol is the one of QL's `zmq_rcon.py` and minqlx: a ZeroMQ
//! DEALER socket, PLAIN authentication with user `rcon` and the password of
//! `zmq_rcon_password` (NULL when it is empty), a printable identity, and a
//! `register` message once connected, after which commands go as plain
//! text messages. The server answers with many small text messages, one a
//! `Com_Printf`, which are joined and cut at line ends here.
//!
//! A connection that cannot be made (the server is down or restarting,
//! the network is out) or is lost is retried until it comes back, as the
//! ZeroMQ socket does, so the user sees it waiting
//! and can stop it; commands typed meanwhile are sent once it is up. Only
//! a password the server refuses, or one it wants and lacks, ends the
//! client: no retry can fix that.

use std::io::BufReader;
use std::net::{Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::zmtp;

/// The longest wait for a TCP connection and for each step of the
/// handshake.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Seconds between attempts to connect: the first soon, then less often.
const RETRY_SECS: [u64; 4] = [1, 2, 5, 10];

/// Commands kept while the connection is being restored; older ones are
/// dropped past this.
const MAX_PENDING: usize = 100;

/// A line not ended after this many bytes is passed on as it is.
const MAX_PARTIAL_LINE: usize = 8192;

/// Why a connection could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The password was refused (the server's reason, when it gave one).
    Auth(String),
    /// The server wants a password, and none is set.
    NeedsPassword,
    /// The server has no password, and one is set.
    NoPasswordWanted,
    /// No answer within [`CONNECT_TIMEOUT`].
    Timeout,
    /// Nothing listens on the port.
    Refused,
    /// The host name could not be resolved.
    Resolve(String),
    /// Anything else, in English.
    Other(String),
}

impl Failure {
    /// Retrying cannot help: the settings must change first.
    fn is_final(&self) -> bool {
        matches!(
            self,
            Failure::Auth(_) | Failure::NeedsPassword | Failure::NoPasswordWanted
        )
    }
}

/// What the client reports, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A connection is being made: `attempt` 0 is the first, later ones
    /// retry a connection that failed or was lost.
    Connecting { attempt: u32 },
    /// Connected and registered: commands are sent from now on.
    Connected,
    /// Lines of the server's output, without their line ends.
    Lines(Vec<String>),
    /// The connection was lost (why, in English); the next attempt is in
    /// `retry_in` seconds.
    Lost { why: String, retry_in: u64 },
    /// An attempt to connect failed; the next is in `retry_in` seconds.
    Retrying { failure: Failure, retry_in: u64 },
    /// The client gave up (a failure no retry can fix) and its thread has
    /// ended.
    Failed(Failure),
}

/// Where the client's events go; called from its threads.
pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

/// What to connect to.
#[derive(Clone, Debug)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub password: String,
    /// Commands sent on every connection before any of the user's.
    pub greeting: &'static [&'static str],
}

enum Ctl {
    Send(String),
    /// The reader of the current connection stopped.
    Ended(String),
    Stop,
}

/// A running client. Dropping it stops it: the connection is closed at
/// once, and the thread ends without another event.
pub struct Client {
    ctl: Sender<Ctl>,
    stream: Arc<Mutex<Option<TcpStream>>>,
    stopped: Arc<AtomicBool>,
}

impl Client {
    pub fn start(target: Target, sink: Sink) -> Self {
        let (ctl, rx) = mpsc::channel();
        let stream = Arc::new(Mutex::new(None));
        let stopped = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            target,
            sink,
            rx,
            ctl: ctl.clone(),
            stream: stream.clone(),
            stopped: stopped.clone(),
            identity: identity(),
        };
        let name = format!("rcon {}:{}", worker.target.host, worker.target.port);
        let spawned = std::thread::Builder::new()
            .name(name)
            .spawn(move || worker.run());
        if let Err(e) = spawned {
            log::error!("cannot start the RCON thread: {e}");
        }
        Self {
            ctl,
            stream,
            stopped,
        }
    }

    /// Sends `command` to the server, or keeps it until the connection is
    /// back.
    pub fn send(&self, command: &str) {
        let _ = self.ctl.send(Ctl::Send(command.to_owned()));
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.ctl.send(Ctl::Stop);
        // Unblocks the reader, which waits for the server.
        if let Some(stream) = self.stream.lock().ok().and_then(|mut s| s.take()) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// A printable identity, as QL echoes it ("RCON command from <id>"), unique
/// enough that two consoles on one server do not take each other's replies.
pub(super) fn identity() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    format!("qzlauncher-{:016x}", h.finish())
}

struct Worker {
    target: Target,
    sink: Sink,
    rx: Receiver<Ctl>,
    ctl: Sender<Ctl>,
    stream: Arc<Mutex<Option<TcpStream>>>,
    stopped: Arc<AtomicBool>,
    identity: String,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn emit(&self, event: Event) {
        if !self.stopped() {
            (self.sink)(event);
        }
    }

    fn run(self) {
        let mut pending: Vec<String> = Vec::new();
        let mut attempt = 0u32;
        loop {
            if self.stopped() {
                return;
            }
            self.emit(Event::Connecting { attempt });
            let outcome = match connect(&self.target, &self.identity) {
                Ok(stream) => {
                    attempt = 0;
                    match self.serve(stream, &mut pending) {
                        Some(why) => Ok(why),
                        None => return,
                    }
                }
                Err(failure) => {
                    if self.stopped() {
                        return;
                    }
                    if failure.is_final() {
                        self.emit(Event::Failed(failure));
                        return;
                    }
                    log::debug!(
                        "connection to {}:{} failed: {failure:?}",
                        self.target.host,
                        self.target.port
                    );
                    Err(failure)
                }
            };
            let retry_in = RETRY_SECS[(attempt as usize).min(RETRY_SECS.len() - 1)];
            attempt += 1;
            self.emit(match outcome {
                Ok(why) => Event::Lost { why, retry_in },
                Err(failure) => Event::Retrying { failure, retry_in },
            });
            if !self.wait(Duration::from_secs(retry_in), &mut pending) {
                return;
            }
        }
    }

    /// Runs one established connection until it ends: `Some(why)` when it
    /// was lost, `None` when the client was stopped.
    fn serve(&self, stream: TcpStream, pending: &mut Vec<String>) -> Option<String> {
        let (reader, mut writer) = match stream.try_clone() {
            Ok(r) => (r, stream),
            Err(e) => return Some(e.to_string()),
        };
        if let (Ok(mut shared), Ok(copy)) = (self.stream.lock(), writer.try_clone()) {
            *shared = Some(copy);
        }
        // Stopped while connecting: the drop found no stream to close.
        if self.stopped() {
            let _ = writer.shutdown(Shutdown::Both);
            return None;
        }
        let mut why = std::iter::once(&"register")
            .chain(self.target.greeting)
            .find_map(|m| zmtp::write_message(&mut writer, m.as_bytes()).err())
            .map(|e| e.to_string());
        if why.is_none() {
            self.emit(Event::Connected);
            // Those after one that fails wait for the next connection.
            let mut sent = 0;
            for command in pending.iter() {
                sent += 1;
                if let Err(e) = zmtp::write_message(&mut writer, command.as_bytes()) {
                    why = Some(e.to_string());
                    break;
                }
            }
            pending.drain(..sent);
        }
        let sink = self.sink.clone();
        let stopped = self.stopped.clone();
        let ended = self.ctl.clone();
        let read = std::thread::Builder::new()
            .name("rcon reader".into())
            .spawn(move || read_lines(reader, &sink, &stopped, &ended));
        let stopped_by_user = if why.is_some() {
            false
        } else {
            loop {
                match self.rx.recv() {
                    Ok(Ctl::Send(command)) => {
                        if let Err(e) = zmtp::write_message(&mut writer, command.as_bytes()) {
                            why = Some(e.to_string());
                            break false;
                        }
                    }
                    Ok(Ctl::Ended(reason)) => {
                        why = Some(reason);
                        break false;
                    }
                    Ok(Ctl::Stop) | Err(_) => break true,
                }
            }
        };
        let _ = writer.shutdown(Shutdown::Both);
        if let Ok(mut shared) = self.stream.lock() {
            shared.take();
        }
        if let Ok(read) = read {
            let _ = read.join();
        }
        // The reader's own `Ended` may still wait in the queue; commands
        // that came meanwhile are kept for the next connection.
        while let Ok(ctl) = self.rx.try_recv() {
            match ctl {
                Ctl::Send(command) => keep(pending, command),
                Ctl::Ended(_) => {}
                Ctl::Stop => return None,
            }
        }
        if stopped_by_user || self.stopped() {
            None
        } else {
            why
        }
    }

    /// Waits `delay` before the next attempt, keeping commands sent
    /// meanwhile; false when the client was stopped.
    fn wait(&self, delay: Duration, pending: &mut Vec<String>) -> bool {
        let until = Instant::now() + delay;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Ctl::Send(command)) => keep(pending, command),
                Ok(Ctl::Ended(_)) => {}
                Ok(Ctl::Stop) | Err(RecvTimeoutError::Disconnected) => return false,
                Err(RecvTimeoutError::Timeout) => return !self.stopped(),
            }
        }
    }
}

fn keep(pending: &mut Vec<String>, command: String) {
    if pending.len() >= MAX_PENDING {
        pending.remove(0);
    }
    pending.push(command);
}

/// A bounded request, separate from the live console. In particular a
/// confirmed moderation action must not be queued for a later reconnect.
pub(super) fn connect_once(target: &Target) -> Result<TcpStream, Failure> {
    let stream = connect(target, &identity())?;
    stream
        .set_read_timeout(Some(CONNECT_TIMEOUT))
        .map_err(|e| Failure::Other(e.to_string()))?;
    Ok(stream)
}

/// Connects and authenticates.
fn connect(target: &Target, identity: &str) -> Result<TcpStream, Failure> {
    let addrs: Vec<SocketAddr> = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| Failure::Resolve(e.to_string()))?
        .collect();
    let mut last = Failure::Resolve("no address".into());
    let mut stream = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => {
                last = match e.kind() {
                    std::io::ErrorKind::TimedOut => Failure::Timeout,
                    std::io::ErrorKind::ConnectionRefused => Failure::Refused,
                    _ => Failure::Other(e.to_string()),
                }
            }
        }
    }
    let mut stream = stream.ok_or(last)?;
    let io = |e: std::io::Error| Failure::Other(e.to_string());
    stream.set_nodelay(true).map_err(io)?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT)).map_err(io)?;
    stream
        .set_write_timeout(Some(CONNECT_TIMEOUT))
        .map_err(io)?;
    let mechanism = if target.password.is_empty() {
        zmtp::Mechanism::Null
    } else {
        zmtp::Mechanism::Plain {
            username: "rcon",
            password: &target.password,
        }
    };
    zmtp::handshake(&mut stream, mechanism, "DEALER", identity.as_bytes()).map_err(
        |e| match e {
            zmtp::Error::Auth(reason) => Failure::Auth(reason),
            zmtp::Error::Mechanism { server } if server == "PLAIN" => Failure::NeedsPassword,
            zmtp::Error::Mechanism { server } if server == "NULL" => Failure::NoPasswordWanted,
            // Closed on our greeting: the mechanism we offered is the wrong one.
            zmtp::Error::Mechanism { server } if server.is_empty() => {
                if target.password.is_empty() {
                    Failure::NeedsPassword
                } else {
                    Failure::NoPasswordWanted
                }
            }
            zmtp::Error::Io(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                Failure::Timeout
            }
            other => Failure::Other(other.to_string()),
        },
    )?;
    // From now on the reader waits as long as the server is quiet.
    stream.set_read_timeout(None).map_err(io)?;
    Ok(stream)
}

/// Reads messages until the connection ends, passing on whole lines; then
/// tells the worker why it ended.
fn read_lines(stream: TcpStream, sink: &Sink, stopped: &AtomicBool, ended: &Sender<Ctl>) {
    let mut reader = BufReader::with_capacity(64 * 1024, stream);
    let mut lines = LineSplitter::default();
    let why = loop {
        match zmtp::read_message(&mut reader) {
            Ok(parts) => {
                let mut out = Vec::new();
                for part in parts {
                    lines.push(&part, &mut out);
                }
                if !out.is_empty() && !stopped.load(Ordering::SeqCst) {
                    sink(Event::Lines(out));
                }
            }
            Err(e) => break e.to_string(),
        }
    };
    let _ = ended.send(Ctl::Ended(why));
}

/// Joins the pieces of the server's output and cuts them into lines. Bytes
/// are kept until a line ends, so a character split between two messages
/// is decoded whole.
#[derive(Default)]
pub struct LineSplitter {
    partial: Vec<u8>,
}

impl LineSplitter {
    pub fn push(&mut self, data: &[u8], out: &mut Vec<String>) {
        self.partial.extend_from_slice(data);
        let mut start = 0;
        while let Some(at) = self.partial[start..].iter().position(|&b| b == b'\n') {
            let end = start + at;
            let line = self.partial[start..end]
                .strip_suffix(b"\r")
                .unwrap_or(&self.partial[start..end]);
            out.push(String::from_utf8_lossy(line).into_owned());
            start = end + 1;
        }
        self.partial.drain(..start);
        if self.partial.len() > MAX_PARTIAL_LINE {
            out.push(String::from_utf8_lossy(&self.partial).into_owned());
            self.partial.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn lines_are_cut_at_line_ends_across_messages() {
        let mut s = LineSplitter::default();
        let mut out = Vec::new();
        s.push(b"print \"hel", &mut out);
        assert!(out.is_empty());
        // "ж" is two bytes, split between two messages.
        let zh = "ж".as_bytes();
        s.push(&[b"lo\n\"print \"".as_slice(), &zh[..1]].concat(), &mut out);
        s.push(&[&zh[1..], b"\r\nlast\n".as_slice()].concat(), &mut out);
        assert_eq!(out, ["print \"hello", "\"print \"ж", "last"]);
    }

    fn events() -> (Sink, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        (Arc::new(move |e| tx.lock().unwrap().send(e).unwrap()), rx)
    }

    fn next(rx: &Receiver<Event>) -> Event {
        rx.recv_timeout(Duration::from_secs(5)).expect("an event")
    }

    #[test]
    fn connects_registers_sends_and_receives() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let initiate =
                zmtp::tests::serve_plain(&mut s, |u, p| u == "rcon" && p == "pw", false).unwrap();
            assert!(initiate.is_some());
            assert_eq!(
                zmtp::read_message(&mut s).unwrap(),
                vec![b"register".to_vec()]
            );
            assert_eq!(
                zmtp::read_message(&mut s).unwrap(),
                vec![b"status".to_vec()]
            );
            zmtp::write_message(&mut s, b"print \"map: campgrounds").unwrap();
            zmtp::write_message(&mut s, b"\\n\"\n").unwrap();
            s.flush().unwrap();
            // Wait for the client to go.
            let _ = zmtp::read_message(&mut s);
        });
        let (sink, rx) = events();
        let client = Client::start(
            Target {
                host: "127.0.0.1".into(),
                port,
                password: "pw".into(),
                greeting: &[],
            },
            sink,
        );
        assert_eq!(next(&rx), Event::Connecting { attempt: 0 });
        assert_eq!(next(&rx), Event::Connected);
        client.send("status");
        assert_eq!(
            next(&rx),
            Event::Lines(vec!["print \"map: campgrounds\\n\"".into()])
        );
        drop(client);
        server.join().unwrap();
        // Stopped: no further events.
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn a_wrong_password_ends_the_client() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            zmtp::tests::serve_plain(&mut s, |_, p| p == "right", true).unwrap();
        });
        let (sink, rx) = events();
        let _client = Client::start(
            Target {
                host: "127.0.0.1".into(),
                port,
                password: "wrong".into(),
                greeting: &[],
            },
            sink,
        );
        assert_eq!(next(&rx), Event::Connecting { attempt: 0 });
        assert_eq!(next(&rx), Event::Failed(Failure::Auth(String::new())));
        server.join().unwrap();
    }

    #[test]
    fn nothing_on_the_port_is_refused_and_tried_again() {
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (sink, rx) = events();
        let _client = Client::start(
            Target {
                host: "127.0.0.1".into(),
                port,
                password: String::new(),
                greeting: &[],
            },
            sink,
        );
        assert_eq!(next(&rx), Event::Connecting { attempt: 0 });
        assert_eq!(
            next(&rx),
            Event::Retrying {
                failure: Failure::Refused,
                retry_in: 1
            }
        );
        // Tried again, until stopped.
        assert_eq!(next(&rx), Event::Connecting { attempt: 1 });
    }

    /// Against a real server: `QL_RCON_TEST=host:port:password`, and
    /// optionally `QL_RCON_COMMAND` (default `serverinfo`); prints the
    /// answer. `cargo test live_server -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_server() {
        let spec = std::env::var("QL_RCON_TEST").expect("QL_RCON_TEST=host:port:password");
        let mut parts = spec.splitn(3, ':');
        let host = parts.next().unwrap().to_owned();
        let port = parts.next().and_then(|p| p.parse().ok()).expect("a port");
        let password = parts.next().unwrap_or_default().to_owned();
        let command = std::env::var("QL_RCON_COMMAND").unwrap_or_else(|_| "serverinfo".into());
        let (sink, rx) = events();
        let client = Client::start(
            Target {
                host,
                port,
                password,
                greeting: &[],
            },
            sink,
        );
        assert_eq!(next(&rx), Event::Connecting { attempt: 0 });
        assert_eq!(next(&rx), Event::Connected);
        client.send(&command);
        let until = Instant::now() + Duration::from_secs(3);
        let mut got = 0;
        while let Ok(event) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
            let Event::Lines(lines) = event else {
                panic!("{event:?}")
            };
            for line in lines {
                println!("{line}");
                got += 1;
            }
        }
        assert!(got > 0, "no answer to {command}");
    }

    #[test]
    fn a_lost_connection_is_restored_with_the_commands_typed_meanwhile() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (sent_tx, sent_rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            // The first connection is dropped once registered.
            let (mut s, _) = listener.accept().unwrap();
            zmtp::tests::serve_plain(&mut s, |_, _| true, false).unwrap();
            zmtp::read_message(&mut s).unwrap();
            drop(s);
            let (mut s, _) = listener.accept().unwrap();
            zmtp::tests::serve_plain(&mut s, |_, _| true, false).unwrap();
            assert_eq!(
                zmtp::read_message(&mut s).unwrap(),
                vec![b"register".to_vec()]
            );
            assert_eq!(
                zmtp::read_message(&mut s).unwrap(),
                vec![b"players".to_vec()]
            );
            sent_tx.send(zmtp::read_message(&mut s).unwrap()).unwrap();
            let _ = zmtp::read_message(&mut s);
        });
        let (sink, rx) = events();
        let client = Client::start(
            Target {
                host: "127.0.0.1".into(),
                port,
                password: "x".into(),
                greeting: &["players"],
            },
            sink,
        );
        assert_eq!(next(&rx), Event::Connecting { attempt: 0 });
        assert_eq!(next(&rx), Event::Connected);
        assert!(matches!(next(&rx), Event::Lost { retry_in: 1, .. }));
        client.send("status");
        assert_eq!(next(&rx), Event::Connecting { attempt: 1 });
        assert_eq!(next(&rx), Event::Connected);
        assert_eq!(
            sent_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            vec![b"status".to_vec()]
        );
        drop(client);
        server.join().unwrap();
    }
}
