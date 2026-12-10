# Reel player brief

A desktop player for Plex and Jellyfin libraries, in the same family as TopPlayer and SpotPlayer. It gets its sign-in, server connections, library access, watch state, transcoding and downloads from [Reel](https://github.com/arsfeld/reel) (GPL-3.0) and replaces Reel's GTK interface with its own.

"Reel player" is a working name. The folder and crate will be renamed once the app has a name.

## Decided

- **Base:** Reel's `reel-ng` branch, its 2026 rewrite (about 220 commits from March to June 2026, against release fixes only on `main`). The fork is in `reel/`, branch `ng-core-split`, cut from `9cd4fc6`. The rewrite isn't released yet; if upstream moves it to `main`, the fork follows.
- **The split:** Reel's GTK interface, GStreamer player and MPRIS are switched off with `--no-default-features`, and Reel's core builds as a library without them. The fork's changes stay small so Reel's fixes can still be merged in.
- **Interface:** egui, as in SpotPlayer, in `reel/crates/reel-player/`.
- **Playback:** libmpv inside the app, loading TopPlayer's `input.conf` and `potplayer.lua`, so keys and on-screen messages work as they do in TopPlayer.
- **Platforms:** built on Windows here; it must stay buildable on Linux and macOS.
- **License:** GPL-3.0, inherited from Reel. Fine while private; anyone given a build is owed its source.

## Open: the look

Your design notes go here, as with SpotPlayer: references, what to keep visible, what you dislike. Mockups get made from them and locked before any browsing view is built (slice 2). Slice 1 has a plain, temporary look; it only proves sign-in and library loading work.
