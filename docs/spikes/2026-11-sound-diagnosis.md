# Sound diagnosis (Phase 3)

Status: in progress, 2026-11-29. Written by the author of the Phase 2b + 3 branch.

## What is known

- The app opens libmpv with real audio (`MpvPlayer::new`, no `ao` option). The spike heard sound with Homebrew's libmpv. The cause of the missing sound on production installs is **not found**.
- Decoder level, checked on the developer Mac: `cargo xtask libmpv check-audio` against Homebrew's libmpv decodes AAC (codec `aac`, `48000 Hz mono`, output `null`). This is the baseline.
- Decoder level on the packaged libmpv: **not run yet**. `ci.yml` runs the same check on every test runner against the pinned libmpv archives; the first CI run decides. An earlier test (`audio_report_of_a_fixture_with_sound_names_a_decoder`) also runs there.
- Device level (does the audio output open and play on a real speaker): **cannot be checked without a real machine**. Testers use "Copy information for support" in Settings and paste the audio line into their report.

## Hypotheses, none confirmed

1. Our FFmpeg build (`--disable-autodetect`, native decoders only) lacks a decoder or resampler. CI check decides.
2. The platform audio output (CoreAudio, ALSA/PulseAudio, WASAPI via the Windows DLL) fails to open on a real device. Tester report decides.
3. The app's use of libmpv differs from the spike (paused start, `vo=libmpv`). Tester report and a local run of the app decide.

## Next

Push the branch (owner's permission) and read the CI result of the sound check on each OS; then the tester round. If every runner passes and testers still hear nothing, the audio line from "Copy information for support" decides the next patch.
