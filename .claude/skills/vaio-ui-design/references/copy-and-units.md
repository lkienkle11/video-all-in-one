# Copy, units and information choice

The owner's recurring point: users are **ordinary people and technical people at once**. Every visible word and
number must earn its place, and technical detail must be one click away, not in the user's face.

## Four questions before showing any text or value

1. Does it change a decision or an action the user takes now? If not, hide it (or move it to details).
2. Would a non-technical user understand it without help? If not, translate it or move it to details.
3. Does the surrounding layout already say it? Then do not repeat it.
4. Is it shown once? (The v0.4.0 panel showed "Audio: 2 channels" three times and "1280 × 720 pixels".)

## Rules (GPUI guide applies; these add or sharpen)

- **Context carries context.** Under a "Details" heading use `Duration`, not `Video duration`. A heading that
  repeats its panel's name is removed.
- **Numbers carry their unit once, short.** `1280 × 720`, `30 fps`, `48.2 MB`. Do not write "pixels" or
  "points". Use a non-breaking space between number and unit; never split `250 / W` across lines.
- **Names, not formats.** Show "MP4", not `mov,mp4,m4a,3gp,3g2,mj2`. Raw tool output belongs only in the details
  dialog, behind a copy button.
- **Sentence case.** Labels, buttons, menu items and short states have no final period; full sentences do.
- **Buttons are verbs** naming the result: `Export`, `Add files…`. A trailing `…` means more input or a dialog follows.
- **Errors say what happened and what to do next.** `Couldn't create the save folder. Choose another folder.`
- **Plain words for options.** "Fast" / "Accurate" need a one-line meaning shown **only for the selected option**
  ("Fast keeps the original quality, cuts may be a moment off"), not as a permanent paragraph for both.
- **Vietnamese** is written as Vietnamese, not translated word-for-word: short everyday words, no calques
  (`Xuất`, not `Thực hiện xuất`). The same term for the same object in toolbar, menu, dialog, toast and docs
  (keep a small lexicon: Tệp / Đoạn / Xuất / Xử lý tất cả). Check width: Vietnamese expands; test long strings.
- Verified rendering: put Vietnamese examples with diacritics through a long-text test at the minimum window.

## The time-unit setting (Bug 6)

Owner request: Settings → under *Language* add **Smallest time unit** with two options, **Seconds** (Giây) and
**Milliseconds** (Mili giây).

| Aspect | Seconds mode (**default**, proposal) | Milliseconds mode |
| --- | --- | --- |
| Display of start, end, playhead | `HH:MM:SS` (no `.mmm`) | `HH:MM:SS.mmm` (unchanged from v0.4.0) |
| Parsing what the user types | accepts `S`, `MM:SS`, `HH:MM:SS`; rejects fractions | accepts the above plus `.mmm` |
| Validation of **typed** input | whole seconds only; `end > start`; `end ≤ floor(duration)` | as today |
| Validation of **stored** endpoints (load, "Take from preview", save) | milliseconds: `start < end ≤ duration`; sub-second and fractional endpoints are valid and are **not** rejected for being fractional | same |
| Nudge / step | 1 s | 1 ms or the existing step |
| "Take from preview" button | start: rounds **down** to the second; end: rounds **up** to the next second, but never beyond the clip: if that would exceed the duration the **exact** value is kept (shown as the floor, e.g. `00:00:52` for 52.700 s) | exact |
| Stored value | **always milliseconds** | **always milliseconds** |

- The unit is a **view and validation setting**, never a data format. Switching it must not alter saved segments.
- In Seconds mode a segment whose stored end is 52.367 s displays `00:00:52`; the stored value changes only when
  the user edits that field.
- Validation compares **stored** milliseconds with the real duration, so the end of a 52.700 s clip is reachable with
  "Take from preview" even though typed values must be whole seconds ≤ `floor(duration)`.
- A saved segment shorter than one second (for example 5.200–5.600 s) is valid: it displays as `00:00:05 – 00:00:05` with a
  `< 1 s` hint, and a manual edit in Seconds mode must make it at least 1 s.
- Required test cases: end of a fractional-length clip, a sub-second segment, switching units back and forth with no
  change to stored values.
- Playback position text and segment lists follow the same setting. Export results use real stored values.
- Add copy for the setting in both languages; helper text only for the chosen option.
- Mockup (fake logic) must show both modes live, including a validation error for a fraction in Seconds mode.

## Details dialog contents (Bug 9)

Button label `Video details…` (full width, default variant, opens a dialog). Sections:

| Section | Rows |
| --- | --- |
| File | name, folder, size, format as a human name |
| Video | codec, resolution `W × H`, frame rate, bitrate, duration |
| Audio | one row **per track**: codec, channels as "Stereo" / "Mono" / "5.1", sample rate; "No audio" if none |
| Actions | Copy details (for support), Close |

If a file has three audio tracks, the panel may show "3 audio tracks" **once**; the per-track rows live here.
Never print the same line three times.

## Review: copy checklist

- No label wraps or clips at the minimum window; Vietnamese and English both fit.
- No "please", "successfully", "Are you sure…", exclamation marks in routine messages.
- Terms match the lexicon; same verb for the same action everywhere.
- Every error has a recovery hint; every empty state has a next action.
