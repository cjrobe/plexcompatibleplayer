//! Reel's core as a library: the database, models, Plex and Jellyfin
//! services, settings and the player's plain types, without GTK.
//!
//! The reel binary (src/main.rs) declares these modules itself and isn't
//! changed by this file. Another interface builds against this library with
//! `default-features = false`.

// The binary uses these modules privately, so some of their crate-visible
// items are only reached from the GTK interface.
#![allow(dead_code)]

pub mod config;
pub mod db;
pub mod models;
pub mod navigation;
pub mod player;
#[allow(unused)]
pub mod schema;
pub mod services;
pub mod settings;
