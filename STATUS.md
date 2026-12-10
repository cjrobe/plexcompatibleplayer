# Status: paused experiment (December 2026)

This is a fork of [arsfeld/reel](https://github.com/arsfeld/reel) used for one evening
(2026-10-31) to try a different desktop interface for Plex and Jellyfin. It is not under
active development.

## Upstream has stopped

Reel was archived on 2026-11-07. Its author points to **[Mydia Player](https://mydia.dev/player)**
([getmydia/mydia](https://github.com/getmydia/mydia)) as the successor: one player for Plex,
Jellyfin and Mydia Server on Linux, macOS, Windows, Android, iOS and the web. Check it before
restarting anything here. The `reel-ng` rewrite this fork is based on has had no commits since
2026-06-01.

## What is here

- **Branch `ng-core-split`** (default), from upstream `reel-ng` at `9cd4fc6`, three commits ahead:
  - Reel's core builds as a library without GTK, GStreamer or MPRIS (`--no-default-features`).
    The `gtk` feature, on by default, owns the original interface.
  - Reel's fake Plex server is exposed behind a `fake-server` feature, for testing a client
    without a real server.
  - `crates/reel-player`: an egui app that signs in and lists libraries (slice 1 only, checked
    against the fake server, never against a real one).
- **Branch `core-split`**: an earlier attempt at the same split on upstream `main`. Unused.
- **`reel-player-notes/`**: the brief, the slice plan, the test driver (`tools/rp.py`) and screenshots.

## What may still be useful

- **The tests.** With the split, 719 of Reel's core tests run without GTK:
  `cargo test --lib --no-default-features` (set `CARGO_TARGET_DIR` if you like).
  They cover Plex/Jellyfin API handling, the database layer, sync and settings.
- **The fake Plex server**, for driving a client in tests without plex.tv.
- **The sign-in sequence** in `crates/reel-player/src/engine.rs`, copied from Reel's GTK side.

License: GPL-3.0, inherited from Reel.
