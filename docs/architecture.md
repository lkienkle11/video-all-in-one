# Architecture and placement

The workspace separates product policy from its implementations:

- `crates/core` owns domain types, services and ports, without GPUI.
- `crates/media` implements media operations, process execution and the player adapter.
- `crates/storage` implements persistence with SQLite.
- `crates/platform` implements platform paths, binary resolution and updates.
- `apps/desktop` contains GPUI views and connects them to the core.
- `xtask` contains Rust-based project and release tooling.

`vaio-core` must not depend on another workspace crate, a `gpui*` crate,
`rusqlite`, `reqwest`, or a process-spawning crate. Media, storage and
platform may depend on `vaio-core` but no other workspace crate. Desktop may
depend on any workspace crate; xtask may depend on core and platform only.

Place code by responsibility and feature, with one responsibility per file:

- A domain type such as a video segment belongs in core's domain module.
- A port such as a player interface belongs in core's ports module.
- An adapter such as an FFmpeg runner belongs in the media crate.
- A UI view such as the export screen belongs in the desktop app.
- A UI component such as a segment selector belongs alongside its desktop feature.
- A database migration belongs in the storage crate's migration module.
- A test belongs beside the behavior it verifies or in its crate's tests directory.
- A project script belongs in xtask as a Rust command.

`apps/desktop/assets/icons` holds desktop UI icon art.
`apps/desktop/assets/icons/phosphor` holds the vendored Phosphor family and its license.
Its `regular` directory holds default glyphs, `fill` holds active-state glyphs,
`bold` holds small-size variants, and `duotone` holds emphasis variants.

Do not create source directories or Rust files named `utils`, `helpers`,
`common`, `misc`, `shared`, `manager`, or `stuff`. Keep source files at most
400 lines and directories at most 12 Rust source files.

How to add a directory: create it, run `cargo xtask structure-map --write`,
replace `TODO` with one sentence, commit the map with the code.

<!-- structure-map:start -->
apps/desktop | Presents the desktop interface and connects it to application services.
apps/desktop/src/commands | Holds application commands, such as queuing an export job, that the UI runs on a blocking worker.
apps/desktop/src/thumbnails | Requests, caches and cancels background preview frame extractions under the app data cache directory.
apps/desktop/src/ui | Presents the workspace, language selection, Settings and error or update dialogs through the shared modal policy.
apps/desktop/src/ui/theme | Defines the Lagoon light and dark themes, applies the theme preference and holds the colour roles the component theme lacks.
apps/desktop/src/ui/toast | Draws the app-owned toasts with a countdown and close button above every dialog, runs their one timer, and shows the activity log.
apps/desktop/src/ui/workspace | Composes resizable local-source, preview, details, timeline and job queue panels, with asynchronous analysis and playback.
apps/desktop/src/ui/workspace/details | Holds the video details button and dialog, the export panel’s output fields and the keyframe probe behind its re-encode note.
apps/desktop/src/ui/workspace/preview | Runs the preview player on a blocking worker and draws its play, mute and seek controls.
apps/desktop/src/ui/workspace/preview/tests | Holds the moved preview playback tests.
apps/desktop/src/ui/workspace/preview/worker | Holds the moved preview worker tests and command tests.
apps/desktop/src/ui/workspace/segments | Renders and edits the selected source's segment list from the core `SourceTimes` draft model.
apps/desktop/src/ui/workspace/sources | Lists the local videos as cards, each with a remove button, and runs the dialog that removes one from the list and its draft; the file on disk stays.
apps/desktop/src/ui/workspace/timeline | Draws the time ruler, segment track and draggable, keyboard-accessible playhead for the selected source.
apps/desktop/src/window_raise | Brings the running app in front of the other apps when a later copy asks it to show itself.
crates/core | Defines domain policy, services and ports independently of adapters.
crates/core/src/domain | Holds the core domain types: media timestamps, job identity, job kinds, job states and the job transition rules.
crates/core/src/domain/job | Holds the moved job domain tests.
crates/core/src/draft | Holds the segments being edited for a source: the non-overlapping segment list and the typed time text not yet accepted into it.
crates/core/src/feedback | Holds the toast queue rules, auto-dismiss durations, eviction policy and 50-entry activity log.
crates/core/src/i18n | Holds the languages, UI text keys and English and Vietnamese string tables.
crates/core/src/ports | Declares adapter contracts for updates, artifact verification, job storage, export execution, scheduler events and video playback.
crates/core/src/services | Plans media exports and schedules durable jobs with separate capacity limits, cancellation, retry and restart recovery.
crates/core/src/services/subtitle_cues | Clips subtitle cues to the kept segments and shifts them onto the output timeline.
crates/core/src/services/media_planner | Holds the export planner's output naming and its exact-length tests.
crates/core/src/services/subtitle_pgs | Clips PGS bitmap subtitle streams to the kept segments and shifts them onto the output timeline.
crates/core/src/update | Parses and validates the update manifest and decides whether a newer version is offered, without I/O.
crates/media | Implements media processing and playback integrations.
crates/media/src/ffmpeg | Derives planned durations, adds the clipped subtitles and owns exclusive output publication and rollback for export execution.
crates/media/src/frames | Extracts single PNG preview frames with FFmpeg via the shared process runner, with atomic replacement and cancellation.
crates/media/src/player | Implements the VideoPlayer port with libmpv: a software render bridge, its render thread, stream metadata and the player type.
crates/media/src/process_runner | Owns native process-tree cleanup and bounded, secret-redacted subprocess output decoding.
crates/platform | Provides operating system integration and external tool resolution.
crates/platform/src/uninstall | Guards the folder an uninstall may delete as the app's data, and finishes an uninstall after the app has exited.
crates/platform/src/update | Fetches updates over HTTPS, stages and verifies artifacts, and installs or reveals them with per-OS commands and macOS bundle rollback.
crates/platform/src/update/steps | Holds the tested install building blocks: private verified file copies, the root-side Linux package step, macOS bundle path rules and update crash recovery.
crates/storage | Implements persistent storage for application data.
xtask | Provides workspace maintenance and release commands.
xtask/src/check_structure | Checks workspace dependencies, source placement, and the architecture map.
xtask/src/icons | Renders the app icon SVGs with resvg and writes the PNG, ICO and ICNS files, or checks that the committed ones are current.
xtask/src/libmpv | Builds our own LGPL libmpv and FFmpeg from pinned, hash-checked source archives on macOS and Ubuntu, checks the result, and packs it for CI and the packagers.
xtask/src/package | Builds the per-OS installer and update artifact: the macOS app bundle with its libraries, the Windows NSIS script and the Ubuntu .deb tree with its bundled libmpv.
xtask/src/release | Release commands: versioning, update signing keys and signatures, and the update manifest.
<!-- structure-map:end -->
