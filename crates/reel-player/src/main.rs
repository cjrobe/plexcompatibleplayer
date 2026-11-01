//! Reel player: a Plex and Jellyfin player on Reel's core.
//!
//!     reel-player [--fake] [--control <port>]
//!
//! `--fake` opens on Reel's fake Plex server with a fictional library, in a
//! scratch folder. `--control` listens on 127.0.0.1 for test commands (see
//! control.rs).

mod app;
mod control;
mod engine;
mod fake;
mod sources;

use std::path::PathBuf;

use tracing_subscriber::EnvFilter;

struct Args {
    fake: bool,
    control: Option<u16>,
}

fn parse_args() -> Args {
    let mut args = Args {
        fake: false,
        control: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--fake" => args.fake = true,
            "--control" => args.control = it.next().and_then(|p| p.parse().ok()),
            other => eprintln!("reel-player: ignoring unknown argument {other}"),
        }
    }
    args
}

/// Reel's core keeps its database, ids and caches in the XDG folders (under
/// a `reel` folder). Point those at this app's own folders, so it never shares
/// a database with the GTK Reel, and at a scratch folder in fake mode.
fn set_data_dirs(fake: bool) {
    let (data, cache, config) = if fake {
        let root = std::env::temp_dir().join("reel-player-fake");
        let _ = std::fs::remove_dir_all(&root);
        (root.join("data"), root.join("cache"), root.join("config"))
    } else {
        let own = |d: Option<PathBuf>| d.unwrap_or_else(std::env::temp_dir).join("reel-player");
        (
            own(dirs::data_dir()),
            own(dirs::cache_dir()),
            own(dirs::config_dir()),
        )
    };
    // SAFETY: called first thing in main, before any other thread exists.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", data);
        std::env::set_var("XDG_CACHE_HOME", cache);
        std::env::set_var("XDG_CONFIG_HOME", config);
    }
}

fn main() -> eframe::Result {
    let args = parse_args();
    set_data_dirs(args.fake);

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_env("REEL_PLAYER_LOG").unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed to start the async runtime");
    let fake = args.fake.then(|| runtime.block_on(fake::start()));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reel player")
            .with_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    let control = args.control;
    eframe::run_native(
        "Reel player",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, runtime, fake, control)))),
    )
}
