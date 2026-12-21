//! Native server bans. The access list also contains administrators,
//! moderators and cleared entries, none of which should offer an unban.

use std::io::BufReader;
use std::net::TcpStream;
use std::time::Instant;

use super::{client, session, text, zmtp};
use crate::my_servers::MyServer;
use crate::servers::strip_colors;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ban {
    pub steam_id: u64,
    pub temporary: bool,
}

fn invalid_list() -> String {
    tr!(
        "Incomplete or unexpected listaccess reply. Refresh the list.",
        "Неполный или неожиданный ответ на listaccess. Обновите список."
    )
    .into()
}

#[derive(Default)]
struct AccessList {
    pages: Option<usize>,
    bans: Vec<Ban>,
}

impl AccessList {
    // listaccess takes a zero-based index but prints one-based page numbers.
    fn page(&mut self, index: usize, lines: &[String]) -> Result<(), String> {
        let mut header = false;
        let mut separator = false;
        let mut entries = 0;
        for raw in lines {
            let line = strip_colors(&text::clean_output_line(raw.trim()));
            let line = line.trim();
            if let Some(page) = line.strip_prefix("Access List: Page ") {
                let (number, count) = page.split_once(" of ").ok_or_else(invalid_list)?;
                let count = count.parse::<usize>().map_err(|_| invalid_list())?;
                if header
                    || number.parse::<usize>().ok() != Some(index + 1)
                    || !(index + 1..=512).contains(&count)
                    || self.pages.is_some_and(|pages| pages != count)
                {
                    return Err(invalid_list());
                }
                self.pages = Some(count);
                header = true;
                continue;
            }
            if !header {
                continue;
            }
            if line.starts_with("====") {
                separator = true;
                continue;
            }
            let fields = line.split_whitespace().collect::<Vec<_>>();
            match fields.as_slice() {
                [id, "BAN", kind @ ("PERM" | "TEMP")] => {
                    let steam_id = id.parse::<u64>().map_err(|_| invalid_list())?;
                    if steam_id == 0 || steam_id > i64::MAX as u64 {
                        return Err(invalid_list());
                    }
                    self.bans.push(Ban {
                        steam_id,
                        temporary: *kind == "TEMP",
                    });
                }
                [_, "MOD" | "ADMIN" | "ROOT", "PERM" | "TEMP"] | [_, "PERM" | "TEMP"] => {}
                [_, "BAN", ..] => return Err(invalid_list()),
                _ => continue, // Unrelated output on the registered connection.
            }
            entries += 1;
        }
        if !header
            || (!separator && entries == 0)
            || (self.pages != Some(index + 1) && entries != 20)
        {
            return Err(invalid_list());
        }
        Ok(())
    }
}

fn send(io: &mut BufReader<TcpStream>, command: &str) -> Result<(), String> {
    zmtp::write_message(io.get_mut(), command.as_bytes()).map_err(|e| e.to_string())
}

/// The final page can have zero rows. Use a unique echo after each request
/// to distinguish a complete page from a pause between network packets.
fn read_page(io: &mut BufReader<TcpStream>, index: usize) -> Result<Vec<String>, String> {
    let end = client::identity();
    send(io, &format!("listaccess {index}"))?;
    send(io, &format!("echo {end}"))?;
    let mut splitter = client::LineSplitter::default();
    let mut lines = Vec::new();
    let start = Instant::now();
    while start.elapsed() < client::CONNECT_TIMEOUT && lines.len() < 1024 {
        for part in zmtp::read_message(io).map_err(|e| e.to_string())? {
            let first = lines.len();
            splitter.push(&part, &mut lines);
            if let Some(at) = lines[first..]
                .iter()
                .position(|line| text::clean_output_line(line).trim() == end)
            {
                lines.truncate(first + at);
                return Ok(lines);
            }
        }
    }
    Err(invalid_list())
}

/// One operation per connection, with no automatic retries of unban.
pub fn fetch(server: MyServer, lift: Option<Ban>) -> Result<Vec<Ban>, String> {
    let target = client::Target {
        host: server.addr.ip().to_string(),
        port: server.rcon_port,
        password: server.rcon_password,
        greeting: &[],
    };
    let stream = client::connect_once(&target).map_err(|e| session::failure_text(&e))?;
    let mut io = BufReader::new(stream);
    send(&mut io, "register")?;
    if let Some(ban) = lift {
        send(&mut io, &format!("unban {}", ban.steam_id))?;
    }
    let mut list = AccessList::default();
    let mut index = 0;
    loop {
        list.page(index, &read_page(&mut io, index)?)?;
        index += 1;
        if list.pages == Some(index) {
            break;
        }
    }
    if let Some(ban) = lift
        && list.bans.iter().any(|b| b.steam_id == ban.steam_id)
    {
        return Err(tr!(
            "The player is still banned. Refresh the list.",
            "Игрок по-прежнему забанен. Обновите список."
        )
        .into());
    }
    Ok(list.bans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    const PERMANENT: Ban = Ban {
        steam_id: 76561190000000001,
        temporary: false,
    };

    fn command(peer: &mut TcpStream) -> String {
        String::from_utf8(zmtp::read_message(peer).unwrap().remove(0)).unwrap()
    }

    fn simulate(lift: Option<Ban>, pages: Vec<String>) -> Result<Vec<Ban>, String> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let config = MyServer {
            addr: "127.0.0.1:27960".parse().unwrap(),
            rcon_port: listener.local_addr().unwrap().port(),
            rcon_password: "pw".into(),
            name: String::new(),
        };
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(client::CONNECT_TIMEOUT))
                .unwrap();
            zmtp::tests::serve_plain(&mut peer, |_, password| password == "pw", false).unwrap();
            assert_eq!(command(&mut peer), "register");
            if lift.is_some() {
                assert_eq!(command(&mut peer), "unban 76561190000000001");
            }
            let count = pages.len();
            for (index, rows) in pages.into_iter().enumerate() {
                assert_eq!(command(&mut peer), format!("listaccess {index}"));
                let echo = command(&mut peer);
                let marker = echo.strip_prefix("echo ").unwrap();
                let response = format!(
                    "print \"Access List: Page {} of {count}\n\"print \"=================\n\"{rows}zmq RCON command from client: {echo}\n{marker}\n",
                    index + 1
                );
                for part in response.as_bytes().chunks(53) {
                    zmtp::write_message(&mut peer, part).unwrap();
                }
            }
        });
        let result = fetch(config, lift);
        server.join().unwrap();
        result
    }

    #[test]
    fn reads_all_pages_and_excludes_permissions_and_cleared_rows() {
        let mut first = String::from("print \"76561190000000001 BAN   PERM\n\"");
        for i in 2..=20 {
            let role = ["MOD", "ADMIN", "ROOT", ""][i % 4];
            first.push_str(&format!("print \"765611900000000{i:02} {role}   PERM\n\""));
        }
        let last = "chat: hello\nprint \"^176561190000000021 BAN   TEMP^7\n\"";
        assert_eq!(
            simulate(None, vec![first, last.into()]).unwrap(),
            [
                PERMANENT,
                Ban {
                    steam_id: 76561190000000021,
                    temporary: true
                }
            ]
        );
    }

    #[test]
    fn handles_empty_list_and_verifies_unban_by_id() {
        assert!(simulate(None, vec![String::new()]).unwrap().is_empty());
        assert!(
            simulate(
                Some(PERMANENT),
                vec!["76561190000000001       PERM\n".into()]
            )
            .unwrap()
            .is_empty()
        );
        assert!(simulate(Some(PERMANENT), vec!["76561190000000001 BAN TEMP\n".into()]).is_err());
    }

    #[test]
    fn refuses_incomplete_or_unrecognized_pages() {
        let header = "Access List: Page 1 of 1";
        for lines in [
            vec!["unknown command: listaccess"],
            vec![header],
            vec![header, "====", "76561190000000001 BAN OTHER"],
            vec![header, "====", "invalid BAN PERM"],
            vec!["Access List: Page 2 of 2", "===="],
            vec!["Access List: Page 1 of 2", "===="],
        ] {
            let lines = lines.into_iter().map(String::from).collect::<Vec<_>>();
            assert!(AccessList::default().page(0, &lines).is_err());
        }
    }
}
