//! Your own cloud storage for files over the upload limit: they go to an account or bucket you linked, and the message
//! carries a link. rclone does the talking; Waffle downloads it when you first link a storage.
mod about;
mod bucket;
mod fetch;
mod linking;
pub mod shared;
pub mod stream;
pub mod card;
pub mod choice;
pub mod kept;
pub mod links;
pub mod logo;
pub mod note;
pub mod pick;
#[cfg_attr(not(feature = "p2p"), allow(dead_code))]
pub mod rate;
pub mod rclone;
pub mod saving;
pub mod setup;
pub mod share;
pub mod storage;

pub use bucket::Bucket;
pub use kept::{Cloud, Kept};
pub use storage::{Linked, Provider};
