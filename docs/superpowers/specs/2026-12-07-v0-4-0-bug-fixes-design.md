# Design: v0.4.0 bug fixes and UI redesign

Date: 2026-12-07 · Status: draft for owner approval
Stack: Rust + GPUI (`gpui-kit = "=0.11.0"`), no WebView. Design rules: `.claude/skills/vaio-ui-design/` (committed on branch `docs/v0-4-0-design-skills`).
The HTML mockups the owner tested (git-ignored): `.superpowers/diff-agents/2026-12-07-v0-4-0-bug-fixes/MC/out/index.html` (static) and `.../MU/out/index.html` (fake logic). They are a look-and-behaviour reference, **not a source of truth**: where they differ from this document, this document wins. Everything the builder needs from them is written in sections 5 and 6, because the mockups are not in the repo.
Supersedes: (a) the splash decision of `docs/superpowers/specs/2026-11-29-phase-2b-3-design.md` (line 58) as it was implemented, see Bug 1; (b) `2026-11-27-post-release-fixes-design.md:95` ("Warning and Error stay until closed"), reversed by the owner's Bug 4 request: every toast now closes by itself and every error stays readable in the activity log; (c) the deferral of a visual timeline (`2026-11-27-post-release-fixes-design.md:122,165`, `2026-11-29-phase-2b-3-design.md:17`): a basic timeline is now in scope.

## 1. Intent and why

Customers reported ten problems in v0.4.0. Together they say: the app looks plain and text-only, small details are careless (toast, dialog, splash, units), and the layout breaks when the window is small. The owner wants these fixed and a livelier, colourful UI, without losing the precision a long editing session needs.

Success: every bug has a verified fix with an acceptance test; the UI follows the accepted mockups; a customer sees the splash alone, then the main window at the size they left it, with icon buttons, a Lagoon-teal palette (light and dark), and nothing clipped at 960 × 600.

## 2. Goals, non-goals, anti-goals

Goals
- Fix the 10 bugs (section 4) with tests, test-first.
- Apply the Lagoon palette, icon system, responsive collapse and feedback rules from the skill.
- Build a **real timeline** (owner decision, section 5): the v0.4.0 timeline is a placeholder (`apps/desktop/src/ui/workspace/timeline_placeholder.rs:11-28`: a title, a grey box and one label). The new one has a time ruler, a track, a draggable playhead, segments with edit handles and keyboard delete.
- Add a light/dark switch (the app is light-only today, `gpui-component-0.11.0/src/theme/mod.rs:40` forces `ThemeMode::Light`) and a simple mute toggle in the player (no volume control exists today).
- Keep storage unchanged: times stored in milliseconds.

Non-goals
- No new export formats or codecs, no change to the cutting/export plan except that the probe is extended for the details dialog (Bug 9).
- Timeline: no thumbnails, no zoom, no Keep/Remove modes, no multi-select (the 2026-11-23 design puts richer timeline work in a later sprint).
- No Tauri/WebView fallback (owner decision).
- No Iris or Rose palettes.
- Update dialog, uninstall flow, quit dialog: only inherit the new tokens and scrim.

Anti-goals
- Two windows visible in one frame at start-up.
- Correct in the mockup but clipped at 960 × 600 in the real window.
- A toast that cannot be closed, or an error that is lost once its toast closes.
- Switching the time unit changing a stored value.
- A timeline whose list and track disagree.

## 3. Constraints

- `gpui-kit` pinned `=0.11.0`. In `ThemeColor`, GPUI `accent` is the hover surface of menu/list items, `primary*` is the emphasis colour, `ring` is focus, `overlay` is the dialog scrim (`theme/theme_color.rs:314-315`). Our Lagoon accent maps to `primary`.
- Commit rules in `CLAUDE.md` (Conventional Commits, four body sections, no AI attribution); work on a branch, not `main`; **every task is test-first** (CLAUDE.md step 4), not only the core.
- Minimum window 960 × 600 (`apps/desktop/src/window_options.rs:4-5`).
- Heavy checks (build, tests, clippy) run in the background (owner feedback).
- Segments are exported by `crates/core/src/domain/segment.rs:88-99`, which merges overlapping and touching segments; export behaviour is unchanged.

## 4. The ten bugs

Code facts were read at commit `1a30ca9` (line numbers from the working tree).

### Bug 1: splash and main window together
- Cause: `apps/desktop/src/main.rs:143-150` (`finish_start`) opens the main window as soon as data is ready, then `splash::close_after_minimum` (`splash.rs:102`) keeps the splash for the rest of `SPLASH_MIN_VISIBLE` = 1 s (`splash.rs:24`). On a fast start both windows are visible. The 2026-11-29 decision said the splash is held, but the implementation overlaps the windows.
- Decided (owner confirmed 2026-12-07: splash initialises for 1 s, then stays until the app has fully started, then the main window appears and the splash disappears): one sequence. The timer starts when the splash has painted; the data open runs on a background thread (no window); the splash is alone for at least 1 s; the main window is created only after the hold **and** when data is ready; the splash is removed the instant the main window has presented its first frame. If start takes over 3 s the splash shows a quiet progress hint. No splash on reopen from the Dock/taskbar. Failed start: the splash is removed first, then the startup-error window.
- `[verify]` spike S1 (all three OSes): create the main window hidden or off-screen, detect its first presented frame, order the windows. Fallback if impossible on a platform: remove the splash and show the main window in the same update (the splash is a 420 × 240 pop-up, `splash.rs:39-46`, so it cannot be covered by a 960 × 600 minimum window); S1 measures whether a single empty frame can occur there, and the owner decides if that platform is acceptable.
- Acceptance: tests that the main window is not created before the hold elapses and the data is ready, and that the splash closes only after the main window reports presented; a screen recording of fast, slow and failed starts shows no frame with two windows; the 1 s minimum is asserted in a test.

### Bug 2: main window opens at a fixed size
- Cause: `window_options.rs:7-13` sets a minimum size and no `window_bounds`; nothing persists bounds.
- Decided: persist position, size, maximised flag and display; restore at start; clamp to the displays that exist; first run a centred default (~70 % of the usable display, not below the minimum); save on resize/move end (debounce ~500 ms) and on close; never while minimised; full screen is not restored; a corrupt or unreadable state falls back to the default; a failed save is silent but logged.
- **One writer.** `ui/settings.rs:103-122` builds `Settings { language: Some(..), ..self.settings.clone() }` and saves it; if window bounds shared that file with a stale cached copy, changing the language would overwrite newer bounds. Decision (agent's call): a **separate small file** `window_state.json` beside the settings, written only by a `WindowState` store, so there is a single writer per file.
- `[verify]` spike S2: observe bounds changes, open directly maximised, and whether Linux Wayland lets an app set its position (it may not; then only size and maximised are restored there).
- Acceptance: unit tests for clamping (display gone, off-screen, larger than display), corrupt file, debounce; an integration test that a restart restores size, position and maximised; manual check on a removed second display.

### Bug 3: empty state misaligned, footer overlaps
- Cause (read, not rendered): `ui/workspace/mod.rs:308-311` makes the layout compact at heights ≤ 640 px; then the timeline panel is `rem * 4` (`mod.rs:344-346`). `timeline_placeholder.rs:11-28` needs padding, a title, a gap, a box and a label, about 90 px, so it spills onto the export queue bar. The skill also requires a timeline of at least 96 px (`.claude/skills/vaio-ui-design/references/controls-and-layout.md`, region contract), which the code does not honour.
- Decided: the **empty timeline is plain** (owner): only the track surface, same height and position as with segments, flush under the time ruler, nothing inside (remove the `TimelineEmpty` label use here and update the assertion on it in `apps/desktop/tests/workspace.rs:471`; the `timeline-title` assertions at `workspace.rs:466` and the segment-row tests in `apps/desktop/tests/cutting.rs:272-481` also change; whether the "Dòng thời gian" title stays is the builder's call). Timeline minimum 96 px, default about 140 px; the export list is a separate row with its own height and never covers the timeline.
- Acceptance: a bounds test at 960 × 600 and 1280 × 720: timeline and export-list rectangles do not intersect; empty and non-empty timeline have equal height and top.

### Bug 4: toast never closes, × only on hover, no countdown
- Cause: `ui/toast.rs:26-28` `autohides()` is true only for Info and Success; `toast.rs:106` passes it to `.autohide(...)`. In `gpui-component 0.11.0` `notification.rs` the close button is hidden until hover (`:467-468`) and the library timeout is a fixed 5 s with no progress (`:885`); programmatic dismiss and custom content exist (`:357`, `:384`). So an app-owned toast is a design choice.
- Decided: app-owned toast overlay, top-right: auto-dismiss for every level with a linear countdown bar; duration `clamp(4 s, 2 s + 0.06 s × characters, 10 s)` with floors info/success 4 s, warning 6 s, error 8 s, action toasts at least 10 s; pause on hover and keyboard focus; × always visible; Esc dismisses the focused toast; at most 3 visible, grouped by id, never evict a hovered/focused/action/error/warning toast, queue the newcomer when there is no eligible eviction; every toast also goes into an **activity log** (last ~50 entries, in memory, not kept across restarts, empty state "Chưa có thông báo", opened from a button in the export/status row since there is no status bar today; popover vs sheet is an agent's call).
- Acceptance: unit tests for the timer, pause/resume, eviction and queue; the countdown bar and × are present for every level; update the tests that assert the old behaviour: `apps/desktop/tests/toast.rs:275-285` (`autohides`, `warning_and_error_do_not_close_by_themselves`), `:156` and `:250-252` (library `notifications()`); an error with no job (a rejected source file) is readable in the log.

### Bug 5: text-only buttons
- Cause: `ui/workspace/toolbar.rs:22-31` (Add file, Settings are labels), `preview.rs:204-214` (play/pause label), `export_panel_view.rs:154-173` (export buttons) use `.label(...)` only.
- Decided: frequent, well-known commands (Play/Pause, Settings, Mute, Choose folder) are icon + tooltip with an accessible name; **Add files…** keeps icon + label (it is the region's primary entry point); Export (primary) and Process all keep icon + label; destructive commands (Delete segment) are never icon-only. Dialog triggers keep the trailing `…`. Icon system in section 7. `[verify]` whether GPUI shows a tooltip on keyboard focus; if not, the accessible name still names the command.
- Acceptance: every icon-only button has an accessible name and a tooltip; no destructive button is icon-only (a test over the toolbar and segment rows).

### Bug 6: milliseconds everywhere
- Cause: `crates/core/src/domain/time.rs:141` formats `HH:MM:SS.mmm`; parsing accepts `.mmm` (tests `time.rs:161-165`). Also the segment draft stores **typed text**: `state.rs:61-62` `rows: Vec<(String, String)>`, written back with `.mmm` strings at `segment_editor.rs:123-124` and `:198` and re-parsed in `commands/segment_rows.rs:14`; the player prints position/duration at `preview.rs:236`.
- Decided: a **segment model in `TimeMs`** (section 6) with the text as a view; the new setting "Đơn vị thời gian nhỏ nhất" / "Smallest time unit", **Seconds by default**, under Language in Settings. It is a view and validation setting only. Seconds: display `HH:MM:SS`; typed input accepts `S`, `MM:SS`, `HH:MM:SS` and rejects fractions; typed `end ≤ floor(duration)`; the field text is written back to the model **only when the user edits it**; **invalid or overlapping typed text stays in the view** (field in an error state) while the model keeps its previous valid value, and Export for that source is disabled while any field has an error (as today, `segment_editor.rs:96-111`);
- **Process all** (owner): it validates every source first; if any field is invalid it **stops the whole batch**, scrolls to the first invalid input, focuses it, draws a red border and shows a toast naming the problem; nothing runs until all are valid (today bad rows are dropped silently, `commands/batch.rs:117-123`); "Take from preview": start rounds down, end rounds up but is clamped to the duration (a 52.700 s clip end shows `00:00:52`, stores 52 700); stored endpoints are validated in milliseconds (`start < end ≤ duration`; fractional and sub-second valid); a segment under 1 s shows as `00:00:05 – 00:00:05` with a `< 1 s` hint, and a manual edit in Seconds mode must make it at least 1 s; creation rules (Seconds mode only snap to whole seconds; Milliseconds mode never snaps): "Add segment" at the playhead is **shortened to the free gap** before the next segment (default 5 s); it is refused with a hint when the free gap is under 1 s or the playhead is at the clip end; a drag that starts in empty space stops at a neighbour's edge instead of being refused; a handle drag on an existing segment snaps to whole seconds in Seconds mode and stops at the neighbour's edge; a rounding (snap or "Take from preview") that would overlap a fractional neighbour is clamped to that neighbour's exact millisecond edge; a segment ending exactly at the clip end may be under 1 s (agent's call).
- Acceptance: a core test for each creation rule above; tests for the 52.700 s clip end, a stored 5.200–5.600 s segment, switching units back and forth with no change to stored values, fraction rejection in Seconds mode, and "typed 52 then switch to ms" not rewriting a stored 52 700.

### Bug 7: narrow save-folder and file-name inputs
- Cause: folder and file name are laid side by side in `export_panel_view.rs:103-148`; the file-name field holds only the name stem (`:147`, no extension).
- Decided: stacked full-width fields (never side by side when each gets under ~220 px); folder path with middle ellipsis and a tooltip with the full path (`[verify]` middle ellipsis on an editable GPUI input; keep it editable, show the ellipsis only when not focused); file name shows its extension as a read-only suffix and a tooltip with the full name when truncated.
- Acceptance: bounds test at 960 × 600; a very long Vietnamese path keeps the folder name visible.

### Bug 8: layout breaks when the window shrinks
- Cause: compactness is decided by viewport **height** only (`workspace/mod.rs:308-310`); rows mix fixed controls and text without priority (`export_panel_view.rs:35-102`, `segment_editor.rs:272-289`), so a trailing "Delete" is pushed out.
- Decided: each region has a minimum, default and give-up policy (skill `controls-and-layout.md`: region contract and collapse order): regions shrink to their minimum first, then toolbar labels drop (primary and destructive labels stay), secondary metadata hides, the details column becomes a tab strip, the source list becomes a rail only when its minimum no longer fits, low-frequency actions move into a menu, only the overflowing region scrolls. Rows: label shrinks first, icon buttons never shrink, the trailing action keeps a lane.
- Acceptance: at 960 × 600, 1280 × 720, 1920 × 1080 and 125 %/150 % (rem scaling) no resolved bounds are clipped, overlapping or outside the window; long Vietnamese strings fit.

### Bug 9: redundant details
- Cause: `ui/workspace/inspector.rs:28-34` adds one line per audio stream and `crates/core/src/i18n/vi.rs:77` (`Âm thanh: {1} kênh`) leaves out the codec, so three streams look like three identical lines; `crates/core/src/i18n/vi.rs:76` prints "điểm ảnh".
- Decided: the panel shows only decision-relevant facts (duration, `1280 × 720`, fps, size, audio only when none or several tracks, once); a full-width default button `Chi tiết video…` opens a dialog with File, Video, one row per audio track and a Copy details button; container names are human ("MP4"); raw tool output only behind copy. **The data does not exist yet**: `crates/core/src/domain/media.rs:27-36` holds container, duration, one video stream and audio streams, with no fps, file size, bitrate or sample rate. The probe and `MediaInfo` are extended for these fields (a task of its own); fields the probe cannot read are hidden, not shown as "unknown".
- Acceptance: no repeated line; the dialog opens, Escape closes it and focus returns to the trigger; copy writes the text (the clipboard API gives no failure signal, so "reports failure" is not tested).

### Bug 10: dialog scrim too pale
- Cause: `ui/modal.rs:93-97` uses the library overlay, which paints `cx.theme().overlay` (library defaults `#0000000d` and `#00000033`, `default-theme.json:99,302`).
- Decided: set the `overlay` theme token in the Lagoon themes: alpha ≥ 0.6 dark, ≥ 0.5 light (starting 0.69 / 0.57), tuned over bright and dark frames.
- Acceptance: a unit test asserts the token alpha in both themes; the owner reviews a dialog over a bright frame.

## 5. Timeline and player: owner decisions (2026-12-07)

All copied here from the mockup testing, because the mockups are not in the repo.
- Build the real timeline: ruler (time marks in the current unit), track, playhead, segments, handles. Out of scope: thumbnails, zoom.
- **Playhead:** its small head at the top is a drag handle (hit area ≥ 24 × 24 px, `grab` cursor `[verify]` in GPUI). Dragging the head or the line scrubs the preview and readout live and never creates or edits a segment. Focusable slider with an accessible name; Left/Right 1 s, Shift 10 s; clamped to the clip.
- **Segments:** handles only edit that segment in place (the list row updates, no new row). Dragging empty track space, or "Add segment" (at the playhead, 5 s, clamped to the clip), creates one. Segments never overlap by dragging: a handle stops at its neighbour; creating over an existing segment is refused with an inline hint. **Touching is allowed** (export merges touching segments, `segment.rs:88-99`); a **typed** value that overlaps another segment is a validation error shown beside the field. The list and the track always mirror each other (same order by start time and same names). Toasts draw above the dialog scrim; Escape closes the top layer first (a dialog) and dismisses a toast only when that toast has focus. With no source, while a preview loads or after a preview failure, the track is the plain disabled surface and the playhead is hidden; the player slider stays beside the playhead and both show the same position. Drafts live in memory only (`state.rs:123`), not on disk.
- **Name:** `Đoạn N` (numbered by creation order, kept when others are deleted) (agent's call; segments have no name today).
- **Selection:** clicking a segment on the track or its row selects it (one at a time); this is new.
- **Delete:** Backspace or Delete targets the selected segment, otherwise the one under the playhead; none: a small hint, nothing deleted. It opens `Xóa đoạn "<name>"?` showing the time range in the current unit, with `Hủy` focused first and `Xóa` (danger, labelled); Escape cancels. The row's `Xóa đoạn` button uses the same dialog. Ignored while a text field has focus or another dialog is open (`[verify]` spike S4). After deleting: a toast with `Hoàn tác`. Undo restores the segment if its range is still free; if not, it is refused with a message. Undo is available while the toast lives and while the same source is selected.
- **Theme:** a Sáng/Tối switch in Settings; default follows the system (owner, 2026-12-07) if GPUI 0.11 can read it (`[verify]` S4), otherwise light; stored in settings. Both modes use the Lagoon tokens from `color.md` (contrast checked with `contrast.py`).
- **Mute:** a toggle button (icon + tooltip) in the player; the player port gets `set_muted` (`crates/core/src/ports/player.rs:57-74` has none today) and the mpv adapter implements it; muted state survives a source change within the session and is not persisted; no volume slider. **Live scrubbing is new**: seeking happens only on slider release today (`preview.rs:85-96`); dragging the playhead seeks throttled with the latest position winning (spike S5 measures the seek cost).

## 6. Architecture changes

- A `DraftSegment` model in core: `{id, name, start: TimeMs, end: TimeMs}` (the type `Segment` already exists in `crates/core/src/domain/segment.rs:9-12` and is what export consumes; `DraftSegment` converts to it); typed text is a presentation layer. Replaces the `rows: Vec<(String, String)>` draft (`state.rs:61-62`); `segment_rows.rs` parsing moves to the view. Rules (no overlap, edit in place, clamp, snap, validation per unit) live in core and are tested there.
- `TimeUnit { Seconds, Milliseconds }` in settings; formatting and parsing take the unit.
- `WindowState` store (own file, one writer) plus the clamp function in core.
- App-owned `ToastCenter` (queue, timers, eviction, log) with a thin GPUI overlay view.
- Theme: Lagoon light and dark tokens defined once in the theme layer; call sites use roles, never raw colours (`overlay`, `progress_bar`, `primary*`, `ring`).
- Assets: an app-owned `AssetSource` serving vendored Phosphor files, falling back to the library `Assets`; `icon_assets!` only embeds the library's own icons, so it cannot embed Phosphor (`gpui-kit-assets-0.11.0/src/lib.rs:71-91`).
- Probe extension (fps, file size, bitrate, sample rate) in `crates/media` and `MediaInfo`.

## 7. Icon system

Phosphor for UI glyphs (all weights vendored under `assets/icons/`; regular by default, fill for active, duotone for emphasis and empty states, bold for small sizes), gilbarbara/logos and Simple Icons for brand logos, vscode-icons for file types, custom icons drawn to match. Embed only the icons the code references (no `AllAssets`, about +1 MiB). Licences in a THIRD_PARTY note; trademarks apply to every logo. Lucide stays only inside library components. Multi-colour and duotone SVG rendering in GPUI is `[verify]` (spike S3: through the own `AssetSource` above).

## 8. Approaches considered

1. **Chosen:** app-owned feedback, window-state and timeline layers on top of GPUI Kit, Lagoon tokens in the theme layer, Phosphor through our own asset source. Fits the need and keeps the library untouched.
2. Patch or fork `gpui-component` (toast, close button). Rejected: breaks the `=0.11.0` pin and must be maintained.
3. Web UI (Tauri). Rejected by the owner.
4. Fix only the ten bugs and keep the grey palette and placeholder timeline. Rejected by the owner (timeline and palette are wanted).

## 9. Spikes before the plan commits to a mechanism

| # | Question | Done when |
| --- | --- | --- |
| S1 | Hidden/off-screen main window, first-frame detection, window ordering, on macOS, Windows and Linux, plus the fallback | a small example proves no frame with two windows on each OS |
| S2 | Observe bounds, open maximised, Wayland position | the example restores size, position and maximised where the OS allows |
| S3 | Duotone and multi-colour SVG (incl. full-colour brand logos) through the app `AssetSource` | one duotone icon and one full-colour logo render correctly |
| S5 | Live seek cost while dragging the playhead; `set_muted` in the player port | scrubbing feels live on a 4K clip, mute works through the player |
| S4 | Key context so Backspace/Delete skip focused inputs; `grab` cursor; middle ellipsis on an editable input; system theme read; how to add roles missing from `ThemeColor` (`accent_soft`, `timeline_*`) | a test types Backspace in an input and the segment survives; the others are answered yes/no |

## 10. Testing strategy

- Test-first for every task. Core: time formatting/parsing in both units, rounding, validation, window-bounds clamp, toast queue and eviction, segment rules (no overlap, edit in place, touching, snap, typed overlap), undo.
- UI integration (`#[gpui_kit::test]`): bounds-based layout assertions at 960 × 600, 1280 × 720, 1920 × 1080 and rem scaling for 125 %/150 %; tooltip and accessible-name presence; Escape and focus return; delete flow; theme switch persisted.
- Existing tests that assert old behaviour are updated, not weakened: `apps/desktop/tests/toast.rs:281-285`, `apps/desktop/tests/workspace.rs:471`.
- Manual with the owner: splash recording, scrim over bright frames, light and dark, long Vietnamese strings. No claim about rendered pixels until the owner has seen the real window.
- Heavy checks run in the background.

## 11. Size and order

Evidence: ten bugs, a new timeline feature, a segment-model rewrite, a theme switch, a toast system, window-state persistence, a probe extension and an icon pipeline: **big, with a risk of huge** (the timeline and the model change touch the core of the app). The release rule proposes a size and version at release time; the owner decides. Suggested order: segment model in `TimeMs` and time unit; tokens, theme and icons; window state and splash; toast and activity log; details data and dialog; layout and responsive collapse; timeline and player (playhead, handles, delete, mute).

## 12. Left to the builder (agent's calls, owner may override)

- Activity log as popover or sheet; exact toast placement offsets.
- Undo window; debounce for window state. (The 5 s default length of a new segment is an owner decision, not a builder's call.)
- Segment name format `Đoạn N`; touching segments allowed; typed overlap is an error.
- A segment ending exactly at the clip end may be under 1 s in Seconds mode.
- Mute persistence (session only), live-scrub throttling, and whether the "Dòng thời gian" title stays.
- `window_state.json` as a separate file.
- Region sizes in the region contract (minimum, default). At 150 % zoom on a 960 × 600 window the sum toolbar 84 + top region 384 (`mod.rs:323`) + timeline 96 + queue 72 = 636 px does not fit: the queue bar is collapsed by default and the details column becomes tabs; the builder computes the exact minimums and the owner reviews them.

## 12b. Decisions from the builder check (agent's calls, owner may override)

- **Invalid typed text** is kept **per source** in the draft state (a text layer next to the `DraftSegment` list), not only in the visible view. Process all validates every source's text layer; to focus the first invalid field it first selects the offending source, then scrolls, focuses and marks the input.
- **Theme setting has three states:** System (default), Light, Dark. If the system theme cannot be read (spike S4) the effective theme is Light and the stored value stays System.
- **Spikes first.** The plan starts with spikes S1–S5 as tasks that may run in parallel with the segment-model and time-unit work (which depend on no spike). Every task that depends on a spike is planned against the spike's answer and its fallback; the splash task is gated behind S1.
- **Splash acceptance.** The hard rule is "no frame shows two windows". On the fallback path a single empty frame is acceptable and is not a failure; the owner is told if a platform needs the fallback.
- **Segments, names, selection and the undo stack are per source.** The `Đoạn N` counter is per source; Undo is available only while that source is selected and the toast is alive.
- **Compatibility.** New `settings.json` fields (`time_unit`, `theme`) use serde defaults, so old files load; no versioned migration; downgrade compatibility is not promised. `window_state.json` is optional on load.
- **Platform verification (owner decision):** macOS is verified by hand on the owner's machine. Windows and Linux are verified by **GitHub Actions runners** (`windows-latest`, `ubuntu-latest`), used as much as possible: spikes S1 and S2 and the splash/window-state checks run as CI jobs that start the real app, record the screen (for example with `ffmpeg` screen capture on a virtual or real desktop) and check automatically that no sampled frame shows both windows and that bounds restore after a restart. Linux needs a virtual display (Xvfb) and, for Wayland, a headless compositor `[verify: feasibility on the runner]`. CI can prove window counts, bounds and frame sequences; it cannot judge how the UI looks, so appearance on Windows and Linux stays unverified until the owner sees it (the release notes say so). CI jobs stay under 10 minutes and are traced in the background (owner feedback in memory).
- **Zoom tests** set the window's rem size directly; there is no user-facing UI-scale option and none is added.

## 13. Not verified

- All `[verify]` items (spikes S1–S4, tooltip behaviour on keyboard focus).
- Bug 3's cause is inferred from the code, not from a rendered window.
- The exact assertions of the existing tests listed under Bugs 3 and 4 were not read line by line.
- Rendered appearance: only the owner has seen the HTML mockups, which use simple inline SVG, not Phosphor.
