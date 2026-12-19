//! The client side of ZMTP 3.0 (ZeroMQ's wire protocol, RFC 23) over TCP,
//! as much of it as a Quake Live server needs: the greeting, the NULL and
//! PLAIN mechanisms (RFC 24), and single- or multi-part messages.
//!
//! libzmq is not used: a DEALER or SUB peer of a server is a handful of
//! frames, and speaking them directly gives the app what libzmq hides
//! behind its monitor socket: a refused password is the server's ERROR
//! command (or the connection closed right after HELLO, as libzmq 4.1 and
//! older do), not a guess from connect and disconnect events, and an
//! unreachable server is a TCP error at once instead of endless retries.
//! It also spares a C library in the build.

use std::io::{self, Read, Write};

/// The longest frame accepted from a server. QL's prints are a few hundred
/// bytes; a larger length is a stream out of step, not a message.
const MAX_FRAME: u64 = 16 * 1024 * 1024;

/// Flag bits of a frame (RFC 23, "Framing").
const MORE: u8 = 0x01;
const LONG: u8 = 0x02;
const COMMAND: u8 = 0x04;

/// How the peer is to be authenticated.
#[derive(Clone, Copy, Debug)]
pub enum Mechanism<'a> {
    /// No password set: anyone may connect.
    Null,
    /// User name and password in the clear (QL: user `rcon` or `stats`).
    Plain {
        username: &'a str,
        password: &'a str,
    },
}

impl Mechanism<'_> {
    fn name(&self) -> &'static str {
        match self {
            Mechanism::Null => "NULL",
            Mechanism::Plain { .. } => "PLAIN",
        }
    }
}

#[derive(Debug)]
pub enum Error {
    /// The server refused the credentials, with its reason when it gave one.
    Auth(String),
    /// The server uses another mechanism: it wants a password while none is
    /// set (`server` is PLAIN), or wants none while one is. `server` is
    /// empty when it closed the connection before its greeting, as libzmq
    /// does on a mismatch.
    Mechanism {
        server: String,
    },
    /// The connection ended (EOF) where the protocol had more to come.
    Closed,
    /// The peer does not speak ZMTP 3, or broke the protocol.
    Protocol(String),
    Io(io::Error),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        if e.kind() == io::ErrorKind::UnexpectedEof {
            Error::Closed
        } else {
            Error::Io(e)
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Auth(reason) if reason.is_empty() => write!(f, "authentication failed"),
            Error::Auth(reason) => write!(f, "authentication failed: {reason}"),
            Error::Mechanism { server } if server.is_empty() => {
                write!(f, "the server closed the connection on our greeting")
            }
            Error::Mechanism { server } => write!(f, "the server uses the {server} mechanism"),
            Error::Closed => write!(f, "the connection was closed"),
            Error::Protocol(what) => write!(f, "protocol error: {what}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

/// One frame: a message part or a command.
#[derive(Debug, PartialEq, Eq)]
pub enum Frame {
    /// A part of a message; `more` when further parts follow.
    Message { body: Vec<u8>, more: bool },
    /// A command (`READY`, `ERROR`, `PING`…) with its data.
    Command { name: String, data: Vec<u8> },
}

/// The 64-byte greeting of a client (`as-server` 0) using `mechanism`.
fn greeting(mechanism: &str) -> [u8; 64] {
    let mut g = [0u8; 64];
    g[0] = 0xFF; // signature: 0xFF, 8 bytes of padding, 0x7F
    g[9] = 0x7F;
    g[10] = 3; // version 3.0
    g[11] = 0;
    g[12..12 + mechanism.len()].copy_from_slice(mechanism.as_bytes());
    g
}

/// Encodes one frame with `flags` (MORE, COMMAND), the size in one byte up
/// to 255 and in eight otherwise.
fn encode_frame(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 9);
    if body.len() > 255 {
        out.push(flags | LONG);
        out.extend_from_slice(&(body.len() as u64).to_be_bytes());
    } else {
        out.push(flags);
        out.push(body.len() as u8);
    }
    out.extend_from_slice(body);
    out
}

/// A command frame: the name's length, the name, the data.
fn encode_command(name: &str, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(1 + name.len() + data.len());
    body.push(name.len() as u8);
    body.extend_from_slice(name.as_bytes());
    body.extend_from_slice(data);
    encode_frame(COMMAND, &body)
}

/// The metadata of READY and INITIATE: each property is its name's length
/// (one byte), the name, the value's length (four bytes) and the value.
fn encode_metadata(props: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, value) in props {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&(value.len() as u32).to_be_bytes());
        out.extend_from_slice(value);
    }
    out
}

/// Reads one frame.
pub fn read_frame(r: &mut impl Read) -> Result<Frame, Error> {
    let mut flags = [0u8; 1];
    r.read_exact(&mut flags)?;
    let flags = flags[0];
    if flags & !(MORE | LONG | COMMAND) != 0 {
        return Err(Error::Protocol(format!("bad frame flags {flags:#04x}")));
    }
    let len = if flags & LONG != 0 {
        let mut n = [0u8; 8];
        r.read_exact(&mut n)?;
        u64::from_be_bytes(n)
    } else {
        let mut n = [0u8; 1];
        r.read_exact(&mut n)?;
        u64::from(n[0])
    };
    if len > MAX_FRAME {
        return Err(Error::Protocol(format!("a frame of {len} bytes")));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    if flags & COMMAND == 0 {
        return Ok(Frame::Message {
            body,
            more: flags & MORE != 0,
        });
    }
    // A command that does not parse keeps its whole body under the name
    // "?": libzmq 4.3.5 sends its ERROR to a ZMTP 3.0 peer as `^RROR`
    // without the length byte, and that still has to read as a refusal.
    let name_len = body.first().map_or(0, |&n| n as usize);
    if name_len == 0
        || body.len() < 1 + name_len
        || !body[1..1 + name_len].iter().all(u8::is_ascii_alphabetic)
    {
        return Ok(Frame::Command {
            name: "?".into(),
            data: body,
        });
    }
    let name = String::from_utf8_lossy(&body[1..1 + name_len]).into_owned();
    let data = body[1 + name_len..].to_vec();
    Ok(Frame::Command { name, data })
}

/// Reads one whole message, its parts in order. Commands between messages
/// (a ZMTP 3.1 `PING`) are skipped; an `ERROR` ends the connection.
pub fn read_message(r: &mut impl Read) -> Result<Vec<Vec<u8>>, Error> {
    let mut parts = Vec::new();
    loop {
        match read_frame(r)? {
            Frame::Message { body, more } => {
                parts.push(body);
                if !more {
                    return Ok(parts);
                }
            }
            Frame::Command { name, data } if name == "ERROR" => {
                return Err(Error::Protocol(format!(
                    "the server sent ERROR: {}",
                    error_reason(&data)
                )));
            }
            Frame::Command { .. } => {}
        }
    }
}

/// Writes a message of one part.
pub fn write_message(w: &mut impl Write, body: &[u8]) -> io::Result<()> {
    w.write_all(&encode_frame(0, body))?;
    w.flush()
}

/// The reason of an `ERROR` command: one length byte and the text. libzmq
/// 4.3 gives the ZAP status code ("400"), which says nothing more than the
/// refusal itself, so a bare number is dropped.
fn error_reason(data: &[u8]) -> String {
    let text = match data.split_first() {
        Some((&n, rest)) => {
            String::from_utf8_lossy(&rest[..rest.len().min(n as usize)]).into_owned()
        }
        None => String::new(),
    };
    if text.bytes().all(|b| b.is_ascii_digit()) {
        String::new()
    } else {
        text
    }
}

/// Performs the client's handshake on a connected stream: greetings, the
/// mechanism's commands, and our metadata (`socket_type`, and `identity`
/// when not empty: a ROUTER server addresses its replies by it). The
/// stream's read timeout, if set, bounds each wait for the server.
pub fn handshake<S: Read + Write>(
    stream: &mut S,
    mechanism: Mechanism<'_>,
    socket_type: &str,
    identity: &[u8],
) -> Result<(), Error> {
    stream.write_all(&greeting(mechanism.name()))?;
    stream.flush()?;

    // libzmq reads the whole greeting before it answers, and closes
    // without a byte when the mechanisms differ.
    let mut peer = [0u8; 64];
    match stream.read_exact(&mut peer[..1]) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
            return Err(Error::Mechanism {
                server: String::new(),
            });
        }
        other => other?,
    }
    stream.read_exact(&mut peer[1..])?;
    if peer[0] != 0xFF || peer[9] & 0x01 != 0x01 {
        return Err(Error::Protocol("not a ZeroMQ server".into()));
    }
    if peer[10] < 3 {
        return Err(Error::Protocol(format!(
            "ZMTP version {} is too old",
            peer[10]
        )));
    }
    let server_mech: String = peer[12..32]
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| b as char)
        .collect();
    if server_mech != mechanism.name() {
        return Err(Error::Mechanism {
            server: server_mech,
        });
    }

    let mut props: Vec<(&str, &[u8])> = vec![("Socket-Type", socket_type.as_bytes())];
    if !identity.is_empty() {
        props.push(("Identity", identity));
    }
    let metadata = encode_metadata(&props);

    match mechanism {
        Mechanism::Null => {
            stream.write_all(&encode_command("READY", &metadata))?;
            stream.flush()?;
            expect_ready(stream, "READY")
        }
        Mechanism::Plain { username, password } => {
            let (user, pass) = (username.as_bytes(), password.as_bytes());
            if user.len() > 255 || pass.len() > 255 {
                return Err(Error::Protocol(
                    "a user name or password longer than 255 bytes".into(),
                ));
            }
            let mut hello = Vec::with_capacity(2 + user.len() + pass.len());
            hello.push(user.len() as u8);
            hello.extend_from_slice(user);
            hello.push(pass.len() as u8);
            hello.extend_from_slice(pass);
            stream.write_all(&encode_command("HELLO", &hello))?;
            stream.flush()?;
            // libzmq up to 4.1 drops the connection on a wrong password
            // instead of answering ERROR; 4.3.5 sends a garbled ERROR (see
            // `read_frame`). Any command but WELCOME is a refusal.
            match read_frame(stream) {
                Ok(Frame::Command { name, .. }) if name == "WELCOME" => {}
                Ok(Frame::Command { name, data }) if name == "ERROR" => {
                    return Err(Error::Auth(error_reason(&data)));
                }
                Ok(Frame::Command { .. }) => return Err(Error::Auth(String::new())),
                Ok(other) => {
                    return Err(Error::Protocol(format!("expected WELCOME, got {other:?}")));
                }
                Err(Error::Closed) => return Err(Error::Auth(String::new())),
                Err(Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    return Err(Error::Auth(String::new()));
                }
                Err(e) => return Err(e),
            }
            stream.write_all(&encode_command("INITIATE", &metadata))?;
            stream.flush()?;
            expect_ready(stream, "READY")
        }
    }
}

/// Waits for the server's `READY`; its `ERROR` is a refusal.
fn expect_ready(stream: &mut impl Read, what: &str) -> Result<(), Error> {
    match read_frame(stream) {
        Ok(Frame::Command { name, .. }) if name == what => Ok(()),
        Ok(Frame::Command { name, data }) if name == "ERROR" => {
            Err(Error::Auth(error_reason(&data)))
        }
        Ok(other) => Err(Error::Protocol(format!("expected {what}, got {other:?}"))),
        Err(Error::Closed) => Err(Error::Auth(String::new())),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    /// The server's half of a PLAIN handshake, as libzmq does it: `accept`
    /// decides on the credentials; refused, it answers ERROR (libzmq 4.2+)
    /// or, with `close_on_refusal`, closes (libzmq 4.1).
    pub(crate) fn serve_plain(
        stream: &mut TcpStream,
        accept: impl Fn(&str, &str) -> bool,
        close_on_refusal: bool,
    ) -> Result<Option<Vec<u8>>, Error> {
        let mut peer = [0u8; 64];
        stream.read_exact(&mut peer)?;
        assert_eq!(&peer[12..17], b"PLAIN");
        let mut g = greeting("PLAIN");
        g[32] = 1; // as-server
        stream.write_all(&g)?;
        let Frame::Command { name, data } = read_frame(stream)? else {
            panic!("no HELLO")
        };
        assert_eq!(name, "HELLO");
        let ulen = data[0] as usize;
        let user = String::from_utf8(data[1..1 + ulen].to_vec()).unwrap();
        let plen = data[1 + ulen] as usize;
        let pass = String::from_utf8(data[2 + ulen..2 + ulen + plen].to_vec()).unwrap();
        if !accept(&user, &pass) {
            if !close_on_refusal {
                let mut reason = vec![20u8];
                reason.extend_from_slice(b"Invalid credentials.");
                stream.write_all(&encode_command("ERROR", &reason))?;
            }
            return Ok(None);
        }
        stream.write_all(&encode_command("WELCOME", &[]))?;
        let Frame::Command { name, data } = read_frame(stream)? else {
            panic!("no INITIATE")
        };
        assert_eq!(name, "INITIATE");
        stream.write_all(&encode_command(
            "READY",
            &encode_metadata(&[("Socket-Type", b"ROUTER")]),
        ))?;
        Ok(Some(data))
    }

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        (client, server)
    }

    #[test]
    fn frames_round_trip_short_and_long() {
        let long = vec![b'x'; 300];
        let mut buf = encode_frame(MORE, b"abc");
        buf.extend(encode_frame(0, &long));
        buf.extend(encode_command("PING", &[0, 0]));
        assert_eq!(buf[0], MORE);
        assert_eq!(buf[5], LONG); // the second frame's flags
        let mut r = &buf[..];
        assert_eq!(
            read_frame(&mut r).unwrap(),
            Frame::Message {
                body: b"abc".to_vec(),
                more: true
            }
        );
        assert_eq!(
            read_frame(&mut r).unwrap(),
            Frame::Message {
                body: long,
                more: false
            }
        );
        assert_eq!(
            read_frame(&mut r).unwrap(),
            Frame::Command {
                name: "PING".into(),
                data: vec![0, 0]
            }
        );
        assert!(matches!(read_frame(&mut r), Err(Error::Closed)));
    }

    #[test]
    fn a_message_gathers_its_parts_and_skips_commands() {
        let mut buf = encode_command("PING", &[0, 10]);
        buf.extend(encode_frame(MORE, b"one"));
        buf.extend(encode_frame(0, b"two"));
        let mut r = &buf[..];
        assert_eq!(
            read_message(&mut r).unwrap(),
            vec![b"one".to_vec(), b"two".to_vec()]
        );
    }

    #[test]
    fn plain_handshake_sends_the_identity() {
        let (mut client, mut server) = pair();
        let srv = std::thread::spawn(move || {
            serve_plain(&mut server, |u, p| u == "rcon" && p == "secret", false)
        });
        let mech = Mechanism::Plain {
            username: "rcon",
            password: "secret",
        };
        handshake(&mut client, mech, "DEALER", b"qlconsole-1").unwrap();
        let initiate = srv.join().unwrap().unwrap().unwrap();
        let expected = encode_metadata(&[("Socket-Type", b"DEALER"), ("Identity", b"qlconsole-1")]);
        assert_eq!(initiate, expected);
    }

    #[test]
    fn a_wrong_password_is_an_auth_error_either_way() {
        for close in [false, true] {
            let (mut client, mut server) = pair();
            let srv = std::thread::spawn(move || {
                let r = serve_plain(&mut server, |_, p| p == "right", close);
                drop(server);
                r
            });
            let mech = Mechanism::Plain {
                username: "rcon",
                password: "wrong",
            };
            let err = handshake(&mut client, mech, "DEALER", b"").unwrap_err();
            assert!(matches!(err, Error::Auth(_)), "close={close}: {err:?}");
            if !close {
                assert_eq!(
                    err.to_string(),
                    "authentication failed: Invalid credentials."
                );
            }
            srv.join().unwrap().unwrap();
        }
    }

    #[test]
    fn a_server_that_wants_a_password_says_so() {
        let (mut client, mut server) = pair();
        let srv = std::thread::spawn(move || {
            let mut peer = [0u8; 64];
            server.read_exact(&mut peer).unwrap();
            server.write_all(&greeting("PLAIN")).unwrap();
        });
        let err = handshake(&mut client, Mechanism::Null, "DEALER", b"").unwrap_err();
        assert!(
            matches!(&err, Error::Mechanism { server } if server == "PLAIN"),
            "{err:?}"
        );
        srv.join().unwrap();
    }

    #[test]
    fn libzmq_4_3_garbled_error_is_a_refusal() {
        let (mut client, mut server) = pair();
        let srv = std::thread::spawn(move || {
            let mut peer = [0u8; 64];
            server.read_exact(&mut peer).unwrap();
            let mut g = greeting("PLAIN");
            g[11] = 1;
            server.write_all(&g).unwrap();
            read_frame(&mut server).unwrap(); // HELLO
            // As libzmq 4.3.5 sent it, captured from the wire.
            server
                .write_all(&[
                    0x04, 0x09, 0x5e, b'R', b'R', b'O', b'R', 0x03, b'4', b'0', b'0',
                ])
                .unwrap();
        });
        let mech = Mechanism::Plain {
            username: "rcon",
            password: "nope",
        };
        let err = handshake(&mut client, mech, "DEALER", b"").unwrap_err();
        assert!(matches!(&err, Error::Auth(r) if r.is_empty()), "{err:?}");
        srv.join().unwrap();
        assert_eq!(error_reason(b"\x03400"), "");
        assert_eq!(error_reason(b"\x04Nope"), "Nope");
    }

    #[test]
    fn a_close_on_the_greeting_is_a_mechanism_mismatch() {
        let (mut client, mut server) = pair();
        let srv = std::thread::spawn(move || {
            let mut peer = [0u8; 64];
            server.read_exact(&mut peer).unwrap();
        });
        let err = handshake(&mut client, Mechanism::Null, "DEALER", b"").unwrap_err();
        assert!(
            matches!(&err, Error::Mechanism { server } if server.is_empty()),
            "{err:?}"
        );
        srv.join().unwrap();
    }

    #[test]
    fn something_else_on_the_port_is_not_zeromq() {
        let (mut client, mut server) = pair();
        let srv = std::thread::spawn(move || {
            server.write_all(&[b'H'; 64]).unwrap();
            // Read what the client sends until it closes: a socket closed
            // with unread data is reset on Windows, and the client could
            // see the reset before the bytes.
            let _ = std::io::copy(&mut server, &mut std::io::sink());
        });
        let err = handshake(&mut client, Mechanism::Null, "DEALER", b"").unwrap_err();
        assert!(matches!(err, Error::Protocol(_)), "{err:?}");
        drop(client);
        srv.join().unwrap();
    }
}
