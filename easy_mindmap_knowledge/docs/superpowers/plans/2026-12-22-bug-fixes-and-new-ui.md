# Bug Fixes and New UI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Fix wrong cut length, multiple app instances and the missing "remove video" action, keep embedded subtitles, and ship the v3 UI.

**Architecture:** Cut rules stay in `vaio-core` (pure, unit tested); FFmpeg work, subtitle muxing and frame extraction in `vaio-media`; the instance lock in `vaio-platform`; GPUI views in `apps/desktop`, split by screen region.

**Tech Stack:** Rust stable, GPUI Kit, FFmpeg/FFprobe, std `File::try_lock` + loopback TCP, `windows-sys` (Windows only).

**Spec:** `easy_mindmap_knowledge/docs/superpowers/specs/2026-12-22-bug-fixes-and-new-ui-design.md` (mockup in `../specs/2026-12-22-mockup/app-v3.html`)

## Global Constraints

- macOS 13+, Windows 10+, Ubuntu 22.04+. No WebView. Minimum window stays 960×600.
- Layouts: ≥1100 px and 960–1099 px only. `mobile.css` is not implemented.
- Lagoon palette from `ui/theme/lagoon.rs`; no raw colours at call sites.
- Every visible string has `vi` and `en` entries (`crates/core/src/i18n/`: `mod.rs`, `en.rs`, `vi.rs`, `all.rs`, `index_table.rs`).
- Time unit follows the Seconds / Milliseconds setting.
- Gates before every commit: `rtk cargo fmt --check`, `rtk cargo clippy --locked --workspace --all-targets -- -D warnings`, `rtk cargo test --locked --workspace`, `rtk cargo xtask check-structure`. Before the last commit also `rtk cargo xtask lang-share --min 85` and `rtk cargo xtask icons --check`.
- Commits: `type(scope): description` with body sections Scope / What did / Reviewed / Tested. No AI attribution or co-author trailer.
- Never overwrite the user's source file. Write to temporary files, verify, then rename.
- No push, merge or tag without the owner's permission.

## Review Focus

1. Subtitle cue that spans two kept segments in a merged export: it appears once per segment, clipped, never overlapping. (Task 3)
2. Export name that equals the source name (source `clip-01.mp4`, stem `clip`): gets `clip-01 (2).mp4`, no error, source untouched. (Task 2)
3. Source with subtitles that are not UTF-8 or cannot be extracted: the export fails with a readable message, never silently drops them. (Task 4)
4. Removing a video while its frames or keyframes are still being read, or while it plays: no crash, no late result recreating its card. (Task 9)
5. Second launch while the first is quitting for an update restart, or after a crash left the instance file behind: the new one starts normally. (Task 6)

## Files

| File | Responsibility |
|---|---|
| `crates/core/src/services/media_planner.rs`, `domain/export.rs` | re-encode rule, output extension, name conflicts |
| `crates/core/src/services/subtitle_cues.rs` (new) | parse, clip and write SRT / ASS cues |
| `crates/media/src/subtitles.rs` (new) | list, extract and mux subtitle streams |
| `crates/media/src/frames.rs` (new) | one still frame to PNG |
| `crates/platform/src/single_instance.rs` (new) | lock, show request |
| `apps/desktop/src/window_raise.rs` (new) | bring the window forward |
| `apps/desktop/src/thumbnails.rs` (new) | frame cache and requests |
| `apps/desktop/src/ui/workspace/sources/` (new: `mod.rs`, `card.rs`, `remove_dialog.rs`; replaces `source_list.rs`) | video list and removal |

---

### Task 0: Branch

- [ ] **Step 1:** With the owner's permission, create worktree branch `fix/cut-instance-remove-ui` from `main` (superpowers:using-git-worktrees).
- [ ] **Step 2:** Bring the installed skills, spec, plan and skill selection file into it. Commit skills as `chore(skills): install four UI design skills`, documents as `docs(spec): bug fixes and new UI`.
- [ ] **Step 3:** Run all gates on the untouched branch; record any failure that exists before the work. If `lang-share` drops below 85 because of the mockup, mark the mockup folder `linguist-documentation` in `.gitattributes`.

### Task 1: Spike — subtitle cut and mux (throwaway, stop condition)

No product code. Work in the scratch folder.

- [ ] **Step 1:** Build sources `.mp4` (mov_text), `.mov`, `.mkv` (srt, ass with an attached font), keyframes every 5 s, cues B 8–13, C 15–18, D 28–34.
- [ ] **Step 2:** For each: cut 10–30 video only (copy and re-encode), extract each subtitle stream, hand-edit the cues to B 0–3, C 5–8, D 18–20, mux with `-map 0 -map 1 -c copy`.
- [ ] **Step 3:** Expected per output: duration 20 ±0.1 s, cues at those times ±0.1 s, ASS style kept in `.mkv`. Repeat with a bitmap (PGS or dvd_subtitle) stream in `.mkv`, trimming it with `-ss/-to -c:s copy`.
- [ ] **Step 4:** Record commands and results in the plan ledger. **If any case fails, stop and ask the owner** (spec requirement).

### Decisions after Task 1 (owner: cuts must be exact; the app picks copy or re-encode for speed)

- Every output matches the requested length within one frame (±0.1 s at most), for separate and merged.
- Stream copy is tried only for a separate mp4/mov segment that starts on a keyframe. The result is verified; if it is off by more than one frame, that segment is re-encoded. mkv and every merged export re-encode.
- Merged subtitle offsets use the measured duration of each earlier segment, not the requested one.
- Bitmap subtitles in mkv: PGS is kept by clipping the `.sup` stream (`ffmpeg -ss/-to -c:s copy` shifts it by 2 s; do not use it). DVD subtitles are dropped with a note to the user.
- Spike recipe and measurements: subtitles are cut without the video (`-map -0:s`), extracted whole, clipped by the app, muxed back with language and title set per stream (mp4/mov report the title as `tags.name`). A clipped PGS stream must start with an empty display set at t=0.

### Task 2: Exact length for every container

**Files:** Modify `crates/core/src/services/media_planner.rs` (`reencode_flags`, `free_name`, `segment_args`), `crates/core/src/domain/export.rs` (`OutputFormat::extension`), `crates/media/src/ffmpeg/runner_payload.rs`, `runner_planning.rs`, `apps/desktop/src/commands/reexport.rs`. Tests in the matching `media_planner_*_tests.rs`, `crates/media/tests/export_runner.rs`.

**Interfaces — Produces:** `ExportJobPayload.force_reencode: bool` (`#[serde(default)]`); `Reexport::Precise` renamed `Reexport::Reencode`, which sets `force_reencode = true` and leaves `format` alone.

- [ ] **Step 1: Failing tests**

```rust
#[test]
fn separate_mp4_reencodes_segments_off_a_keyframe() {
    let flags = reencode_flags(Path::new("/v/a.mp4"), ExportMode::Separate, &[false, true]);
    assert_eq!(flags, vec![true, false]);
}
#[test]
fn source_format_keeps_mp4_mov_mkv_when_reencoding() {
    for ext in ["mp4", "mov", "mkv"] {
        let src = PathBuf::from(format!("/v/a.{ext}"));
        assert_eq!(OutputFormat::Source.extension(&src, CutMode::Fast, true), ext);
    }
    assert_eq!(OutputFormat::Source.extension(Path::new("/v/a.webm"), CutMode::Fast, true), "mp4");
}
```

Also: `output_named_like_the_source_takes_a_number` (Review Focus 2) asserts the planned output is `clip-01 (2).mp4`; `faststart` present only for mp4/mov outputs; old payload JSON without `force_reencode` decodes to `false`. Runner test `cut_10_to_30_is_20_seconds`: keyframes every 5 s, mp4 and mov, separate and merged; asserts duration 20000 ±100 ms and no video packet with pts < −0.1.

- [ ] **Step 2:** `rtk cargo test -p vaio-core media_planner` and `rtk cargo test -p vaio-media cut_10_to_30` — FAIL.
- [ ] **Step 3:** Remove the mp4/mov exception; `force_reencode` fills every flag with `true`; `flip_conflicting_copy_to_reencode` stays for merged only.
- [ ] **Step 4:** Both commands PASS; update old tests that asserted the previous behaviour, naming each in the commit body.
- [ ] **Step 5:** Commit `fix(export): cut every container to the exact length`.

### Task 3: Subtitle cue clipping

**Files:** Create `crates/core/src/services/subtitle_cues.rs`; modify `services/mod.rs`.

**Interfaces — Produces:**
```rust
pub enum CueFormat { Srt, Ass }
/// Cues of `text` that overlap `segments`, clipped and shifted so the output starts at 0
/// and each segment follows the previous one.
pub fn clip_cues(text: &str, format: CueFormat, segments: &[Segment]) -> Result<String, CueError>;
```

- [ ] **Step 1: Failing tests** `clips_and_shifts_srt` (B 8–13, C 15–18, D 28–34, segment 10–30 → 0–3, 5–8, 18–20), `keeps_ass_header_and_styles` (only `Start`/`End` of `Dialogue:` lines change; commas in the text survive), `cue_spanning_two_segments_appears_in_each` (cue 5–25, segments 0–10 and 20–30 → 5–10 and 10–15), `no_cue_in_range_gives_empty_output`, `broken_timestamp_is_an_error`.
- [ ] **Step 2:** `rtk cargo test -p vaio-core subtitle_cues` — FAIL. **Step 3:** implement. **Step 4:** PASS.
- [ ] **Step 5:** Commit `feat(export): clip subtitle cues to kept segments`.

### Task 3b: PGS subtitle clipping

**Files:** Create `crates/core/src/services/subtitle_pgs.rs`; modify `services/mod.rs`.

**Interfaces — Produces:** `pub fn clip_pgs(data: &[u8], segments: &[Segment]) -> Result<Vec<u8>, CueError>` with the same clipping and offset rules as `clip_cues`; output starts with an empty display set at t=0.

- [ ] Failing tests on byte fixtures built in the test: `clips_and_shifts_pgs` (B 8–13, C 15–18, D 28–34, segment 10–30 → 0–3, 5–8, 18–20), `starts_with_an_empty_display_set`, `truncated_segment_is_an_error`. Implement, pass, commit `feat(export): clip PGS subtitles to kept segments`.

### Task 4: Keep subtitles in exports

**Files:** Create `crates/media/src/subtitles.rs`; modify `crates/core/src/domain/media.rs`, `crates/media/src/ffprobe.rs`, `export_runner.rs`, `ffmpeg/runner_planning.rs`, `media_planner.rs`.

**Interfaces — Consumes:** `clip_cues`. **Produces:** `MediaInfo.subtitles: Vec<SubtitleStream { codec: String, language: Option<String>, title: Option<String> }>` with `SubtitleStream::is_text() -> bool`; `pub async fn add_subtitles(video: &Path, source: &Path, info: &MediaInfo, segments: &[Segment], tools: &FfmpegPaths, cancel: CancellationToken) -> Result<(), SubtitleError>` (replaces `video` through a temporary file).

- [ ] **Step 1: Failing tests** `ffprobe_lists_subtitle_streams`; planner test `segment_steps_leave_subtitles_out` (`-map -0:s` on copy steps, `-map 0:t?` for mkv re-encode); runner tests `subtitles_follow_the_cut_{mp4,mov,mkv}` with the Task 1 cue table, copy and re-encode, separate and merged, asserting cue times ±0.1 s, duration 20 ±0.1 s, language and title kept; `unreadable_subtitle_fails_the_job` (Review Focus 3).
- [ ] **Step 2:** FAIL. **Step 3:** Text streams go through `clip_cues` (ASS stays ASS in mkv, `mov_text` in mp4/mov); bitmap streams in mkv use the Task 1 command; bitmap into mp4/mov is skipped (announced in Task 5). Call after each separate output and after the merged concat; WAV skips it. **Step 4:** PASS.
- [ ] **Step 5:** Commit `fix(export): keep embedded subtitles aligned with the cut`.

### Task 5: Remove the Fast / Precise choice

**Files:** Modify `ui/workspace/export_panel.rs`, `export_panel_view.rs`, `details/export_panel_keyframes.rs`, `job_queue_panel.rs`, `job_queue_state.rs`, `commands/export.rs`, `drafts.rs`, the segment row hint in `segments/row.rs`, i18n. Tests: `apps/desktop/tests/cutting.rs`, `export_panel_reencode_tests.rs`.

**Interfaces — Produces:** `ExportOptions` without a user-set `cut` (always `CutMode::Fast`; `OutputFormat::Mp4` still maps to `Precise` via `sync_format`). Text keys `ExportNoteBecomesMp4`, `ExportNoteImageSubtitlesDropped`; `ExportFailureRetryPrecise` reads "Export again" / "Xuất lại"; remove `ExportCutFast`, `ExportCutPrecise`, both hints and `SegmentSetFromPreviewHint`.

- [ ] **Step 1: Failing tests** `export_panel_has_no_cut_mode` (ids of the two radios absent), `webm_source_shows_mp4_note`, `image_subtitles_into_mp4_show_a_note`, `retry_button_says_export_again`.
- [ ] **Step 2:** FAIL. **Step 3:** implement. **Step 4:** PASS. **Step 5:** Commit `feat(export): let the app choose how to cut`.

### Task 6: One instance

**Files:** Create `crates/platform/src/single_instance.rs`; modify `crates/platform/src/lib.rs`, `Cargo.toml` (`Win32_UI_WindowsAndMessaging`), `apps/desktop/src/main.rs`.

**Interfaces — Produces:**
```rust
pub enum Claim { Primary(Instance), Secondary }
/// Locks `<dir>/instance.lock`. When another process holds it, asks that process to show
/// itself and returns `Secondary`.
pub fn claim(dir: &Path) -> std::io::Result<Claim>;
impl Instance { pub fn listen(self, on_show: impl Fn(Option<String>) + Send + 'static) -> std::io::Result<Guard>; }
```
The listener writes port and a random token to `<dir>/instance.json` (owner-only on Unix); requests without the token are ignored. A secondary that gets no answer retries the lock for 5 s. On Windows it calls `AllowSetForegroundWindow` with the primary's PID before asking. On Linux the request carries the caller's `XDG_ACTIVATION_TOKEN`, which `on_show` receives.

- [ ] **Step 1: Failing tests** `second_claim_is_secondary_and_the_first_is_asked_to_show`; `child_process_is_secondary` (the test binary re-runs itself with `VAIO_INSTANCE_TEST_DIR`); `stale_instance_file_without_a_lock_gives_primary`; `lock_released_while_waiting_gives_primary` (Review Focus 5); `request_with_wrong_token_is_ignored`; `two_directories_are_independent`.
- [ ] **Step 2:** `rtk cargo test -p vaio-platform single_instance` — FAIL. **Step 3:** implement; in `main` claim after `handle_apply_update` / `handle_finish_uninstall` and before the runtime, using `data_dir(channel, &base)`; `Secondary` exits 0. A claim error is printed and the app starts anyway. **Step 4:** PASS.
- [ ] **Step 5:** Commit `fix(app): run a single instance`.

### Task 7: Bring the window forward

**Files:** Create `apps/desktop/src/window_raise.rs`; modify `main.rs`.

**Interfaces — Consumes:** `Instance::listen`. **Produces:** `pub fn raise(activation_token: Option<String>, cx: &mut App)` — reopen the main window if none (macOS), else restore if minimised, activate the app and focus the front window (splash and startup error included).

- [ ] **Step 1: Failing test** `raise_with_no_window_opens_the_main_window` and `raise_with_a_window_does_not_open_another`.
- [ ] **Step 2:** FAIL. **Step 3:** Read the locked GPUI source for `activate_window` / minimise-restore per platform before writing; add the Win32 `ShowWindow(SW_RESTORE)` call if GPUI does not restore. Use the activation token on Linux if GPUI allows it; on Wayland a notification instead of a raise is an accepted limit and must be reported. **Step 4:** PASS.
- [ ] **Step 5:** Manual on macOS: minimised, hidden and closed window, then `open -n` and running the binary; one process, window in front. Record results.
- [ ] **Step 6:** Commit `fix(app): raise the running window on a second launch`.

### Task 8: Frames

**Files:** Create `crates/media/src/frames.rs`, `apps/desktop/src/thumbnails.rs`.

**Interfaces — Produces:** `pub async fn extract_frame(source: &Path, at: TimeMs, width: u32, out: &Path, tools: &FfmpegPaths, cancel: CancellationToken) -> Result<(), FrameError>`; entity `Thumbnails` with `request(&mut self, source: &Path, at: TimeMs, width: u32, cx) -> Option<Arc<Path>>` and `forget(&mut self, source: &Path)`. Cache in `<data_dir>/cache/frames/`, key = path, modified time, size, time, width.

- [ ] **Step 1: Failing tests** `extracts_a_png_of_the_requested_width`, `audio_only_source_has_no_frame`, `same_request_is_extracted_once`, `changed_file_gets_a_new_key`, `forget_drops_pending_results`.
- [ ] **Step 2–4:** FAIL, implement (at most 2 FFmpeg processes at once), PASS.
- [ ] **Step 5:** Commit `feat(media): extract preview frames`.

### Task 9: Remove a video

**Files:** Create `ui/workspace/sources/{mod,card,remove_dialog}.rs`; delete `source_list.rs`; modify `state.rs`, `ui/workspace/mod.rs`, `ui/modal.rs`, i18n. Test: `apps/desktop/tests/workspace/`.

**Interfaces — Consumes:** `Thumbnails`. **Produces:** `AppState::remove_source(&mut self, path: &Path, cx) -> Option<PathBuf>` (the next selection); element ids `source-remove:<path>`, `remove-keep`, `remove-confirm`.

- [ ] **Step 1: Failing tests** `remove_drops_source_and_draft_and_selects_next`, `removing_the_last_shows_the_empty_state`, `keep_and_escape_change_nothing`, `dialog_lists_cuts_and_hides_the_row_without_cuts`, `running_export_is_mentioned_and_keeps_running`, `removing_the_playing_video_stops_the_preview`, `late_probe_does_not_bring_the_card_back` (Review Focus 4).
- [ ] **Step 2:** FAIL. **Step 3:** Dialog B as in the mockup (frame left, facts right, "Giữ lại" focused, "Gỡ video" danger); add a body-only layout option to `modal.rs` if needed; toast through `ToastCenter`; focus returns to the X or goes to the next card. **Step 4:** PASS.
- [ ] **Step 5:** Commit `feat(workspace): remove a video from the list`.

### Task 10: Shell and video cards

**Files:** Modify `ui/workspace/{mod,toolbar,layout}.rs`, `sources/{mod,card}.rs`.

**Interfaces — Produces:** `Layout.source_strip: bool` (`width_rem < 68.75`), replacing `source_rail`.

- [ ] **Step 1: Failing tests** `layout_uses_a_strip_below_1100px` (`layout_for(60.0, 40.0).source_strip`, not at `70.0`); `card_shows_name_duration_cuts_and_remove_at_960x600`; `strip_scrolls_sideways_with_ten_videos`.
- [ ] **Step 2–4:** FAIL, implement per mockup (app name in the top bar; cards with frame, duration badge, two-line name, cut count), PASS.
- [ ] **Step 5:** Commit `feat(ui): new top bar and video cards`.

### Task 11: Preview controls and filmstrip timeline

**Files:** Modify `ui/workspace/preview/mod.rs`, `timeline/{view,mod,geometry}.rs`; add `timeline/filmstrip.rs`; icons `skip-back`, `skip-forward` added through `cargo xtask icons`.

- [ ] **Step 1: Failing tests** `skip_moves_five_seconds_and_clamps` (at 2 s back → 0; at end−2 s forward → end); `filmstrip_asks_for_frames_that_fit_the_width`; `kept_total_is_shown` ("00:00:20" for 10–30); existing drag, delete and zoom tests still pass.
- [ ] **Step 2–4:** FAIL, implement, PASS. **Step 5:** Commit `feat(ui): filmstrip timeline and skip buttons`.

### Task 12: Inspector, export panel, queue, dialogs, empty state

**Files:** Modify `segments/row.rs`, `export_panel_view.rs`, `details/`, `job_queue_panel.rs`, `ui/{settings,quit_dialog,uninstall,update_dialog,missing_tools}.rs`, i18n.

One commit per screen, each `style(ui): …`, content and behaviour unchanged.

- [ ] **Step 1: Failing tests** `segment_row_shows_its_length` ("20 giây"); `set_start_and_end_buttons_have_distinct_labels` ("Lấy đầu từ bản xem", "Lấy cuối từ bản xem"); `export_button_stays_visible_at_960x600`.
- [ ] **Step 2–4:** FAIL, restyle per mockup, keeping tabs, queue collapse/retry/copy/log and drag splitters; PASS after each screen, with all existing dialog tests.
- [ ] **Step 5:** Compare each screen with the mockup in a real window, light and dark, 960×600 and 1440×900, long Vietnamese names; run `.claude/skills/vaio-ui-design/references/review-checklist.md`.

### Task 14: Faster mp4 and mov cuts (run after Task 11, before Task 12)

**Dropped by the owner:** shortening the end of a copy loses a frame in some cases while the output still passes the length check, so copies stay as they are.

A stream copy of a B-frame source runs past the requested end by the B-frame delay, fails the one-frame check and is re-encoded. Shorten the end of copy steps so the fast path succeeds.

**Files:** Modify `crates/core/src/services/media_planner.rs` (`segment_args`), `crates/media/src/ffmpeg/` (probe of the delay, runner). Tests beside the planner tests and in `crates/media/tests/export_runner.rs`.

- [ ] **Step 1: Failing test** a separate mp4 cut 10→30 on a keyframe of a B-frame source is delivered by stream copy (no re-encode), 20 s within one frame.
- [ ] **Step 2–4:** FAIL; probe the delay, shorten only copy steps of mp4/mov; PASS. Length verification and the re-encode fallback stay unchanged; sources without B-frames, mkv and merged exports are unaffected; the last frame before the requested end is still in the output.
- [ ] **Step 5:** Commit `perf(export): keep stream copy for B-frame sources`.

### Task 13: Finish

- [ ] **Step 1:** All gates (verification-before-completion). **Step 2:** `CHANGELOG.md` entry under an unreleased heading, English then Vietnamese. **Step 3:** Whole-branch review (requesting-code-review); fix Critical and Important with a failing test first. **Step 4:** With permission, push and watch CI on all three systems. **Step 5:** Owner spam-launches a Windows build before any release. **Step 6:** finishing-a-development-branch.
