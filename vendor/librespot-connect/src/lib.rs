#![warn(missing_docs)]
#![doc=include_str!("../README.md")]

#[macro_use]
extern crate log;

use librespot_core as core;
use librespot_playback as playback;
use librespot_protocol as protocol;

mod context_resolver;
mod model;
// Waffle patch: the player seam, see player_seam.rs.
mod player_seam;
// Waffle patch: state reports off Spirc's command loop, see reporter.rs.
mod reporter;
mod shuffle_vec;
mod spirc;
mod state;

pub use model::*;
pub use player_seam::Playback;
pub use spirc::*;
pub use state::*;
