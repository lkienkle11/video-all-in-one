# Video All-in-One bug-fix design for the 0.5.0 reports

## Intent

Address six owner reports for Video All-in-One 0.5.0, the Rust and GPUI desktop app. Give the owner decisions to review and the builder observable acceptance criteria.

**Decided.** Fix and sign off on macOS, Windows and Linux. Windows and Linux are tested by hand on the owner's machines, with automated checks on GitHub-hosted machines. Target version 0.5.1. The version in `Cargo.toml:6` and the newest entry in `CHANGELOG.md:6` already say 0.5.0.

A real-app session with mouse and keyboard ran on 2026-12-13 against the installed 0.5.0 on macOS. Its observations are recorded below as "Real app 2026-12-13".

## Goals

- Diagnose headphone preview on real hardware and verify audible playback. Ask the owner to decide the release gate if diagnosis or hardware coverage remains open.
- Accept valid Fast exports, report genuine failures clearly, and count the failures represented by each toast.
- Remove the details panel line and button, offer an export format dropdown, and specify release history and support diagnostics.
- Exercise the real app with mouse and keyboard and report platform coverage gaps.

## Non-goals

- **PROPOSED** Keep the work within B1–B9. Exclude a general workspace redesign, audio-only source import, and automatic upload of diagnostics.
- **PROPOSED** Preserve Precise cutting semantics. Fast keeps stream copy wherever it can deliver the exact requested length (B2).

Owner decisions are stated explicitly. **PROPOSED** marks behavior and acceptance details awaiting owner approval.

## B1 · Preview sound on headphones

**Symptom.** Preview is silent on Bluetooth and wired headphones while speakers work. The owner confirms both headphone types, and that playback then stalls: the picture and the playhead both stop advancing.

**Real app 2026-12-13.** Not reproduced. Speakers and a Bluetooth headphone (AVA+ Air 3) were audible when selected before launch, when switched during playback in both directions, and with another app playing. Wired headphones were not tested. One uncontrolled first run, just after the headphone reconnected, played on the speakers while macOS showed the headphone as output. The app log has no audio entries.

**Proven cause.** The root cause remains open. With audio enabled, the app leaves `ao` and `audio-device` unset, delegating output selection to mpv. The player sets `terminal=no` and `config=no` and has no mpv log capture configured there. Tests use `with_audio(false)` and `ao=null`, so they exercise no physical output. After Play, the preview worker polls for an audio report and uses a 3 s threshold. The polling path has no device-failure handling. (`crates/media/src/player/mod.rs:60–71`, `apps/desktop/src/ui/workspace/preview/worker.rs:101–130` and `:159–173`)

**Not proven.** CoreAudio is the expected mpv default on macOS. The affected run has no verified output backend, device selection, or headphone reproduction with an mpv log. Known mpv CoreAudio and Bluetooth issues #5238 and #9243 are leads for the investigation. Their relevance to both headphone routes remains open.

**Proposed fix.** **PROPOSED** Add opt-in capture from the running app's own mpv instance with `terminal=no` and `config=no`. Start capture before player initialization and make the resulting log available as a local test artifact with audio output initialization, selection, and errors when emitted. Record the macOS output selection separately for the speaker control and each headphone route. Keep capture off by default and keep the log out of B6's support copy.

**PROPOSED** Playback must never stall because of the audio output, whatever the diagnosis finds. If the output fails to open or gives no audio report within the existing 3 s threshold, keep the picture and playhead advancing, show a Vietnamese preview-audio error and offer a retry. Use the log evidence to choose any further device-handling change.

**Acceptance test (PROPOSED).**

- Play the same clip with continuous audible sound on speakers, wired headphones, and Bluetooth headphones. Select each route before launching. Each run passes if the clip is audible through the selected output.
- While the clip plays, switch from speakers to wired headphones and back, then repeat with Bluetooth. Each switch passes if sound resumes on the selected output within 5 s of macOS showing that route as active, without relaunching the app or reopening the clip. A missed deadline or sound on the wrong route fails the switch.
- Inject a device-open failure through the preview audio error path in a test build. In the running app, verify a visible Vietnamese error, restore a working route, and activate retry. Require audible playback. Mark the error and retry case unverified if injection or observation is unavailable.
- Verify that opt-in capture produces an mpv log for each run, including initialization and audio-output messages when emitted. Attach the log, route, device type, and build to each test record. Mark missing hardware or missing log evidence as unverified and silent playback on the selected route as failed. Leave diagnosis open if the logs supply no causal evidence.

## B2 · Export shows “Thất bại · 100%”

**Symptom.** The owner reported three failed export rows. A failed row can show “Thất bại · 100%” and only “Đã xảy ra lỗi. Vui lòng thử lại.”

**Proven cause.** For the VP9 MP4 fixture, keyframes are 5.005 s apart. Fast copy starts at the preceding keyframe, so the 6–21 s cut writes a valid 16.074 s file for a 15 s request. `crates/media/src/ffmpeg/durations.rs:54–57` intends to allow one measured GOP. VP9 ignores `-skip_frame nokey` on this source and FFprobe lists all 900 frames. `keyframe_interval` counts every listed timestamp as a keyframe, collapsing the allowance to about one frame. The stored error quotes “33.675 ms” and the verifier rejects the valid copy. (`crates/media/src/verification.rs:57–63`, `:151–209`, probe arguments at `:160–172`)

The 31.12 s Merge output for a 25 s request was measured by hand with the same FFmpeg arguments. The app verifies Fast pieces before concat and fails at piece verification in that case, so the app never writes that merged file. Precise at 6–21 s with bundled FFmpeg and OpenH264 writes 15.015 s and passes verification. (`crates/media/src/ffmpeg.rs:267`)

**Proven presentation cause.** Verification errors fall through to `FailureKind::Unknown`. FFmpeg progress is capped just below 1.0 before verification and the displayed percentage rounds to 100%. (`crates/media/src/export_runner.rs:322–331`, `crates/media/src/ffmpeg.rs:250–253`, `apps/desktop/src/ui/workspace/job_queue_panel.rs:106`)

**Not proven.** All five stored failures in `jobs.db` are Fast + Separate. The database has zero stored Precise or Merged failures. The owner's three rows are likely Fast, but their mode and cause remain unconfirmed.

**Real app 2026-12-13.** Reproduced with cuts 6–21 s and 30–40 s. Fast failed in both Separate and Merge (16.073 s against 15 s, tolerance 33.675 ms). Precise succeeded in both (15.02 s and 10.04 s separate, 25.05 s merged).

**Decided.** A Fast export has the requested length. A file that runs long by up to one keyframe gap is not acceptable.

**Measured with the bundled FFmpeg** on the VP9 MP4 fixture:

| Case | Arguments | Requested | Format duration | Decoded frames |
| --- | --- | --- | --- | --- |
| 6–21 s piece | current (`-avoid_negative_ts make_zero`) | 15 s | 16.073 s | 480 |
| 6–21 s piece | without that flag (edit list kept) | 15 s | 15.022 s | 450 |
| 30–40 s piece | current | 10 s | 15.047 s | 449 |
| 30–40 s piece | without that flag | 10 s | 10.009 s | 299 |
| concat copy of the two edit-list pieces | | 25 s | 26.037 s | 929, with non-monotonic DTS errors |

The bundled FFmpeg has no VP8 or VP9 encoder. H.264 (OpenH264, VideoToolbox) and HEVC (VideoToolbox) are present on macOS.

**Decided.** Fast + Merge re-encodes through the Precise pipeline (H.264 MP4) when a cut does not start on a keyframe, and the app says so.

**PROPOSED** Fast + Separate for MP4 and MOV sources drops `-avoid_negative_ts make_zero` so the container's edit list trims the leading frames. Players that ignore edit lists would still show them, which is not yet tested in any player. Other containers have not been measured; until they are, a cut that does not start on a keyframe is re-encoded like Merge.

**Proposed fix.** **PROPOSED** Probe the copied video stream with FFprobe `-show_frames` and read `key_frame` and `best_effort_timestamp_time` explicitly. Use sorted timestamps for frames flagged `key_frame=1` in the source timeline. Compute the measured GOP allowance as the largest gap between those timestamps, including the gaps from source start to first keyframe and from last keyframe to source end. A failed probe or missing usable flagged timestamps produces a localized keyframe-verification failure.

**PROPOSED** Use the keyframe times to decide whether each cut starts on a keyframe. For a requested piece of duration `D`, let `E` be one probed source-frame duration plus 100 ms for mux and audio padding, with a 100 ms allowance if the frame duration is unavailable. Accept a decodable piece only in `[D − E, D + E]`. Verify a merged file against the sum of the requested durations with the sum of the pieces' `E` values. Keep the current Precise verifier. Reserve 100% for success. Show distinct Vietnamese reasons for duration mismatch, unavailable keyframe evidence, and probe or decode failure, and expose the corresponding structured reason to B6.

**Acceptance test (PROPOSED).**

- With the same VP9 fixture, Fast + Separate at 6–21 s and 30–40 s writes two files of 15 s and 10 s within `E`, still VP9, with no re-encode. Open both in QuickTime Player and VLC and check that neither shows frames from before the cut.
- Fast + Merge with those cuts writes one playable H.264 MP4 of 25 s within the allowance, and the app states that it re-encoded.
- If the original VP9 MP4 is unavailable, use a VP9 MP4 whose keyframes are several seconds apart and whose duration covers both cuts.
- Precise with bundled FFmpeg and OpenH264 still succeeds for 6–21 s and produces 15.015 s on the fixture.
- In a verifier integration test, create a playable truncated variant by remuxing the valid 16.074 s copy with stream copy and a 10 s output limit. Probe it first and require a measured duration at or below 11 s, then use the same 6–21 s verification request and require a duration mismatch. Also require the current 16.073 s copy to fail as too long. For missing keyframe evidence, supply a probe result with valid frame timestamps and every frame flagged `key_frame=0`. Require the specific keyframe-verification failure. In a test build, inject each failure before finalizing a job and inspect the running app for its Vietnamese reason, failed status, a displayed percentage below 100%, and absence of a finalized output.

## B3 · Video summary and “Chi tiết video…”

**Symptom.** The owner finds “00:00:58 · 1920 × 1080 · 29.97 hình/giây · 1.2 MB” and “Chi tiết video…” useless and reports that the mockups omit them.

**Proven cause.** The summary and details button implement the deliberate v0.4.0 Bug 9 decision. (`docs/superpowers/specs/2026-12-07-v0-4-0-bug-fixes-design.md:93–95`, `apps/desktop/src/ui/workspace/details/mod.rs:265`)

**Decided.** Remove the summary line and the “Chi tiết video…” button.

**Not proven.** The mockups are outside the repository and their contents are unverified.

**PROPOSED** Also remove the button's keyboard focus stop and the details dialog code, which would have no other entry point.

**Acceptance test (PROPOSED).**

- Select a clip with mouse and keyboard. Both elements are absent and Tab moves between the controls that surrounded the former button. With no clip selected, no stale summary or button appears.

## B4 · Export buttons, repeated presses and failure notice

**Symptom.** With one video loaded, “Xử lý tất cả” sits beside “Xuất” and its purpose is unclear. A failure reads “Không thể xuất 5 video” for one video. Pressing “Xuất” repeatedly keeps creating jobs, also while one is running or just failed.

**Real app 2026-12-13.** A merged export of one video reported “Không thể xuất 2 video” after an earlier failed export in the same session. The batch button is disabled with no cuts.

**Proven cause.** “Xử lý tất cả” queues one job per eligible loaded source with segments. “Xuất” is disabled only while the job is being written to the queue (`apps/desktop/src/ui/workspace/export_panel.rs:324`), so each press adds an identical job. The notice counts all jobs failed since launch and calls them videos (`apps/desktop/src/ui/workspace/mod.rs:219–250`). The toast has no button, the export list is collapsed on short windows (`apps/desktop/src/ui/workspace/layout.rs:20`), and a failed row offers only copying the raw error (`apps/desktop/src/ui/workspace/job_queue_panel.rs:180`).

**Decided.**

Buttons:

- One video with cuts: show only “Xuất”.
- Two or more: show “Xuất video này” and “Xuất cả N video” with the real count.

Repeated presses. Two requests are identical when source, cuts, format, mode, Separate or Merge, folder and name all match.

| State of the identical export | Pressing export again |
| --- | --- |
| Queued or running | Button is disabled and reads “Đang xuất…”. No new job |
| Failed, nothing changed | Retries the same row. No new row, one notice, no count |
| Succeeded, nothing changed | Ask “Đoạn này đã xuất rồi” with “Mở thư mục” and “Xuất thêm bản nữa” |
| Anything changed | A new job |

Failure notice and list:

- One failed video: title with the video name, the real reason, a suggested action, and two buttons. “Xem chi tiết” opens the export list at that row. The action button depends on the reason, for example “Xuất lại bằng Chính xác” after a Fast failure, or “Chọn thư mục khác” when the disk is full or the folder is not writable.
- Several videos failing in one result update: count distinct videos, never attempts, never earlier updates.
- The failed row shows the same reason and has a “Thử lại” button.

**PROPOSED** “Xuất cả N video” skips a video whose identical export is queued or running. The completed-export success toast stays outside B4.

**Acceptance test (PROPOSED).**

- With one video, only “Xuất” is visible. With two videos with cuts, both buttons show and the batch label reads “Xuất cả 2 video”.
- Press “Xuất” ten times quickly with mouse and with keyboard: one job.
- After a failure, press again five times, waiting for each result: still one row, and the notice never shows a count.
- After a success, press again and check both choices of the question.
- Change a cut and press: a new job.
- Fail a Fast export: the notice names the video and reason, “Xem chi tiết” reveals the row, “Xuất lại bằng Chính xác” exports it, and “Thử lại” works from the row.
- Fail two videos in one update: the notice counts two. Reopening with stored failures shows no notice.

## B5 · Export format and filename extension

**Symptom.** The export filename can carry “.mp4” with no control to choose a different format. The owner wants a format dropdown, names WAV as an example, and requires the extension to follow the selection.

**Proven cause.** Precise hard-codes `mp4`, while Fast derives the extension from the source and falls back to `mkv` if absent. There is no independent output-format choice. Source validation blocks non-video files. (`crates/core/src/services/media_planner.rs:173–183`, `crates/core/src/domain/source_check.rs:8–42`)

**Decided.** Add a format dropdown and make the filename extension follow the selected format. The format is chosen per video. Format and mode switch each other in both directions. A video with no audio can still be exported as WAV, as silence of the cut length. WAV uses the first audio stream without silence padding, with measurements starting at 100 ms per cut.

**Not proven.** The list of three entries and the final WAV tolerance are proposals.

**Proposed fix.** **PROPOSED** Offer three dropdown entries and use the existing video mode to initialize the choice.

| Entry | Processing | Extension |
| --- | --- | --- |
| “Theo nguồn” | Fast, the default for Fast. Stream copy, except the re-encode cases in B2 | Source extension, or `.mkv` if absent; `.mp4` when re-encoded |
| “MP4” | Precise video export only, the default for Precise | `.mp4` |
| “WAV” | Transcode the first audio stream in source order to PCM signed 16-bit little-endian, outside Fast and Precise | `.wav` |

**PROPOSED** When a Fast export must re-encode (B2), the result is an `.mp4` even though “Theo nguồn” is selected. Show the `.mp4` name in the preview before export, with the reason.

Synchronize the video format and mode in both directions. Selecting “Theo nguồn” selects Fast and selecting “MP4” selects Precise. Selecting Fast while “MP4” is active switches the dropdown to “Theo nguồn”. Selecting Precise while “Theo nguồn” is active switches it to “MP4”. While “WAV” is active, disable both mode controls and show “WAV chỉ xuất âm thanh”. Choosing a video entry re-enables the controls and selects that entry's mode.

Store the format per loaded video in its export draft. Switching videos restores each video's choice. “Xuất cả N video” uses each eligible video's own format and mode. A WAV request for a video with no audio writes silent PCM (48 kHz stereo, **PROPOSED**) of each requested cut length, in single and batch exports. Sources without segments follow B4's skip rule.

**PROPOSED** Offer Separate and Merge for all three entries. WAV Separate writes one file per cut. WAV Merge writes one file with the cuts in export order. Require a WAV container, one decodable PCM audio stream and zero video streams. Measure decoded duration from PCM sample frames and the output sample rate. Start with a provisional symmetric allowance of 100 ms per cut. Compare each Separate file with its requested cut duration and each Merge file with the sum of its requested durations, using the sum of the per-cut allowances for Merge. Measure the bundled FFmpeg output before confirming the allowance with the owner.

Export the first audio stream without padding it with silence. A video with no audio stream is the only case that writes silence. For cuts reaching the end of video with an earlier audio end, apply the same duration allowance. A small shortfall within the allowance passes. A larger shortfall fails with a localized duration reason. Container, stream, and decode failures also get localized reasons.

**PROPOSED** Preserve the user’s filename base when the selection changes. Use the resolved extension in the preview and saved output. Ordinary collisions use the next free numbered name with the same extension. Reject a proposed output that matches the input file, preserving the source. (`crates/core/src/services/media_planner.rs:186–211`)

**Acceptance test (PROPOSED).**

- Select “WAV” for a video with two distinguishable audio streams. Require a `.wav` preview and saved name, the same filename base, the first audio stream, and passing audio-only verification in both Separate and Merge. Check that the Fast and Precise controls are disabled with the stated explanation and are available again on choosing a video entry.
- Measure requested and decoded durations with bundled FFmpeg for Separate and Merge. Include cuts with full audio coverage, cuts ending at the video edge with a measured audio shortfall within the applicable allowance, and a shortfall beyond it. Require the first two cases to pass and the last to show a localized duration failure. Confirm or revise the proposed allowance with the owner using those measurements.
- On a supported `.mkv` source, select each video format and verify its mode. Then select Precise from “Theo nguồn” and Fast from “MP4” and verify each format change. For each pair, check agreement among preview, saved extension, and probed container. Check the `.mkv` fallback in a planner test because the source picker rejects extensionless input (`crates/core/src/domain/source_check.rs:24–34`).
- Set one eligible video to “MP4” and another with audio to “WAV”. Switch between them and verify their selections persist, then batch export and check both saved formats. Add an eligible video without audio set to “WAV” and require its WAV to be silent and of the cut length, with the rest of the batch exported.
- Export WAV from a video with no audio and check a silent file of the cut length. Try an otherwise valid export to a destination without write permission and require an explanation and no successful export. For an ordinary collision, preserve the existing file and use the next free numbered name. For an output path equal to the source, require a localized rejection, no queue submission, and the source preserved.

## B6 · Release history and support diagnostics

**Symptom.** Settings has no release history. “Sao chép thông tin để nhờ hỗ trợ” copies only app version, OS identifier, and the last audio report.

**Proven cause.** `CHANGELOG.md` contains five bilingual releases, 0.5.0 through 0.1.0, newest first. The Settings action formats the three diagnostics inputs and writes the text to the clipboard. The clipboard API provides no failure signal. (`apps/desktop/src/ui/settings_preferences.rs:278–288`, `apps/desktop/src/diagnostics.rs:21–24`, `docs/superpowers/specs/2026-12-07-v0-4-0-bug-fixes-design.md:96`)

**Decided.** The owner approves the latest-failure fields: stage, reason code, and for a duration mismatch the expected, measured and tolerance values. Settings gets a button that opens a second dialog stacked over Settings, showing the release history. Support text records only the audio device type, never its name.

**Not proven.** Reading the device type (Bluetooth, wired, built-in) may need a CoreAudio, WASAPI or PulseAudio query and is not yet verified.

**Proposed fix.** The history dialog lists every release section in the build's `CHANGELOG.md`, newest first, in the app language. **PROPOSED** Show the newest release expanded and the rest collapsed. Escape or the close button returns to Settings with focus on the history button.

**PROPOSED** Add OS version and architecture, selected source container, duration, codecs, resolution and frame rate, and the current format, processing mode, and Separate or Merge setting. Retain app version and OS identifier. Represent the last preview audio report with recognized codec and output backend identifiers and numeric sample rate and channel count when available. Omit unavailable fields. If there is no selected source, omit source properties and source-specific export settings.

Replace the raw audio device field currently included in support text (`crates/core/src/domain/audio_report.rs:43–51`) with the device type and `auto` or `explicit`. **PROPOSED** Omit either value when unknown.

**PROPOSED** Include the most recent job failure observed after app launch, from any source in the current process. Omit the failure section on a fresh launch until a new failure occurs. Record its stage at the point of failure. Allowed stages are `output_preparation`, `source_probe`, `planning`, `execution`, `verification`, `finalization`, and `unknown`.

**PROPOSED** Allowed reason codes are `no_permission`, `disk_full`, `source_missing`, `folder_missing`, `duration_mismatch`, `keyframe_unavailable`, `probe_failed`, `decode_failed`, `container_mismatch`, `stream_mismatch`, and `unknown`. Use `unknown` when no allowed value can be assigned. For `duration_mismatch`, copy the verifier's expected duration, measured duration, and lower and upper tolerance allowances in milliseconds. Omit those numbers for other reasons.

**PROPOSED** Copy only the allowlisted fields by default. Exclude paths, filenames, device names, command lines, raw error text, logs, and output directories. Raw failure strings can contain paths (`crates/media/src/export_runner.rs:303`).

**Acceptance test (PROPOSED).**

- Open Settings in Vietnamese and English and open the history dialog with mouse and keyboard. Every release section appears once, newest first, in the matching language, with only the newest expanded. Close it and check that Settings is still open.
- With a selected source and configured export, produce two distinct job failures in one app session. Use B2's missing-keyframe test first and its duration mismatch second. Click “Sao chép thông tin để nhờ hỗ trợ” and paste into a text editor. Require the allowlisted source and export fields plus only the second failure, with stage `verification`, reason `duration_mismatch`, and expected, measured, and both tolerance values matching the verifier in milliseconds.
- Copy support text with an audio report. Check `auto` for the default configuration and `explicit` with a configured device in a test build. Use distinctive device names, filenames, paths, command lines, and error strings as inputs and confirm they are absent from both copies.
- Reopen the app with stored failed jobs, no selected source, and no new error or audio report. Copy and paste the support text. Require app and system fields and no stale source, export, failure, or audio values.

## B7 · Old failed row shows 0%

**Symptom (Real app 2026-12-13).** After reopening the app, an earlier failed export row shows 0%. **Decided** to fix in 0.5.1. Cause not investigated.

**Acceptance test (PROPOSED).** Fail an export, note the row, reopen the app. The row shows the failed state without a misleading percentage.

## B8 · Playback end keeps the pause button

**Symptom (Real app 2026-12-13).** At the end of the video the frame is black and the button still reads “Tạm dừng”. **Decided** to fix in 0.5.1. Cause not investigated.

**Acceptance test (PROPOSED).** Play a clip to the end. The button shows play, the last frame stays visible, and pressing it starts from the beginning.

## B9 · Clipped controls at the initial window size

**Symptom (Real app 2026-12-13).** At the initial window size “Tách thành nhiều tệp” is cut off and “Tên tệp” is hidden. **Decided** to fix in 0.5.1. Cause not investigated.

**Acceptance test (PROPOSED).** Start with a fresh window state at the default size. Every export-panel label and field is fully visible or reachable by scrolling, in Vietnamese and English.

## Real-app test plan

- Owner requirement. Test the running desktop app using mouse and keyboard through computer use. Smoke tests and `ao=null` runs supplement this evidence.
- **PROPOSED** macOS: record version and build, OS version and architecture, fixture, audio route, actions, observed Vietnamese strings, and pass, fail, or unverified per case. Run B1 on a physical Bluetooth and a wired headphone with the opt-in mpv log, and B2 with the bundled tools.
- **Decided.** The owner has Windows and Linux machines and will test there by hand. GitHub-hosted machines build and run the automated and real FFmpeg export checks. Until the owner reports, interactive behaviour on those two stays unverified.
- **PROPOSED** Hold sign-off until B1 is diagnosed and speaker, wired, and Bluetooth playback passes on macOS. If any of B2–B9 fails or is unverified on macOS, record it and ask the owner whether the candidate can ship.
- **PROPOSED** Use disposable test media and destinations for failure, collision, and permission cases.

## Open questions for the owner

None blocking. The owner will test B1 again after the fix and report if it still fails.
