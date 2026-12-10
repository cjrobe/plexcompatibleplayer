# Reel player build plan

The app sits on Reel's core (database, models, Plex and Jellyfin services, settings), built as a library without GTK from the fork in `reel/` on branch `ng-core-split` (Reel's `reel-ng` rewrite). The app crate is `reel/crates/reel-player/`. See [BRIEF.md](BRIEF.md).

## Rules for every slice

- **Upstream stays mergeable.** Reel's own files change only by `cfg` lines, module gates and feature flags. Anything new goes in new files. When the app needs logic that lives in Reel's GTK side, the app keeps its own copy and names the upstream code it copies, so a change there can be carried over by hand. So far: `sources.rs` copies `build_source` (`src/app/source_factory.rs`) and the URL and naming helpers (`src/components/connection.rs`); `engine.rs` copies the Plex and Jellyfin sign-in sequence from `src/components/connection.rs`.
- **Responsiveness is measured, not judged by eye,** as in SpotPlayer: frame time, the ui phase and input-to-paint latency, against the previous slice's build. Budgets get set when the first browsing view exists (slice 3); slice 1 has nothing to scroll.
- **Windows, Linux and macOS.** No Windows-only dependencies; platform code goes behind `cfg`.
- **Colors come from the theme** once the look is locked (slice 2). Slice 1's look is temporary.

## Building

C: is nearly full, so build output goes to S:

    cd reel/crates/reel-player
    CARGO_TARGET_DIR=S:/cargo-target/reel-player-app cargo build --release

The core alone, with Reel's own tests: `CARGO_TARGET_DIR=S:/cargo-target/reel-ng cargo test --lib --no-default-features` in `reel/` (719 pass as of `949c27d`).

The app keeps its own database and ids (`%APPDATA%\reel-player`, `%LOCALAPPDATA%\reel-player`), never the GTK Reel's.

## Fake mode

`reel-player --fake` starts Reel's own fake Plex server (the one its end-to-end tests use, exposed by the fork's `fake-server` feature) on a local port, with a fictional library, and saves it as the only server in a scratch folder. From there the app talks to it through Reel's real Plex client, so everything after signing in runs the same code as a real server. Nothing reaches plex.tv.

## Checking a slice

`tools/rp.py` launches the app on a hidden Windows desktop (no window on your screen, no focus taken) and drives it through the control channel (`--control <port>`, one JSON line per command). Commands: `ping`, `state`, `screenshot {path}`, `select {server, library}`, `add_server`, `choose {kind}`, `cancel`, `quit`. Screenshots are GPU readbacks, at the window's physical size. Never `choose plex` in a test: it contacts plex.tv and opens a browser.

## Live test

Signing in and playback need your Plex or Jellyfin server. You sign in yourself: Plex opens its own sign-in page in your browser; for Jellyfin you type the server address, user name and password into the app. Checked with you at the milestones marked below.

## Slices

0. **Core without GTK.** Done (`949c27d`): the `gtk` feature, `src/lib.rs`, 719 core tests passing on Windows. (An earlier split of `main`, branch `core-split`, is kept but not used.)
1. **Sign in and see your libraries.** Built: the window opens on the saved servers and loads each one's libraries with their item counts. With no server, or from Add server, it offers Plex (Plex's sign-in page opens in the browser; one server connects at once, several give a choice) and Jellyfin (address, user name, password). Checked in fake mode. **Live test pending:** you sign in to your server.
2. **Mockups.** From your notes in BRIEF.md, locked before any browsing view is built.
3. **Browse a library.** Movies and shows with their posters; responsiveness budgets set here.
4. **Details.** A movie, a show's seasons and episodes, watched state.
5. **Playback.** libmpv in the window with TopPlayer's keys and messages; progress reported to the server; resume. Live test.
6. **Intro and credits markers, next episode, the play queue.**
7. **Home:** continue watching, recently added and the server's hubs.
8. **Search and filters.**
9. **Downloads** for offline viewing, through Reel's download service.
10. **Servers:** several at once, removing one, signing in again when a token expires, Jellyfin Quick Connect.
11. **Packaging:** a Windows zip and a Linux AppImage.

## Merging upstream

    cd reel
    git fetch upstream
    git merge upstream/reel-ng
    CARGO_TARGET_DIR=S:/cargo-target/reel-ng cargo test --lib --no-default-features

Then rebuild the app, and compare the files the app copies from (listed above) for changes. The GTK build can't be checked here (there's no GTK on Windows); check it on Linux before relying on it.
