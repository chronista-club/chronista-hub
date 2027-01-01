pub mod account;
pub mod app;
pub mod auth;
pub mod config;
pub mod consumer;
pub mod db;
pub mod event_log;
pub mod fields;
pub mod front_door;
pub mod mailbox;
pub mod model;
pub mod moderation;
pub mod persona;
pub mod presence;
pub mod product_token;
pub mod profile;
pub mod rooms;
pub mod settings;
pub mod start;
pub mod storage;
pub mod unison_server;
pub mod web;

pub const SERVICE_NAME: &str = "chronista-hub";
// health と federation identity の版数がずれないよう Cargo.toml を参照する。
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
