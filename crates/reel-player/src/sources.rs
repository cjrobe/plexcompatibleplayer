//! Turning saved servers into live ones, and naming them.
//!
//! Copied from Reel's GTK side, which the core build leaves out: keep in step
//! with `src/app/source_factory.rs` (`build_source`) and
//! `src/components/connection.rs` (`normalize_server_url`,
//! `jellyfin_display_name`).

use std::sync::Arc;

use reel::models::media::SourceType;
use reel::models::source::Source;
use reel::services::jellyfin::api::JellyfinClient;
use reel::services::jellyfin::source::JellyfinSource;
use reel::services::media_source::MediaSource;
use reel::services::plex::api::PlexClient;
use reel::services::plex::source::PlexSource;

/// A live source for a saved server, or `None` for local folders.
pub fn build_source(source: &Source, is_remote: bool) -> Option<Arc<dyn MediaSource>> {
    match source.source_type {
        SourceType::Plex => {
            let client =
                PlexClient::new(&source.config.url, &source.config.token).with_remote(is_remote);
            Some(Arc::new(PlexSource::new(client, source.name.clone())))
        }
        SourceType::Jellyfin => {
            let user_id = source.config.user_id.clone().unwrap_or_default();
            let device_id = reel::services::jellyfin::auth::device_id(&reel::config::data_dir());
            let client = JellyfinClient::new(
                &source.config.url,
                &source.config.token,
                &user_id,
                &device_id,
            )
            .with_remote(is_remote);
            Some(Arc::new(JellyfinSource::new(client, source.name.clone())))
        }
        SourceType::Local => None,
    }
}

/// Adds `https://` when there's no scheme and drops a trailing slash.
pub fn normalize_server_url(input: &str) -> String {
    let trimmed = input.trim();
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    with_scheme.trim_end_matches('/').to_string()
}

/// A Jellyfin server's name: its host, or a generic fallback.
pub fn jellyfin_display_name(url: &str) -> String {
    let normalized = normalize_server_url(url);
    let without_scheme = normalized
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(&normalized);
    let host = without_scheme
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("");
    if host.is_empty() {
        "Jellyfin Server".to_string()
    } else {
        host.to_string()
    }
}
