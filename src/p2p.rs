// Waffle P2P: files over the upload limit shared from people's computers instead of Discord's CDN. The message
// carries a link holding the file's details and key; the file travels encrypted, piece by piece, between Waffle
// users, over iroh (QUIC, hole punching, a relay when that fails).

pub mod app;
pub mod auto;
pub mod cache;
pub mod card;
pub mod seeders;
pub mod crypt;
mod details;
pub mod disk;
pub mod manifest;
pub mod node;
pub use crate::cloud::rate;
pub mod swarm;
pub mod transfer;
pub mod wire;
