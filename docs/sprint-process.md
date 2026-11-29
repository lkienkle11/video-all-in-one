# Sprint process

**Tóm tắt (tiếng Việt):** Dự án chia đúng 4 sprint, mỗi sprint kết thúc bằng một bản phát hành mà các máy đã cài sẽ tự cập nhật (từ v0.2.0). Sprint 1 làm khung phát hành và tự cập nhật trước. File này là nơi theo dõi tiến độ; thiết kế đầy đủ nằm trong spec, các bước chi tiết của sprint 1 và 2 nằm trong plan.

Sources of truth:
- Design: `docs/superpowers/specs/2026-11-23-video-all-in-one-design.md`
- Sprints 1 and 2 plan: `docs/superpowers/plans/2026-11-23-sprint-1-2.md`
- Skill selection for this work: `docs/usp-select-skills/2026-11-23-video-all-in-one-skills.md`

Rules for every sprint:
- Work happens on a branch, never on `main`. Merge, push and tag need the user's permission.
- Each task is test-first. A sprint is done only when its done-criterion is checked by running it, not by reading code.
- Each sprint ends with a release. Before tagging, assess the release size and ask the user for the version number (see `CLAUDE.md`, Release Tag Rule).
- Status values: `todo`, `in progress`, `done`, `blocked`. Update this file when a status changes.

## The 10 requirements

Status on 2026-11-29 (branch `fix/phase-2b-3-wording-sound-uninstall`, last release v0.3.0). Evidence: the code and tests in this repository; "done" does not mean a tester has run it on every OS.

| ID | Requirement | Planned sprint | Status |
|----|-------------|----------------|--------|
| F01 | Local Video Cutting | 2 | done (typed times, "set from preview" buttons; no timeline) |
| F02 | Online Video Downloading | 3 | **not started** (yt-dlp is only looked up as a tool; no URL input, no download code) |
| F03 | Online Multi-Segment Downloading | 3 | **not started** |
| F04 | Remove Video Sections | 3 | **not started** (the segment model is shared for keep and remove; no Remove mode in the interface) |
| F05 | Project Save & Resume | 4 | **not started** |
| F06 | Smart Paste | 4 | **not started** |
| F07 | Visual Clip Selector | 3 | **not started** (placeholder only; preview, play and seek work) |
| F08 | Multi-Segment Export | 2 | done (separate or merged, Fast and Precise cut, FFprobe check) |
| S01 | Batch Processing | 2 (basic), 4 (complete) | basic done ("Process all"); complete not started |
| S02 | Persistent Job Queue | 2 | done (persist, recover, retry, cancel, limits) |

Summary: 3 done (F01, F08, S02), 1 partly done (S01), 6 not started (F02, F03, F04, F05, F06, F07).

Release history and the sprint plan: the releases v0.2.0 and v0.3.0 were **post-release fix phases** (clean install, then "usable like a normal app"), not the planned Sprint 2 and Sprint 3 deliverables. The version numbers in the headings below are the original plan and no longer match: the Sprint 3 work (online sources, remove sections, visual timeline) has not shipped, so it will get a new version number when it is released (the owner decides, per the Release Tag Rule). Work between releases, in order: v0.1.0 (Sprint 1 and 2 content), v0.2.0 (Phase 1: installs and opens on a clean machine), v0.3.0 (Phase 2: usable like a normal app), then the branch `fix/phase-2b-3-wording-sound-uninstall` (plain wording, sound diagnostics, uninstall, splash window), not yet released.

Cross-cutting from sprint 1: release pipeline, self-written auto-update, dev/production split, English and Vietnamese UI, shared modal behavior, README and GitHub About, at least 85% Rust.

---

## Sprint 1: Foundation, release and auto-update

Release: v0.1.0, then v0.1.1 to prove the update. Status: `done` (v0.1.0 published; no v0.1.1 was made, the update path was exercised by v0.2.0 and v0.3.0 releases; real-machine updates are in the tester checklist).

| # | Work | Status |
|---|------|--------|
| 1.1 | Cargo workspace; empty GPUI window builds on three OS | done |
| 1.1b | Architecture map and placement rules (`docs/architecture.md`) and `cargo xtask check-structure` (crate dependency direction, forbidden names, file and folder size, map must match the real tree) | done |
| 1.2 | Lock GPUI and GPUI Kit versions | done |
| 1.3 | Player spike: libmpv chosen for macOS, tentative (Windows and Linux packaging checked in CI); the adapter is built and tested | done (conditions open: see `docs/spikes/2026-11-player-spike.md`) |
| 1.4 | Dev and production channel split | done (release workflow builds with `--features production`) |
| 1.5 | `set-version` and tag checks (Rust `xtask`) | done |
| 1.6 | Signing key pair and GitHub Secrets | done (releases are signed; the ruleset "protect release tags" is currently disabled by the owner and must be enabled again) |
| 1.7 | Release workflow and `latest.json` | done (v0.1.0, v0.2.0 and v0.3.0 published with `latest.json`) |
| 1.8 | Updater module and per-OS install steps | done in code and CI; a real update on each OS is not yet proven (tester checklist) |
| 1.9 | Settings: version and update states, update dialog | done (connected to the updater in the production channel; refuses until a real public key is set) |
| 1.10 | Bilingual CHANGELOG and `docs/RELEASING.md` | done |
| 1.11 | CI on three OS plus the 85% Rust check | done (runs on every pull request) |
| 1.12 | Localization layer, language modal on first launch, language setting, shared modal behavior | done (manual look in a window not done) |
| 1.13 | English `README.md` | done (MIT licence file exists) |
| 1.14 | GitHub About (description, topics), with permission | done (description and nine topics set; website empty) |

Done when: v0.1.0 is installed from the published installer; tag v0.1.1 is pushed; the installed app finds it, downloads, verifies, installs and restarts. The development build never calls the update endpoint. The player spike result is written down.

## Sprint 2: Media base, durable job queue, local cutting

Release: planned v0.2.0 (the content shipped inside v0.1.0 and the later fix phases). Status: `done`; items marked "manual look not done" are covered by the tester checklist.

| # | Work | Status |
|---|------|--------|
| 2.1 | Binary resolver (configured folder, then `PATH`) with a clear missing-tool message | done |
| 2.2 | Process runner: spawn, progress, cancel including children, no orphans | done (Windows job object unproven) |
| 2.3 | SQLite: WAL, first migration, backup before migrate, refuse newer schema | done |
| 2.4 | Persistent Job Queue (S02): states, transitions, persist before run, recover after restart, retry, cancel, limits | done (kill test passes) |
| 2.5 | Source analysis with FFprobe | done |
| 2.6 | Workspace shell: toolbar, sources, preview, inspector, timeline placeholder, job queue panel | done (manual look not done) |
| 2.7 | Local Video Cutting (F01) with segment normalization | done (manual look not done) |
| 2.8 | Multi-Segment Export (F08): separate or merged, Fast and Precise cut, export verification | done |
| 2.9 | Basic Batch (S01) | done (manual look not done) |

Done when: three segments of a local video export merged into one correct file; the app is killed mid-job and reopened, and the job shows as failed with a readable reason while the queue still works; installs of v0.1.x update to v0.2.0 by themselves.

## Sprint 3: Online sources, removing sections, visual timeline

Release: planned v0.3.0, **version number open** (v0.3.0 was used by Phase 2 of the fixes). Status: `todo` (3.4 preview is done in part: libmpv playback with sound diagnostics works; the rest has not started). Detailed plan not written yet.

| # | Work | Status |
|---|------|--------|
| 3.1 | Online Video Downloading (F02): metadata, quality choice, full download with progress | todo |
| 3.2 | Online Multi-Segment Downloading (F03): partial download when supported, always a full-download fallback, no double download in one batch | todo |
| 3.3 | Remove Video Sections (F04), same segment model as keep | todo |
| 3.4 | Real video preview using the player chosen in the sprint 1 spike | done (libmpv; sound on real devices still to be confirmed by testers) |
| 3.5 | Visual Clip Selector (F07): thumbnails, playhead, zoom, seek, drag handles, Keep/Remove mode, Boundary Preview | todo |
| 3.6 | Preview for online sources (decide in the plan: low-quality proxy download or no preview until downloaded) | todo |
| 3.7 | Network errors: retry, resume where allowed, clear message for unsupported URLs | todo |

Done when: a pasted URL gives two segments chosen on the timeline and exactly those two files; a middle section of a local video is removed and the rest joined.

## Sprint 4: Projects, Smart Paste, full Batch, packaging

Release: v1.0.0. Status: `todo`. Detailed plan to be written after sprint 3.

| # | Work | Status |
|---|------|--------|
| 4.1 | Project Save & Resume (F05): sources, segments, export settings; save at any step; references files, does not copy video | todo |
| 4.2 | Smart Paste (F06): URLs with timestamps and `full`, grouped per URL, user reviews parsed jobs before running | todo |
| 4.3 | Batch Processing (S01) complete: many sources, per-source settings, Process All | todo |
| 4.4 | Bundle FFmpeg and yt-dlp in installers after a licence check; yt-dlp updatable on its own | in progress (FFmpeg, FFprobe and libmpv are bundled, with an LGPL check; yt-dlp not yet) |
| 4.5 | Cache management and output naming templates | todo |
| 4.6 | Manual full-flow test on a clean machine for each OS | todo |
| 4.7 | First-run notice about platform terms and the Gatekeeper/SmartScreen warning; user guide | in progress (README and tester checklist explain the warnings; no in-app notice yet) |

Done when: from a clean install on each OS, several URLs with timestamps are pasted, processed as a batch, the project is saved, reopened and continued.

---

## Work outside the four sprints (post-release fixes)

| Phase | Release | What | Status |
|-------|---------|------|--------|
| 1 | v0.2.0 | Installs and opens on a clean machine (bundled tools, Windows console and icon, safer updates, universal macOS disk image) | released |
| 2 | v0.3.0 | Usable like a normal app (system dialogs, file checks, toasts, failure reasons, quit behavior, minimum window) | released |
| 2b and 3 | not yet | Plain wording, sound diagnostics, uninstall from Settings, start-up window | all tasks done on the branch; waiting for push, review, version number and tester round |

Plan for the last row: `docs/superpowers/plans/2026-11-29-phase-2b-3.md`. Sound is not confirmed fixed: the cause is unknown and testers must listen on real devices.

---

## Decision log (short)

| Date | Decision |
|------|----------|
| 2026-11-23 | Stack final: Rust + GPUI + GPUI Kit; no WebView, no Tauri, no React |
| 2026-11-23 | Auto-updater written in Rust; repo is public; no code-signing certificate |
| 2026-11-23 | Release and update first (sprint 1); dev and production builds separate |
| 2026-11-23 | UI in English and Vietnamese, language modal at first launch, changeable in Settings |
| 2026-11-23 | README and GitHub About in English only |
| 2026-11-23 | At least 85% of the code is Rust; helper scripts are Rust (`cargo xtask`) |
| 2026-11-23 | Real video playback is required; a C or C++ library may be linked for the player |
| 2026-11-23 | Every modal and dialog dims the background and blocks background scroll |
| 2026-11-27 | OpenH264 accepted for precise cut; LGPL-only FFmpeg and libmpv builds |
| 2026-11-29 | Phase 2b and Phase 3 ship in one release and one tester round; splash stays at least 1 second; uninstall data deletion is off by default |
| 2026-11-29 | Sprint 3 (URL download, remove sections, timeline) has not started; its version number is decided at release time |
