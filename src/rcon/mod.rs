//! RCON of a Quake Live server, for the player's own servers: the ZeroMQ
//! protocol (`zmtp.rs`), the client that keeps a connection (`client.rs`),
//! the server's output made readable (`text.rs`), the lines of a console
//! (`scrollback.rs`), the command line's suggestions (`commands.rs`) and
//! what is known of one server while the launcher runs (`session.rs`).
//! Taken from QL Console (`../ql_console_gpui`); `client.rs` and `zmtp.rs`
//! are kept close to it, so that fixes can be carried over.

mod client;
pub mod commands;
mod scrollback;
mod session;
pub mod text;
mod zmtp;

pub use client::{Event, Sink};
pub use scrollback::Scrollback;
pub use session::{Link, OutputOptions, Session};
