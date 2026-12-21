//! Commands given to one player from the server's card. The card knows the
//! players by name (A2S), the game's commands want the slot, and a slot is
//! soon someone else's: so each order asks for a fresh `players`, unseen,
//! and goes to the slot the name has there, or nowhere (see
//! `Session::order`).

use super::text::Player;
use crate::servers::strip_colors;

/// A team of `put`, by the letter the game reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Team {
    Red,
    Blue,
    /// The game itself, in the modes without teams.
    Free,
    Spectators,
}

impl Team {
    fn letter(self) -> char {
        match self {
            Team::Red => 'r',
            Team::Blue => 'b',
            Team::Free => 'f',
            Team::Spectators => 's',
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Order {
    /// A message only this player sees, as `server whisper: …`.
    Tell {
        color: usize,
        text: String,
    },
    Mute,
    Unmute,
    Put(Team),
    Kick,
    /// Out until the match ends.
    TempBan,
    Ban,
    /// Nothing is sent: the Steam ID is wanted.
    CopyId,
}

impl Order {
    /// The command for the player in `slot`, if there is one to send.
    pub fn command(&self, slot: u32) -> Option<String> {
        Some(match self {
            // The server forwards the quoted argument to the player's print
            // command verbatim. The line feed must be inside that argument.
            Order::Tell { color, text } => format!("tell {slot} \"^{color}{}\n\"", message(text)),
            Order::Mute => format!("mute {slot}"),
            Order::Unmute => format!("unmute {slot}"),
            Order::Put(team) => format!("put {slot} {}", team.letter()),
            Order::Kick => format!("clientkick {slot}"),
            Order::TempBan => format!("tempban {slot}"),
            Order::Ban => format!("ban {slot}"),
            Order::CopyId => return None,
        })
    }

    /// The server's list of players changes with it.
    pub fn moves_players(&self) -> bool {
        matches!(
            self,
            Order::Put(_) | Order::Kick | Order::TempBan | Order::Ban
        )
    }
}

/// A message as one quoted word of the server's console: there a `;` or a
/// `//` is only text, and a quote would end it.
fn message(text: &str) -> String {
    text.trim()
        .chars()
        .map(|c| match c {
            '"' => '\'',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// Why an order went nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    /// No player of that name in the fresh list.
    Gone,
    /// More than one.
    Several,
    /// The list did not come.
    NoAnswer,
    NoConnection,
}

/// What became of an order.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub name: String,
    pub order: Order,
    pub result: Result<Player, Missed>,
}

/// The only player of that name, in the colours of A2S or without.
pub fn find<'a>(
    name: &str,
    players: impl Iterator<Item = &'a Player>,
) -> Result<&'a Player, Missed> {
    let name = strip_colors(name);
    let mut named = players.filter(|p| p.name == name.trim());
    match (named.next(), named.next()) {
        (Some(player), None) => Ok(player),
        (Some(_), Some(_)) => Err(Missed::Several),
        _ => Err(Missed::Gone),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_stays_one_word_of_the_console() {
        let tell = |color, text: &str| {
            Order::Tell {
                color,
                text: text.into(),
            }
            .command(3)
            .unwrap()
        };
        assert_eq!(
            tell(2, " hi; quit // now "),
            "tell 3 \"^2hi; quit // now\n\""
        );
        assert_eq!(tell(5, "a\" ;quit \"b\nc"), "tell 3 \"^5a' ;quit 'b c\n\"");
        assert_eq!(tell(7, "Привет!\r\n"), "tell 3 \"^7Привет!\n\"");
    }

    #[test]
    fn commands_take_the_slot() {
        assert_eq!(Order::Kick.command(0).unwrap(), "clientkick 0");
        assert_eq!(Order::Put(Team::Free).command(12).unwrap(), "put 12 f");
        assert_eq!(Order::CopyId.command(1), None);
    }

    #[test]
    fn a_name_is_found_once_or_not_at_all() {
        let player = |slot, name: &str| Player {
            slot,
            steam_id: format!("7656119000000000{slot}"),
            role: String::new(),
            name: name.into(),
        };
        let list = [player(0, "Twin"), player(1, "One"), player(2, "Twin")];
        assert_eq!(find("^1On^7e ", list.iter()).unwrap().slot, 1);
        assert_eq!(find("Twin", list.iter()), Err(Missed::Several));
        assert_eq!(find("one", list.iter()), Err(Missed::Gone));
    }
}
