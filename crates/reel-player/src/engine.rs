//! Work that waits on the network, run on the tokio runtime. Results come
//! back to the interface as [`Event`]s, each followed by a repaint.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use reel::models::library::LibrarySection;
use reel::models::media::SourceType;
use reel::models::source::{Source, SourceConfig};
use reel::services::jellyfin::auth as jf_auth;
use reel::services::media_source::MediaSource;
use reel::services::plex::auth::{self as plex_auth, PlexResource};
use tokio::runtime::Handle;
use tracing::{info, warn};

use crate::control::ControlReq;
use crate::sources::{jellyfin_display_name, normalize_server_url};

pub enum Event {
    /// Plex's sign-in page is open in the browser at this address.
    PlexWaiting {
        attempt: u64,
        auth_url: String,
    },
    PlexServers {
        attempt: u64,
        token: String,
        servers: Vec<PlexResource>,
    },
    /// Signed in and a connection chosen: the server to save.
    SignedIn {
        attempt: u64,
        source: Source,
        is_remote: bool,
    },
    SignInFailed {
        attempt: u64,
        message: String,
    },
    Libraries {
        source_id: String,
        result: Result<Vec<LibrarySection>, String>,
    },
    Control(ControlReq),
}

#[derive(Clone)]
pub struct Engine {
    rt: Handle,
    tx: Sender<Event>,
    ctx: egui::Context,
}

impl Engine {
    pub fn new(rt: Handle, tx: Sender<Event>, ctx: egui::Context) -> Self {
        Self { rt, tx, ctx }
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    pub fn send(&self, event: Event) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint();
    }

    pub fn load_libraries(&self, source_id: String, source: Arc<dyn MediaSource>) {
        let this = self.clone();
        self.rt.spawn(async move {
            let result = source.libraries().await.map_err(|e| e.to_string());
            if let Err(e) = &result {
                warn!("Loading libraries for {source_id} failed: {e}");
            }
            this.send(Event::Libraries { source_id, result });
        });
    }

    /// Opens Plex's sign-in page and waits for it, then lists the account's
    /// servers.
    pub fn plex_sign_in(&self, attempt: u64) {
        let this = self.clone();
        self.rt.spawn(async move {
            let client_id = plex_auth::client_identifier(&reel::config::data_dir());
            let failed = |message: String| Event::SignInFailed { attempt, message };
            let (pin_id, code, auth_url) = match plex_auth::request_pin(&client_id).await {
                Ok(pin) => pin,
                Err(e) => return this.send(failed(format!("Couldn't reach Plex: {e}"))),
            };
            // Reel opens it with xdg-open, which Windows and macOS don't have.
            if let Err(e) = open::that_detached(&auth_url) {
                warn!("Couldn't open the browser: {e}");
            }
            this.send(Event::PlexWaiting { attempt, auth_url });
            let token = match plex_auth::poll_for_token(&client_id, pin_id, &code).await {
                Ok(token) => token,
                Err(e) => return this.send(failed(e.to_string())),
            };
            info!("Plex sign-in succeeded");
            match plex_auth::discover_servers(&client_id, &token).await {
                Ok(servers) if servers.is_empty() => {
                    this.send(failed("Your Plex account has no media servers.".into()))
                }
                Ok(servers) => this.send(Event::PlexServers {
                    attempt,
                    token,
                    servers,
                }),
                Err(e) => this.send(failed(format!("Couldn't list your servers: {e}"))),
            }
        });
    }

    /// Finds the server's best working connection.
    pub fn plex_connect(&self, attempt: u64, token: String, server: PlexResource) {
        let this = self.clone();
        self.rt.spawn(async move {
            let event = match plex_auth::best_server_uri(&server).await {
                Some(selected) => Event::SignedIn {
                    attempt,
                    source: Source {
                        id: Source::make_id(SourceType::Plex, &selected.uri),
                        source_type: SourceType::Plex,
                        name: server.name.clone(),
                        config: SourceConfig {
                            url: selected.uri,
                            token,
                            user_id: None,
                        },
                        enabled: true,
                        last_synced_at: None,
                    },
                    is_remote: selected.is_remote,
                },
                None => Event::SignInFailed {
                    attempt,
                    message: format!("None of {}'s connections answered.", server.name),
                },
            };
            this.send(event);
        });
    }

    pub fn jellyfin_sign_in(&self, attempt: u64, url: String, user: String, password: String) {
        let this = self.clone();
        self.rt.spawn(async move {
            let url = normalize_server_url(&url);
            let device_id = jf_auth::device_id(&reel::config::data_dir());
            let event =
                match jf_auth::authenticate_by_name(&url, &device_id, &user, &password).await {
                    Ok((token, user_id)) => Event::SignedIn {
                        attempt,
                        source: Source {
                            id: Source::make_id(SourceType::Jellyfin, &url),
                            source_type: SourceType::Jellyfin,
                            name: jellyfin_display_name(&url),
                            config: SourceConfig {
                                url,
                                token,
                                user_id: Some(user_id),
                            },
                            enabled: true,
                            last_synced_at: None,
                        },
                        is_remote: false,
                    },
                    Err(e) => Event::SignInFailed {
                        attempt,
                        message: jellyfin_message(&e),
                    },
                };
            this.send(event);
        });
    }
}

/// Reel's wording for Jellyfin sign-in failures
/// (`src/components/connection.rs`, `connection_error_message`).
fn jellyfin_message(err: &reel::services::jellyfin::error::JellyfinError) -> String {
    use reel::services::jellyfin::error::JellyfinError;
    match err {
        JellyfinError::Unauthorized => "Incorrect username or password.".into(),
        JellyfinError::Http(e) if e.is_connect() || e.is_timeout() => {
            "Could not reach the server. Check the URL and your network.".into()
        }
        _ => "Authentication failed. Please try again.".into(),
    }
}
