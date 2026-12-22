//! Valve's server queries (A2S) over UDP: a server's details and its
//! players. Quake Live servers answer them on their Steam query port (the
//! game's port unless set apart). Used for the favourites, which may be
//! missing from Steam's list, and for the players of the server selected.

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const HEADER: [u8; 4] = [0xff; 4];
const TIMEOUT: Duration = Duration::from_millis(1500);

/// The part of `A2S_INFO`'s answer the launcher shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub name: String,
    pub map: String,
    pub folder: String,
    pub game: String,
    pub players: u32,
    pub max_players: u32,
    pub bots: u32,
    pub password: bool,
    pub keywords: String,
    /// The game's port, when the server tells it (it may differ from the
    /// query port).
    pub port: Option<u16>,
}

/// One row of `A2S_PLAYER`'s answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub name: String,
    pub score: i32,
    /// Seconds on the server.
    pub time: f32,
}

/// Sends `request` and returns the answer, with the challenge round some
/// servers ask for (`0x41` and four bytes, sent back after the request).
/// Also returns the time of the last round trip.
fn ask(addr: SocketAddr, request: &[u8], challenge_at_end: bool) -> Result<(Vec<u8>, u32), String> {
    let socket = UdpSocket::bind(("0.0.0.0", 0)).map_err(|e| e.to_string())?;
    socket
        .set_read_timeout(Some(TIMEOUT))
        .map_err(|e| e.to_string())?;
    socket.connect(addr).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 4096];
    let mut message = request.to_vec();
    for _ in 0..3 {
        let sent = Instant::now();
        socket.send(&message).map_err(|e| e.to_string())?;
        let n = socket.recv(&mut buf).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => "no answer".to_owned(),
            _ => e.to_string(),
        })?;
        let ping = sent.elapsed().as_millis() as u32;
        let answer = &buf[..n];
        if answer.len() < 5 || answer[..4] != HEADER {
            return Err("not an A2S answer (split answers are not supported)".into());
        }
        if answer[4] == 0x41 && answer.len() >= 9 {
            let challenge = &answer[5..9];
            message = if challenge_at_end {
                [request, challenge].concat()
            } else {
                // A2S_PLAYER: the challenge replaces the -1 after the type.
                [&request[..5], challenge].concat()
            };
            continue;
        }
        return Ok((answer[4..].to_vec(), ping));
    }
    Err("the server kept asking for a challenge".into())
}

/// A reader of the answers' little-endian fields and C strings.
struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    fn byte(&mut self) -> Result<u8, String> {
        let b = *self.data.get(self.at).ok_or("answer cut short")?;
        self.at += 1;
        Ok(b)
    }

    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let b = self
            .data
            .get(self.at..self.at + N)
            .ok_or("answer cut short")?;
        self.at += N;
        Ok(b.try_into().unwrap())
    }

    fn string(&mut self) -> Result<String, String> {
        let rest = self.data.get(self.at..).ok_or("answer cut short")?;
        let end = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or("string not ended")?;
        self.at += end + 1;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    }

    fn done(&self) -> bool {
        self.at >= self.data.len()
    }
}

/// Parses the answer to `A2S_INFO` (after the four 0xff), type byte first.
pub fn parse_info(answer: &[u8]) -> Result<Info, String> {
    let mut r = Reader::new(answer);
    if r.byte()? != 0x49 {
        return Err("not an A2S_INFO answer".into());
    }
    let _protocol = r.byte()?;
    let name = r.string()?;
    let map = r.string()?;
    let folder = r.string()?;
    let game = r.string()?;
    let _app = r.bytes::<2>()?;
    let players = r.byte()? as u32;
    let max_players = r.byte()? as u32;
    let bots = r.byte()? as u32;
    let _kind = r.byte()?;
    let _environment = r.byte()?;
    let password = r.byte()? != 0;
    let _vac = r.byte()?;
    let _version = r.string()?;
    let mut info = Info {
        name,
        map,
        folder,
        game,
        players,
        max_players,
        bots,
        password,
        ..Default::default()
    };
    if r.done() {
        return Ok(info);
    }
    let flags = r.byte()?;
    if flags & 0x80 != 0 {
        info.port = Some(u16::from_le_bytes(r.bytes()?));
    }
    if flags & 0x10 != 0 {
        r.bytes::<8>()?;
    }
    if flags & 0x40 != 0 {
        r.bytes::<2>()?;
        r.string()?;
    }
    if flags & 0x20 != 0 {
        info.keywords = r.string()?;
    }
    Ok(info)
}

/// Parses the answer to `A2S_PLAYER`, type byte first.
pub fn parse_players(answer: &[u8]) -> Result<Vec<Player>, String> {
    let mut r = Reader::new(answer);
    if r.byte()? != 0x44 {
        return Err("not an A2S_PLAYER answer".into());
    }
    let count = r.byte()?;
    let mut players = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if r.done() {
            break;
        }
        let _index = r.byte()?;
        let name = r.string()?;
        let score = i32::from_le_bytes(r.bytes()?);
        let time = f32::from_le_bytes(r.bytes()?);
        players.push(Player { name, score, time });
    }
    Ok(players)
}

/// A server's details and the time it took to answer, in milliseconds.
pub fn info(addr: SocketAddr) -> Result<(Info, u32), String> {
    let mut request = HEADER.to_vec();
    request.push(b'T');
    request.extend_from_slice(b"Source Engine Query\0");
    let (answer, ping) = ask(addr, &request, true)?;
    Ok((parse_info(&answer)?, ping))
}

impl Player {
    /// The game puts `(Bot) ` before bot names.
    pub fn is_bot(&self) -> bool {
        self.name.starts_with("(Bot) ")
    }
}

impl Info {
    /// With the bots counted among `players` when the server tells of fewer:
    /// some count most of theirs as real players.
    pub fn with_bots_of(mut self, players: &[Player]) -> Self {
        self.check_bots(players);
        self
    }

    pub fn check_bots(&mut self, players: &[Player]) {
        self.bots = self
            .bots
            .max(players.iter().filter(|p| p.is_bot()).count() as u32);
    }
}

/// [`info`] with its bots checked against the list of players, which is
/// asked for only when someone is said to be playing.
pub fn checked_info(addr: SocketAddr) -> Result<(Info, u32), String> {
    let (info, ping) = info(addr)?;
    if info.players <= info.bots {
        return Ok((info, ping));
    }
    let players = players(addr).unwrap_or_default();
    Ok((info.with_bots_of(&players), ping))
}

/// The players on a server.
pub fn players(addr: SocketAddr) -> Result<Vec<Player>, String> {
    let mut request = HEADER.to_vec();
    request.push(b'U');
    request.extend_from_slice(&HEADER);
    let (answer, _) = ask(addr, &request, false)?;
    parse_players(&answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cstr(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }

    #[test]
    fn bots_passed_off_as_players_are_counted() {
        let player = |name: &str| Player {
            name: name.into(),
            score: 0,
            time: 1.0,
        };
        let info = |bots| Info {
            players: 3,
            bots,
            ..Default::default()
        };
        let list = ["(Bot) gamer", "(Bot) ^1r1sk", "Metal (Bot)"].map(player);
        assert_eq!(info(1).with_bots_of(&list).bots, 2);
        // No list, or one without them: as the server says.
        assert_eq!(info(1).with_bots_of(&[]).bots, 1);
        assert_eq!(info(3).with_bots_of(&list).bots, 3);
    }

    #[test]
    fn reads_an_info_answer() {
        let mut a = vec![0x49, 17];
        cstr(&mut a, "My CA server");
        cstr(&mut a, "bloodrun");
        cstr(&mut a, "baseq3");
        cstr(&mut a, "Clan Arena");
        a.extend_from_slice(&[0x48, 0x4e]); // app
        a.extend_from_slice(&[6, 16, 0, b'd', b'w', 1, 1]);
        cstr(&mut a, "1069");
        a.push(0x80 | 0x20);
        a.extend_from_slice(&27960u16.to_le_bytes());
        cstr(&mut a, "ca,minqlx");
        let info = parse_info(&a).unwrap();
        assert_eq!(info.name, "My CA server");
        assert_eq!(info.map, "bloodrun");
        assert_eq!(info.game, "Clan Arena");
        assert_eq!((info.players, info.max_players, info.bots), (6, 16, 0));
        assert!(info.password);
        assert_eq!(info.port, Some(27960));
        assert_eq!(info.keywords, "ca,minqlx");
    }

    #[test]
    fn reads_a_players_answer() {
        let mut a = vec![0x44, 2];
        a.push(0);
        cstr(&mut a, "^1anarki");
        a.extend_from_slice(&25i32.to_le_bytes());
        a.extend_from_slice(&120.5f32.to_le_bytes());
        a.push(1);
        cstr(&mut a, "sarge");
        a.extend_from_slice(&(-1i32).to_le_bytes());
        a.extend_from_slice(&3.0f32.to_le_bytes());
        let players = parse_players(&a).unwrap();
        assert_eq!(players.len(), 2);
        assert_eq!(players[0].name, "^1anarki");
        assert_eq!(players[0].score, 25);
        assert_eq!(players[1].score, -1);
    }

    #[test]
    fn short_answers_are_errors() {
        assert!(parse_info(&[0x49, 17, b'a']).is_err());
        assert!(parse_players(&[0x44]).is_err());
    }
}
