use std::{collections::HashMap, path::PathBuf, sync::OnceLock, time::Duration};

use futures::{SinkExt, StreamExt, channel::mpsc};
use serde_json::{Value, json};
use tokio::runtime::Runtime;
use tokio_tungstenite::tungstenite::Message as WsMessage;

mod activity;
mod call_log;
pub use activity::*;
use activity::{launch_error, parse_game_invite, parse_message_activity};
#[cfg(test)]
use activity::{oauth_code, parse_shelf};

const GATEWAY: &str = "wss://gateway.discord.gg/?v=10&encoding=json";
pub const API: &str = "https://discord.com/api/v10";
pub(crate) const CDN: &str = "https://cdn.discordapp.com";
pub(crate) const VIEW_CHANNEL: u64 = 1 << 10;

// The user-account gateway and several fields in these modules (nameplates, guild tags, member list ops,
// read states) are undocumented; shapes are from memory of the official client. Not verified live.

pub mod perm;

mod access;
mod blocked;
mod challenge;
mod client;
mod extra_events;
mod feed;
mod game_info;
mod gateway;
mod gifs;
mod guild;
mod http;
mod identity;
mod later;
mod message;
mod parse;
mod pacing;
mod parse_chat;
mod people;
mod profile;
mod read_only;
mod refused;
mod scheduled;
mod subscriptions;
mod threads;
mod unmade;
#[cfg(test)]
mod unmade_tests;
#[cfg(test)]
mod tests;
pub mod transport;
pub use transport::Method;

pub use access::*;
pub use blocked::Blocked;
pub use client::*;
pub use challenge::*;
pub use extra_events::*;
pub use feed::*;
pub use game_info::*;
pub use gifs::*;
pub use guild::*;
pub use http::*;
pub use identity::{identity, load_build_number};
pub use later::*;
pub use message::*;
pub use parse::*;
pub use parse_chat::*;
pub use people::*;
pub use profile::*;
pub use refused::*;
pub use scheduled::*;
pub use threads::*;
pub use unmade::{is_unmade, unmade_id};
use gateway::*;
pub use gateway::status_wire;
