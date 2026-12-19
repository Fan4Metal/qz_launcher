//! The player's own servers: their addresses with the RCON port and
//! password, kept in `my_servers.json` beside the settings. A file of its
//! own, as the passwords are in the clear: `settings.json` can be shown to
//! others. QL Console's list (`%APPDATA%\QL Console\data\servers.json`) can
//! be taken in; that file is only read.

use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "my_servers.json";
/// By Quake Live's convention RCON listens this much above the game's port.
const RCON_OFFSET: u16 = 1000;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct MyServer {
    /// The game's address, as everywhere in the launcher.
    pub addr: SocketAddrV4,
    pub rcon_port: u16,
    #[serde(default)]
    pub rcon_password: String,
    /// The name last heard, shown until the server answers.
    #[serde(default)]
    pub name: String,
}

/// The RCON port of a server on the game port `port`, unless set apart.
pub fn default_rcon_port(port: u16) -> u16 {
    port.checked_add(RCON_OFFSET).unwrap_or(port)
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    servers: Vec<MyServer>,
}

fn own_file() -> Option<PathBuf> {
    Some(crate::settings::location().dir()?.join(FILE_NAME))
}

/// The list at start, and what went wrong with it, to be told.
pub fn load() -> (Vec<MyServer>, Option<String>) {
    own_file().map_or_else(Default::default, |file| load_from(&file))
}

fn load_from(file: &Path) -> (Vec<MyServer>, Option<String>) {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Default::default(),
        Err(e) => return (Vec::new(), Some(format!("{}: {e}", file.display()))),
    };
    match serde_json::from_str::<File>(&text) {
        Ok(list) => (list.servers, None),
        Err(e) => {
            // Kept for the user to mend: the next save would replace it.
            let moved = file.with_extension("json.broken");
            if let Err(e) = std::fs::rename(file, &moved) {
                log::error!("cannot move the unreadable {}: {e}", file.display());
            }
            (Vec::new(), Some(format!("{}: {e}", moved.display())))
        }
    }
}

pub fn save(servers: Vec<MyServer>) -> Result<(), String> {
    let file = own_file().ok_or("there is no settings folder")?;
    crate::settings::write_json(&file, &File { servers })
        .map_err(|e| format!("{}: {e}", file.display()))
}

/// QL Console's list, when it is there.
pub fn ql_console_file() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("APPDATA")?)
        .join("QL Console")
        .join("data")
        .join("servers.json");
    file.is_file().then_some(file)
}

/// The servers of QL Console's list, and how many were left out for an
/// address that is not IPv4.
pub fn read_ql_console(file: &Path) -> Result<(Vec<MyServer>, usize), String> {
    #[derive(Deserialize)]
    struct Theirs {
        servers: Vec<Their>,
    }
    #[derive(Deserialize)]
    #[serde(default)]
    struct Their {
        name: String,
        host: String,
        rcon_port: u16,
        rcon_password: String,
    }
    impl Default for Their {
        fn default() -> Self {
            Self {
                name: String::new(),
                host: String::new(),
                rcon_port: 28960,
                rcon_password: String::new(),
            }
        }
    }
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let theirs: Theirs = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let total = theirs.servers.len();
    let servers: Vec<MyServer> = theirs
        .servers
        .into_iter()
        .filter_map(|s| {
            let ip = s.host.trim().parse().ok()?;
            // QL Console keeps the RCON port only.
            let port = s
                .rcon_port
                .checked_sub(RCON_OFFSET)
                .filter(|p| *p > 0)
                .unwrap_or(27960);
            Some(MyServer {
                addr: SocketAddrV4::new(ip, port),
                rcon_port: s.rcon_port,
                rcon_password: s.rcon_password,
                name: s.name,
            })
        })
        .collect();
    let skipped = total - servers.len();
    Ok((servers, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qz_my_servers_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trips_and_a_broken_list_is_moved_aside() {
        let d = dir("own");
        let file = d.join(FILE_NAME);
        assert!(matches!(load_from(&file), (list, None) if list.is_empty()));
        let server = MyServer {
            addr: "1.2.3.4:27961".parse().unwrap(),
            rcon_port: default_rcon_port(27961),
            rcon_password: "pw".into(),
            name: "^1Mine".into(),
        };
        let list = File {
            servers: vec![server.clone()],
        };
        crate::settings::write_json(&file, &list).unwrap();
        let (read, problem) = load_from(&file);
        assert!(read == [server] && read[0].rcon_port == 28961 && problem.is_none());

        std::fs::write(&file, "{ not json").unwrap();
        let (read, problem) = load_from(&file);
        assert!(read.is_empty() && problem.is_some() && !file.exists());
        let kept = std::fs::read_to_string(file.with_extension("json.broken")).unwrap();
        assert_eq!(kept, "{ not json");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn takes_ql_console_s_list() {
        let d = dir("import");
        let file = d.join("servers.json");
        std::fs::write(
            &file,
            r#"{"servers": [
                {"name": "QL4", "host": "1.2.3.4", "rcon_port": 28961, "rcon_password": "pw",
                 "stats_port": 27961, "stats_enabled": false},
                {"host": "5.6.7.8", "rcon_port": 500},
                {"host": "ql.example.com"}]}"#,
        )
        .unwrap();
        let (servers, skipped) = read_ql_console(&file).unwrap();
        assert_eq!((servers.len(), skipped), (2, 1));
        assert_eq!(servers[0].addr.to_string(), "1.2.3.4:27961");
        assert_eq!(servers[0].rcon_password, "pw");
        assert_eq!(servers[1].addr.to_string(), "5.6.7.8:27960");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_rcon_port_stays_in_range() {
        assert_eq!(default_rcon_port(27960), 28960);
        assert_eq!(default_rcon_port(65000), 65000);
    }
}
