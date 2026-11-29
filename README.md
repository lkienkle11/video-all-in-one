# Video All-in-One

Rust-native desktop app to download, cut, remove sections from, merge and export videos. Built with GPUI, FFmpeg and yt-dlp.

## Status

Early releases. The latest release is v0.3.0 (see the [Releases page](https://github.com/lkienkle11/video-all-in-one/releases) and `CHANGELOG.md`). Local cutting and export work; downloading from a URL does not exist yet.

| Requirement | Works today? |
|---|---|
| F01 Cut segments from a local video | Yes. Type the start and end, or set them from the preview position. |
| F08 Export segments separately or merged | Yes. Fast cut and precise cut, verified with FFprobe. |
| S02 Persistent job queue | Yes. Progress, cancel and retry; the list survives restarts. |
| S01 Process many videos at once | Basic ("Process all"). Per-video settings come later. |
| F02 Download a whole video from a URL | Not yet (planned, Sprint 3). |
| F03 Download only chosen segments of an online video | Not yet (planned, Sprint 3). |
| F04 Remove sections and join the rest | Not yet. The segment model supports it; there is no Remove mode in the interface (Sprint 3). |
| F07 Pick segments on a visual timeline | Not yet. The timeline is a placeholder; preview, play and seek work (Sprint 3). |
| F05 Save a project and continue later | Not yet (Sprint 4). |
| F06 Paste URLs with timestamps | Not yet (Sprint 4). |

Also working: the app updates itself from GitHub Releases, the interface is in English and Vietnamese (chosen at first launch, changeable in Settings), and a real video preview plays through libmpv. The sprint tracker is `docs/sprint-process.md`.

## Supported platforms

- Windows 10 and later.
- A recent macOS. The packaged app carries its own libraries, so the minimum version is the one of the release's build machine and is stated in each release's notes.
- Ubuntu 22.04 and later (the package carries its own libmpv).

Releases are built and tested in CI for macOS (Apple silicon and Intel), Windows and Ubuntu. Hands-on checks by the developer have been done on macOS only; the tester checklist for the other systems is in `docs/testing/clean-machine-checklist.md`.

## Install

Download the installer for your system from the [GitHub Releases page](https://github.com/lkienkle11/video-all-in-one/releases): a universal `.dmg` for macOS, an `.exe` for Windows, a `.deb` for Ubuntu. Testers can use the pre-release named `dev-vX.Y.Z` (development build), which has its own settings and data and does not update itself.

The project does not use paid code-signing certificates, so the first run of an unsigned build shows a Gatekeeper warning on macOS or a SmartScreen warning on Windows.

## Updates

The updater is written in Rust. It checks a signed manifest (`latest.json`) on GitHub Releases and verifies the signature before installing anything. Development builds never contact the update endpoint. You can also uninstall from Settings (see `docs/uninstall.md`).

## Build from source

You need:

- The stable Rust toolchain.
- FFmpeg and FFprobe on the `PATH` (release packages bundle them). yt-dlp is not used yet.
- On macOS, the Xcode command line tools with the Metal toolchain (GPUI needs it).

Commands that exist today:

```sh
cargo build --workspace
cargo run -p vaio-desktop
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask lang-share --min 85
cargo xtask check-structure
```

Production builds use:

```sh
cargo build --release -p vaio-desktop --features production
```

Do not use `--workspace --features production`.

## Project layout

The crate map is in `docs/architecture.md`.

| Path | Purpose |
|------|---------|
| `apps/desktop` | GPUI views; connects the interface to the core. |
| `crates/core` | Domain types, services and ports, without GPUI. |
| `crates/media` | Media processing and playback integrations. |
| `crates/storage` | Persistent storage with SQLite. |
| `crates/platform` | Operating system integration and external tool resolution. |
| `xtask` | Workspace maintenance and release commands (Rust). |

## Contributing

- At least 85 percent of the code is Rust. This is checked by `cargo xtask lang-share`.
- Crate dependency direction and project structure are checked by `cargo xtask check-structure`.
- Commits follow Conventional Commits: `type(scope): description`.
- Documents are in `docs/`. The design spec and plans are under `docs/superpowers/`. The sprint tracker is `docs/sprint-process.md`.

## License

Licensed under the MIT License. See the [LICENSE](LICENSE) file.

### Third-party components

Release packages bundle libmpv (the player) and FFmpeg libraries. Only LGPL builds of them are acceptable: the packaging command refuses to build a package that contains a GPL or non-free FFmpeg or libmpv (see `docs/RELEASING.md`). They remain under their own licenses, and their source code is available from their upstream projects. The macOS and Ubuntu packages carry our own LGPL build of them, made from pinned source archives; the licence texts and the source URLs are in the app bundle (`Contents/Resources/third-party`) or in `/usr/share/doc/video-all-in-one/third-party/` (see "Our own libmpv" in `docs/RELEASING.md`).

## Responsible use

This app is a tool. You are responsible for using it only on videos you own or are allowed to process, and for following the terms of the sites you download from.
