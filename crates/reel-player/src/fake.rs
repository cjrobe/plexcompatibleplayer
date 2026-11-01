//! Fake mode: Reel's own fake Plex server (from its end-to-end tests) on a
//! local port, holding a fictional library. The app saves it as its only
//! server and reaches it through Reel's real Plex client, so everything past
//! signing in runs the same code as a real server.

use reel::services::plex::fake_server::{FakePlexServer, episode, movie, season, show};

pub const SERVER_NAME: &str = "Harbor House";

/// Starts the server. It runs until the returned handle is dropped.
pub async fn start() -> FakePlexServer {
    FakePlexServer::builder()
        .server_name(SERVER_NAME)
        .token("fake-token")
        .library("1", "Movies", "movie")
        .library("2", "TV Shows", "show")
        .item_in("1", movie("101", "The Lantern Fleet", 2019))
        .item_in("1", movie("102", "Breakwater Nights", 2021))
        .item_in("1", movie("103", "Salt and Signal", 2016))
        .item_in("1", movie("104", "North of the Pier", 2023))
        .item_in("2", show("201", "Tidewater", 2018))
        .item_in("2", show("202", "The Night Ferry", 2022))
        .child_of("201", season("2011", "Season 1", 1, "201"))
        .child_of("2011", episode("20111", "Low Water", 1, 1, "2011", "201"))
        .start()
        .await
}
