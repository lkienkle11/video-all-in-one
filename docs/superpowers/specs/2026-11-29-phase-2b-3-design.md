# Design: Phase 2b + Phase 3 in one release (plain wording, sound, uninstall, splash)

**Tóm tắt (tiếng Việt):** Chủ dự án muốn làm xong Phase 2b (lời văn dễ hiểu) và toàn bộ Phase 3 (âm thanh, gỡ cài đặt, splash window) trong một nhánh, một bản phát hành, và để tester kiểm tra một lần cho tất cả. Rủi ro lớn nhất là lỗi mất tiếng chưa rõ nguyên nhân và chưa ai tái hiện được; một vòng test có thể không đủ nếu nguyên nhân nằm ở thiết bị âm thanh thật. Vì vậy bản này thêm kiểm tra tự động trên CI và log chẩn đoán trong bản dev để một vòng test cho ra bằng chứng dù sửa chưa đủ.

Status: approved by the owner on 2026-11-29 ("t duyệt" after the open questions were answered, then "next"). Builder check: read by the author as the builder (no worker was delegated; delegation needs an approved table).

## Intent and why

Customers and testers need an app that works like a normal app. Phase 1 (install) and Phase 2 (usable) are released (v0.2.0, v0.3.0). What is left: wording full of programmer terms, no sound in preview on production installs, no uninstall path on macOS and no way to delete user data anywhere, and no sign that the app is starting (the owner saw more than 5 s to open). The owner wants all of it in one release and one tester round.

Success: on the four clean machines (macOS Apple silicon, macOS Intel, Windows 11, Ubuntu 22.04) testers hear sound while previewing, read every screen without meeting a programmer term, uninstall the app and optionally its data, and see a start-up window while the app opens.

## Goals, non-goals, anti-goals

Goals: the four items above, one branch `fix/phase-2b-3-wording-sound-uninstall`, one release, one tester round.

Non-goals: URL download (Sprint 3), a visual timeline, paid code signing or notarization, a "keep the old version until the new one has started" rollback.

Anti-goals: claiming sound is fixed without a tester hearing it; applying new wording before the owner approves the table; deleting user data without a clear confirmation; a splash that is claimed to fix a delay it cannot reach.

## Constraints

- Stack is locked: Rust and GPUI, no WebView; tools bundled; self-written updater.
- Owner rules: no outward action (push, merge, tag, delete) without permission; commit bodies with the four sections and no AI attribution; heavy checks in the background; the free SSD must stay above 150 GB (use runners for large downloads).
- Existing Phase 2b gate stays: the before/after wording table is shown to the owner and nothing is applied before approval (plan Task 2b.1 Step 2).
- Release number is proposed after the size rating, as the release rule requires; not chosen here.

## Approaches considered

**A. Ship in sequence with a gate each (plan as written):** wording, then sound diagnosis, stop for a report, then fixes. Safest, but needs several owner round-trips and one tester round per cause. Rejected: the owner asked for one round.

**B. One branch, ordered by risk, with evidence built in (recommended):** do the certain work first (wording, uninstall, splash), run the sound diagnosis in parallel as automated checks plus diagnostics, and put every fix we can justify from evidence into the same release. If the one tester round shows sound is still broken, the evidence it returns (log) decides a patch release.

**C. Hold the release until sound is reproduced on all four machines:** gives certainty but blocks everything else for an unknown time and needs a speaker on a Windows and an Ubuntu machine that only testers have. Rejected.

Chosen by the author because the owner gave no preference ("release everything, test all at once"); the owner can change it.

## Design

### 1. Plain wording (Phase 2b)
As plan Tasks 2b.1 and 2b.2: a table of every `Text` key with current and proposed English and Vietnamese, guesses marked, owner approves, then apply and add banned-term tests (`BANNED_TERMS_EN`, `BANNED_TERMS_VI`). New texts written for items 2 to 4 below are written in plain language from the start and checked by the same tests.

### 2. Sound (Phase 3, plan Task 3.1 and 3.2)
Facts read from the code: the app opens libmpv with real audio (`MpvPlayer::new`, no `ao` option), `vo=libmpv`, started paused; the spike heard sound with Homebrew libmpv. Our libmpv recipe builds FFmpeg with `--disable-autodetect` and enables only the platform audio output (CoreAudio on macOS, ALSA and PulseAudio on Ubuntu). The cause is not found; every hypothesis is unconfirmed.
- Add `cargo xtask check-libmpv-audio --dir <libmpv folder> --fixture <file>` (plan Task 3.1): loads a fixture with an audio track through the packaged libmpv with `ao=null` so no speaker is needed, and fails if no audio decoder or resampler works. Run it in CI on every OS for the packaged libmpv. This finds decoder-level causes without a tester.
- Add mpv log capture to the app's log (audio device opened, chosen `ao`, audio codec, audio params) and include it in "Copy details", so one tester round returns evidence for device-level causes.
- Fix what the evidence shows. If the evidence shows nothing before the tag, ship the diagnostics, say so in the release notes and handoff, and plan a patch. This outcome is accepted as a risk, not hidden.

### 3. Uninstall (plan Task 3.2b)
Current state: Windows has an NSIS uninstaller; Ubuntu removes through `apt remove`; macOS has none; no platform offers to delete user data. Author's call: a Settings entry "Uninstall" with plain-language confirmation and a separate checkbox "Also delete my settings and job history" (off by default).
- Windows: start the existing `uninstall.exe` (data deletion is done by the app before it exits, or by an NSIS option).
- macOS: move the app bundle to the Trash after the app quits; optionally delete `~/Library/Application Support/app.videoallinone`.
- Ubuntu: run the existing `pkexec` + apt flow to remove the package; optionally delete the data folder.
- Deleting data goes through one path-guard function (only the app's own data folder, never a parent or a symlink target) with tests, per the security rule.
- A short guide for manual uninstall in `docs/` for each OS.

### 4. Splash window (plan Task 3.2b)
A small window without a title bar, product name and version over a picture, shown first and closed when the main window is ready, but never before it has been visible for 1 second (owner's decision, 2026-11-29: a splash that flashes for half a second looks like a glitch). The minimum is counted from the moment the splash is shown; if start-up takes longer than 1 second, it closes as soon as the main window is ready. The 1 second is a named constant with a test (a fast start waits for the rest of the second; a slow start adds no wait). Limit, stated plainly: it runs inside the app, so it cannot cover time the operating system spends before `main` (the suspected cause of the more than 5 s opening on the owner's Mac; the in-app part measured 0.2 to 0.5 s). Therefore the plan keeps its measurement step: time a double-click start on a real machine first. If the delay is before `main`, the splash still ships (the owner asked for it) but the handoff says it does not fix that delay.

### 5. Testing and release
One checklist in `docs/testing/clean-machine-checklist.md` for the four machines: sound, wording read-through, uninstall (with and without data), splash, plus the open Phase 1 and Phase 2 rows that nobody has run yet. Dev build to testers first, production after.

## Left to the builder

File and module placement (`structure-codebase`), exact splash picture, banned-term lists (decided by the approved table), the CI job layout for the audio check, and the exact NSIS and Ubuntu removal commands (verified in CI as install then uninstall).

## Risks to know

1. Sound may need a second round if the cause is on a real audio device; the diagnostics are there to make that second round short.
2. One tester round carries Phases 1, 2, 2b and 3 rows at once; a failure in one area should not block the others (testers report per row).
3. Uninstall with data deletion is destructive; it is behind a confirmation and a path guard.
4. Three earlier items are still not done by anyone: the ruleset "protect release tags" is still disabled (owner), and no tester has run the Phase 1 and 2 checklists.
