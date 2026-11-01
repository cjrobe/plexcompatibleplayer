//! Reel - A modern media player library
//!
//! This library provides the core functionality for the Reel media player,
//! including backends for Plex and Jellyfin, database layer, and services.

// Without GTK, the core's workers and broker get Relm4's API from the shim.
#[cfg(not(feature = "gtk"))]
extern crate relm4_shim as relm4;

#[cfg(feature = "gtk")]
pub mod app;
pub mod backends;
pub mod cache;
pub mod config;
pub mod constants;
pub mod core;
pub mod db;
pub mod mapper;
pub mod models;
#[cfg(feature = "gtk")]
pub mod player;
pub mod services;
#[cfg(feature = "gtk")]
pub mod ui;
pub mod utils;
pub mod workers;

// The core publishes through ui::shared::broker, the one UI file it needs.
#[cfg(not(feature = "gtk"))]
pub mod ui {
    pub mod shared {
        pub mod broker;
    }
}

#[cfg(test)]
pub mod test_utils;
