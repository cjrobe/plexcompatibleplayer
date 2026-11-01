//! The window. Slice 1: saved servers and their libraries, and adding a
//! server. The look is temporary until the mockups are locked.

use std::sync::mpsc::{self, Receiver};

use egui::{Align, Layout, RichText};
use reel::db::database::Database;
use reel::db::source_repo::SourceRepo;
use reel::models::library::LibrarySection;
use reel::models::source::Source;
use reel::services::plex::auth::PlexResource;
use reel::services::plex::fake_server::FakePlexServer;
use serde_json::{Value, json};
use tracing::warn;

use crate::control::{self, ControlReq};
use crate::engine::{Engine, Event};
use crate::sources::build_source;

enum Libraries {
    Loading,
    Loaded(Vec<LibrarySection>),
    Failed(String),
}

struct Server {
    source: Source,
    libraries: Libraries,
}

/// Adding a server. Every step that waits on the network carries the
/// attempt it belongs to, so a late answer to a cancelled attempt is dropped.
enum SignIn {
    Closed,
    Choose,
    PlexStarting,
    PlexWaiting {
        auth_url: String,
    },
    PlexPick {
        token: String,
        servers: Vec<PlexResource>,
        selected: usize,
    },
    Connecting(String),
    Jellyfin {
        url: String,
        user: String,
        password: String,
        busy: bool,
    },
}

impl SignIn {
    fn name(&self) -> &'static str {
        match self {
            SignIn::Closed => "closed",
            SignIn::Choose => "choose",
            SignIn::PlexStarting => "plex_starting",
            SignIn::PlexWaiting { .. } => "plex_waiting",
            SignIn::PlexPick { .. } => "plex_pick",
            SignIn::Connecting(_) => "connecting",
            SignIn::Jellyfin { .. } => "jellyfin",
        }
    }
}

pub struct App {
    _runtime: tokio::runtime::Runtime,
    /// Fake mode's server; it stops when this is dropped.
    _fake: Option<FakePlexServer>,
    engine: Engine,
    events: Receiver<Event>,
    db: Option<Database>,
    servers: Vec<Server>,
    signin: SignIn,
    attempt: u64,
    error: Option<String>,
    selected: Option<(usize, usize)>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        runtime: tokio::runtime::Runtime,
        fake: Option<FakePlexServer>,
        control_port: Option<u16>,
    ) -> Self {
        let (tx, events) = mpsc::channel();
        let engine = Engine::new(runtime.handle().clone(), tx, cc.egui_ctx.clone());
        if let Some(port) = control_port {
            control::start(port, engine.clone());
        }

        let db = Database::open();
        if db.is_none() {
            warn!("No database: servers won't be saved");
        }
        let mut app = Self {
            _runtime: runtime,
            _fake: None,
            engine,
            events,
            db,
            servers: Vec::new(),
            signin: SignIn::Closed,
            attempt: 0,
            error: None,
            selected: None,
        };
        if let Some(server) = &fake {
            app.save(&fake_source(server));
        }
        app._fake = fake;

        let saved = app
            .db
            .as_ref()
            .map(|db| db.with(|conn| SourceRepo::new(conn).list()))
            .transpose()
            .unwrap_or_else(|e| {
                warn!("Couldn't read the saved servers: {e}");
                None
            })
            .unwrap_or_default();
        for source in saved.into_iter().filter(|s| s.enabled) {
            app.add_server(source, false);
        }
        if app.servers.is_empty() {
            app.signin = SignIn::Choose;
        }
        app
    }

    /// Saves a server, replacing one with the same id (as Reel does).
    fn save(&mut self, source: &Source) {
        let Some(db) = &self.db else { return };
        let result = db.with(|conn| {
            let mut repo = SourceRepo::new(conn);
            let _ = repo.delete(&source.id);
            repo.insert(source)
        });
        if let Err(e) = result {
            warn!("Couldn't save {}: {e}", source.name);
            self.error = Some(format!("Couldn't save {}: {e}", source.name));
        }
    }

    fn add_server(&mut self, source: Source, is_remote: bool) {
        self.servers.retain(|s| s.source.id != source.id);
        let libraries = match build_source(&source, is_remote) {
            Some(live) => {
                self.engine.load_libraries(source.id.clone(), live);
                Libraries::Loading
            }
            None => Libraries::Loaded(Vec::new()),
        };
        self.servers.push(Server { source, libraries });
    }

    fn next_attempt(&mut self) -> u64 {
        self.attempt += 1;
        self.error = None;
        self.attempt
    }

    fn start_plex(&mut self) {
        let attempt = self.next_attempt();
        self.signin = SignIn::PlexStarting;
        self.engine.plex_sign_in(attempt);
    }

    fn cancel_sign_in(&mut self) {
        self.attempt += 1;
        self.error = None;
        self.signin = if self.servers.is_empty() {
            SignIn::Choose
        } else {
            SignIn::Closed
        };
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::PlexWaiting { attempt, auth_url } if attempt == self.attempt => {
                self.signin = SignIn::PlexWaiting { auth_url };
            }
            Event::PlexServers {
                attempt,
                token,
                servers,
            } if attempt == self.attempt => {
                if servers.len() == 1 {
                    self.signin = SignIn::Connecting(servers[0].name.clone());
                    let server = servers.into_iter().next().expect("one server");
                    self.engine.plex_connect(attempt, token, server);
                } else {
                    self.signin = SignIn::PlexPick {
                        token,
                        servers,
                        selected: 0,
                    };
                }
            }
            Event::SignedIn {
                attempt,
                source,
                is_remote,
            } if attempt == self.attempt => {
                self.save(&source);
                self.add_server(source, is_remote);
                self.signin = SignIn::Closed;
            }
            Event::SignInFailed { attempt, message } if attempt == self.attempt => {
                self.error = Some(message);
                self.signin = match std::mem::replace(&mut self.signin, SignIn::Closed) {
                    SignIn::Jellyfin {
                        url,
                        user,
                        password,
                        ..
                    } => SignIn::Jellyfin {
                        url,
                        user,
                        password,
                        busy: false,
                    },
                    _ => SignIn::Choose,
                };
            }
            Event::Libraries { source_id, result } => {
                if let Some(server) = self.servers.iter_mut().find(|s| s.source.id == source_id) {
                    server.libraries = match result {
                        Ok(list) => Libraries::Loaded(list),
                        Err(e) => Libraries::Failed(e),
                    };
                }
            }
            Event::Control(req) => self.control(req),
            // An answer to an attempt that was cancelled or replaced.
            _ => {}
        }
    }

    fn control(&mut self, req: ControlReq) {
        let op = req.cmd["op"].as_str().unwrap_or("").to_string();
        let reply = match op.as_str() {
            "ping" => json!({"ok": true}),
            "state" => self.state(),
            "add_server" => {
                self.next_attempt();
                self.signin = SignIn::Choose;
                json!({"ok": true})
            }
            "choose" => match req.cmd["kind"].as_str() {
                Some("plex") => {
                    self.start_plex();
                    json!({"ok": true})
                }
                Some("jellyfin") => {
                    self.open_jellyfin();
                    json!({"ok": true})
                }
                _ => json!({"ok": false, "error": "kind is plex or jellyfin"}),
            },
            "cancel" => {
                self.cancel_sign_in();
                json!({"ok": true})
            }
            "select" => {
                let at = |k: &str| req.cmd[k].as_u64().map(|v| v as usize);
                match (at("server"), at("library")) {
                    (Some(s), Some(l)) => {
                        self.selected = Some((s, l));
                        json!({"ok": true})
                    }
                    _ => json!({"ok": false, "error": "server and library are indexes"}),
                }
            }
            "screenshot" => match req.cmd["path"].as_str() {
                Some(path) => {
                    let (path, reply) = (path.to_string(), req.reply);
                    let done = egui::ScreenshotCallback::new(move |image| {
                        let _ = reply.send(save_png(&image, &path));
                    });
                    self.engine
                        .ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Screenshot(done));
                    return;
                }
                None => json!({"ok": false, "error": "path is required"}),
            },
            "quit" => {
                self.engine
                    .ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Close);
                json!({"ok": true})
            }
            _ => json!({"ok": false, "error": format!("unknown op {op:?}")}),
        };
        let _ = req.reply.send(reply);
    }

    fn state(&self) -> Value {
        let servers: Vec<Value> = self
            .servers
            .iter()
            .map(|s| {
                let libraries = match &s.libraries {
                    Libraries::Loading => json!("loading"),
                    Libraries::Failed(e) => json!({"error": e}),
                    Libraries::Loaded(list) => json!(
                        list.iter()
                            .map(|l| json!({
                                "title": l.title,
                                "type": l.library_type.as_str(),
                                "count": l.count,
                            }))
                            .collect::<Vec<_>>()
                    ),
                };
                json!({
                    "name": s.source.name,
                    "type": s.source.source_type.as_str(),
                    "url": s.source.config.url,
                    "libraries": libraries,
                })
            })
            .collect();
        json!({
            "ok": true,
            "signin": self.signin.name(),
            "error": self.error,
            "servers": servers,
            "selected": self.selected.map(|(s, l)| json!([s, l])),
        })
    }

    fn open_jellyfin(&mut self) {
        self.next_attempt();
        self.signin = SignIn::Jellyfin {
            url: String::new(),
            user: String::new(),
            password: String::new(),
            busy: false,
        };
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        for (si, server) in self.servers.iter().enumerate() {
            ui.label(RichText::new(&server.source.name).strong());
            match &server.libraries {
                Libraries::Loading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak("Loading libraries");
                    });
                }
                Libraries::Failed(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                Libraries::Loaded(list) if list.is_empty() => {
                    ui.weak("No libraries");
                }
                Libraries::Loaded(list) => {
                    for (li, lib) in list.iter().enumerate() {
                        let picked = self.selected == Some((si, li));
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            if ui.selectable_label(picked, &lib.title).clicked() {
                                self.selected = Some((si, li));
                            }
                            if let Some(count) = lib.count {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.weak(count.to_string());
                                });
                            }
                        });
                    }
                }
            }
            ui.add_space(10.0);
        }
        if !matches!(self.signin, SignIn::Closed) {
            return;
        }
        if ui.button("Add server").clicked() {
            self.next_attempt();
            self.signin = SignIn::Choose;
        }
    }

    fn sign_in_view(&mut self, ui: &mut egui::Ui) {
        ui.add_space(ui.available_height() * 0.18);
        ui.vertical_centered(|ui| {
            ui.set_max_width(360.0);
            ui.heading("Add a server");
            ui.add_space(16.0);
            match &mut self.signin {
                SignIn::Closed => {}
                SignIn::Choose => {
                    let wide = egui::vec2(220.0, 32.0);
                    if ui.add_sized(wide, egui::Button::new("Plex")).clicked() {
                        self.start_plex();
                    }
                    ui.add_space(6.0);
                    if ui.add_sized(wide, egui::Button::new("Jellyfin")).clicked() {
                        self.open_jellyfin();
                    }
                }
                SignIn::PlexStarting => {
                    ui.spinner();
                }
                SignIn::PlexWaiting { auth_url } => {
                    ui.label("Sign in to Plex in your browser.");
                    ui.add_space(8.0);
                    ui.spinner();
                    ui.add_space(8.0);
                    if ui.link("Open the sign-in page again").clicked()
                        && let Err(e) = open::that_detached(auth_url.as_str())
                    {
                        warn!("Couldn't open the browser: {e}");
                    }
                }
                SignIn::PlexPick {
                    token,
                    servers,
                    selected,
                } => {
                    ui.label("Choose a server");
                    ui.add_space(8.0);
                    for (i, server) in servers.iter().enumerate() {
                        ui.radio_value(selected, i, &server.name);
                    }
                    ui.add_space(8.0);
                    if ui.button("Connect").clicked() {
                        let server = servers[*selected].clone();
                        let token = token.clone();
                        let attempt = self.attempt;
                        self.signin = SignIn::Connecting(server.name.clone());
                        self.engine.plex_connect(attempt, token, server);
                    }
                }
                SignIn::Connecting(name) => {
                    ui.label(format!("Connecting to {name}"));
                    ui.add_space(8.0);
                    ui.spinner();
                }
                SignIn::Jellyfin {
                    url,
                    user,
                    password,
                    busy,
                } => {
                    let field = |ui: &mut egui::Ui, label: &str, text: &mut String, secret| {
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.label(label);
                            ui.add(
                                egui::TextEdit::singleline(text)
                                    .password(secret)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                        ui.add_space(6.0);
                    };
                    ui.add_enabled_ui(!*busy, |ui| {
                        field(ui, "Server address", url, false);
                        field(ui, "User name", user, false);
                        field(ui, "Password", password, true);
                    });
                    if crate::sources::normalize_server_url(url).starts_with("http://") {
                        ui.weak("This address isn't encrypted: your password and token travel in the clear.");
                    }
                    ui.add_space(6.0);
                    if *busy {
                        ui.spinner();
                    } else if ui
                        .add_enabled(!url.trim().is_empty(), egui::Button::new("Sign in"))
                        .clicked()
                    {
                        *busy = true;
                        self.engine.jellyfin_sign_in(
                            self.attempt,
                            url.clone(),
                            user.clone(),
                            password.clone(),
                        );
                    }
                }
            }
            if let Some(e) = &self.error {
                ui.add_space(12.0);
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            let can_cancel = !matches!(self.signin, SignIn::Choose) || !self.servers.is_empty();
            if can_cancel {
                ui.add_space(16.0);
                if ui.button("Cancel").clicked() {
                    self.cancel_sign_in();
                }
            }
        });
    }

    fn library_view(&self, ui: &mut egui::Ui) {
        let Some((si, li)) = self.selected else {
            return;
        };
        let Some(Server {
            source,
            libraries: Libraries::Loaded(list),
        }) = self.servers.get(si)
        else {
            return;
        };
        let Some(lib) = list.get(li) else { return };
        ui.add_space(8.0);
        ui.heading(&lib.title);
        ui.weak(match lib.count {
            Some(n) => format!("{} · {n} items", source.name),
            None => source.name.clone(),
        });
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            self.handle(event);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if !self.servers.is_empty() {
            egui::Panel::left("servers")
                .resizable(false)
                .exact_size(260.0)
                .show(ui, |ui| self.sidebar(ui));
        }
        egui::CentralPanel::default_margins().show(ui, |ui| {
            if matches!(self.signin, SignIn::Closed) {
                self.library_view(ui);
            } else {
                self.sign_in_view(ui);
            }
        });
    }
}

fn save_png(image: &egui::ColorImage, path: &str) -> Value {
    let [w, h] = image.size;
    let result = image::RgbaImage::from_raw(w as u32, h as u32, image.as_raw().to_vec())
        .ok_or_else(|| "screenshot size mismatch".to_string())
        .and_then(|img| img.save(path).map_err(|e| e.to_string()));
    match result {
        Ok(()) => json!({"ok": true, "path": path, "size": [w, h]}),
        Err(e) => json!({"ok": false, "error": e}),
    }
}

/// Fake mode's server, saved like a signed-in Plex server.
fn fake_source(server: &FakePlexServer) -> Source {
    use reel::models::media::SourceType;
    use reel::models::source::SourceConfig;
    Source {
        id: Source::make_id(SourceType::Plex, server.url()),
        source_type: SourceType::Plex,
        name: crate::fake::SERVER_NAME.to_string(),
        config: SourceConfig {
            url: server.url().to_string(),
            token: server.token().to_string(),
            user_id: None,
        },
        enabled: true,
        last_synced_at: None,
    }
}
