// Server settings: Discord's guild administration. `api` builds each REST call, `access` decides which
// pages and controls the signed-in member may use, `audit` turns audit-log entries into sentences;
// `view` draws the window on the shared settings shell, with `roles`, `lists` and `members` for their pages
// (`member_dates` and `member_bulk` for the members table's date filters and bulk actions), and
// `registry` lists every setting for the window's search.
pub mod access;
pub mod api;
pub(crate) mod applications;
pub mod audit;
pub mod automod_rule;
pub mod community_setup;
#[cfg(debug_assertions)]
pub mod demo;
#[cfg(debug_assertions)]
pub mod demo_more;
mod discovery_listing;
mod finder;
pub mod lists;
pub mod member_bulk;
pub mod member_dates;
mod member_filters;
mod member_live;
mod member_row;
pub mod members;
pub mod perms;
pub mod picker;
pub mod registry;
pub mod requirement;
mod automod_bar;
pub mod automod_open;
mod automod_words;
mod integration;
mod engagement;
mod profile_card;
mod profile_games;
mod safety_facts;
pub(crate) mod leaving;
mod public_profile;
mod safety;
mod transfer;
mod widget;
pub mod roles;
pub mod live;
pub mod save;
pub mod session;
pub mod view;
pub mod welcome;
pub mod webhooks;
