# Controls and layout

Applies on top of the GPUI Design Guides (Layout patterns, Components, Interaction states). Read those too.

## Current structure (v0.4.0, `apps/desktop/src/ui/workspace/`)

A toolbar (Add files, Settings), three columns (video list, preview, details with segments and export), a
timeline strip, and an export list. The minimum window is `MIN_WINDOW_WIDTH_PX × MIN_WINDOW_HEIGHT_PX`
(960 × 600 in `window_options.rs`). The customer screenshots show content **clipped even near that minimum**
(the segment row loses its "Delete", the export column is cut off), so the minimum is not honoured by the layout.

## Region contract (do this for every region before drawing it)

| Region | Minimum at which its task still works | Comfortable default | How it gives up space |
| --- | --- | --- | --- |
| Source list | ~200 px, names truncate with tooltip | ~260 px | narrows to min, then collapses to a thumbnails-only rail |
| Preview | 16:9 at ≥ 360 px wide | takes the surplus | letterboxes, never crops controls |
| Details / segments / export | ~300 px | ~360 px | becomes a tabbed or stacked panel; scrolls inside |
| Timeline | ≥ 96 px tall | ~140 px | handles and labels simplify, never overlap |
| Export list | collapsed to a status line | expandable | stays collapsible; never covers the timeline |

Define for each: minimum, default, surplus policy. Persist user-resized splits and clamp restored values to the
current window.

## Collapse order when the window narrows (always in this order)

0. **Resizable regions shrink to their documented minimum first** (the GPUI guide's order: preserve the primary task, let
   regions reach their minimum, then collapse).
1. Toolbar labels drop; icon-only + tooltip remain. The region's primary action and every destructive or unfamiliar
   command **keep their label** at every width (move them into a menu before removing the label).
2. Secondary metadata (file size, codec) hides; it stays in the "Video details…" dialog.
3. The details column turns into a tab strip or sheet; the segment editor keeps priority.
4. The source list becomes a rail.
5. Low-frequency actions move into a visible menu.
6. Only then scroll — and only the region whose content actually overflows. Never scroll the whole window.

A hidden action must stay reachable (menu, shortcut, or another panel). Test at 960 × 600, 1280 × 720, 1920 × 1080,
and at 125 % / 150 % zoom.

## No clipping (the most reported defect class)

- Text and controls that can exceed their column use `min_w_0()` and either truncate (single line) or wrap.
- Rows that hold several controls use wrap or priority: label shrinks first, fixed controls (icon buttons) never
  shrink, trailing action keeps a fixed lane. A trailing "Delete" must never be pushed outside.
- Two-column option groups (radio pairs such as Fast / Accurate, Split / Merge) **stack to one column** when a
  column is narrower than its longest label.
- An outward focus ring is clipped by an `overflow` ancestor: give the ring clearance or restructure.
- Check with bounds, not a glance: compare content width to container width at the minimum window.

## Alignment spines (screenshot Bug 3)

- Each level of the window has one content inset and one set of spines. The empty-state text, the section title
  above it and the footer share the same left edge.
- A region never draws over its neighbour. The "Export list" bar is a separate row below the timeline, with its own
  height. If two things overlap at the minimum height, the layout is wrong, not the text.
- **The empty timeline is plain** (owner decision 2026-12-07, after seeing a mockup that put a message in it): only the
  track surface, same height and position as when segments exist, flush under the time ruler, with **nothing inside**: no
  text, no icon, no bordered inner box. This overrides "Empty states" below for the timeline only.
- A grey placeholder block is the *region*; any text inside a region that does show one is centred or follows the
  region's inset. It must not be half in and half out.
- Equal gaps are equal to the rendered pixel; measure resolved bounds, not eyes.

## Buttons

Variants by meaning (GPUI guide): primary = the one default commit of an area (Export); default for ordinary
actions; outline for visible but quiet; ghost for toolbar and inline; `danger` for destructive commits.
Follow `icons.md` for icon-only, icon + label and tooltip rules. States for every control: rest, hover, pressed,
focus-visible, selected, disabled, loading, error. Disabled has no hover or press reaction.
Keep the pair readable: **Export** (the default commit: primary, icon + label) and **Process all** (default, icon + label)
sit together with the icon on the left. In the empty state, **Add files…** is a *default* Button (an ordinary Add command is not
primary, per the GPUI guide).

Toolbar (proposal): Add files… (icon + label, default) · divider · Settings… (icon-only; tooltip and accessible name
"Settings…" because it opens a dialog, right-aligned).
Player: Play/Pause icon toggle, current time, slider, duration, volume icon.

## Text inputs, paths and file names (Bug 7)

- Label above the field, field full width of its column. Never put "Save folder" and "File name" side by side
  when each gets less than ~220 px.
- Folder field: full path with **middle ellipsis** so the end (the folder name) stays visible; a tooltip shows the
  full path; a "Choose folder" icon button sits **inside the field's trailing end** or directly beside it on its own row.
- File name: ends with the extension visible; if truncated, tooltip with the full name. Offer "reveal in folder"
  after export, not a long path string.
- Allow selecting and copying the full value. Long values never force the user to arrow-key scroll.
- Validate near the field; keep what the user typed.

## Details panel and the "Video details…" dialog (Bug 9)

Show in the panel only what changes a decision: duration, resolution (`1280 × 720`, no word "pixels"), frame rate,
file size, and audio **only** when it matters (no audio, or several tracks). Everything else moves to a dialog opened by
a **full-width default Button** `Video details…` (the trailing ellipsis stays: it opens a dialog, as the GPUI guide requires).
The dialog groups: File (name, path, container shown as a human name like "MP4", not `mov,mp4,m4a,3gp,3g2,mj2`),
Video (codec, resolution, fps, bitrate), Audio (one row per track: codec, channels, rate), with a copy button.
See `copy-and-units.md`.

## Window state (Bug 2)

- Persist in the settings store: position, size, **maximised** flag, and the display it was on. Restore on start.
- Clamp on restore: if the saved display is gone or the rect is off-screen or larger than the display, fall back
  to a centred default (~ 70 % of the display's usable size, not below the minimum).
- First run: centred default, never maximised unless the OS decides.
- Save on resize/move end (debounce ~ 500 ms) and on close; never save while minimised. Fullscreen is not restored.
- `[verify]` GPUI 0.11 API for reading bounds and the maximised state (`WindowBounds::{Windowed, Maximized,
  Fullscreen}` exist in `WindowOptions`; confirm how to observe changes and how to open directly maximised).

## Dialogs and settings

- Use a dialog only for a focused decision or short form. Title names the decision; actions are `Cancel` and the
  result verb (GPUI guide). Escape closes the top layer; focus returns to the trigger.
- Backdrop strength: see `feedback.md` (Bug 10).
- Settings: grouped sections with a visible label; immediate settings use `Switch`/`Radio`; add **Smallest time
  unit: Seconds / Milliseconds** under Language (`copy-and-units.md`). Helper text appears only for the selected
  option, not permanently for both (the "Fast mode keeps…" paragraph taking space for ever is clutter).

## Timeline interactions (owner decisions 2026-12-07, from testing the mockup)

- **Playhead.** The small head at the top of the playhead is a drag handle (hit area at least 24 × 24 px, `grab` cursor).
  Dragging the head or the line scrubs the preview and time readout live and never creates or edits a segment. Keyboard:
  focusable slider with an accessible name, Left/Right 1 s, Shift 10 s, clamped to the clip.
- **Segment handles** only edit that segment in place (list row updates, no new row). Dragging empty track space or
  `Thêm đoạn` (at the playhead, 5 s, clamped) creates a segment. Segments never overlap: a handle stops at the neighbour;
  creating over one is refused with an inline hint. The list is always the exact mirror of the timeline.
- **Delete by keyboard.** Backspace or Delete targets the selected segment, otherwise the one under the playhead; none:
  a small hint, nothing deleted. It opens the confirmation `Xóa đoạn "<name>"?` (time range shown, `Hủy` focused first,
  `Xóa` keeps its label, Escape cancels), then offers `Hoàn tác`. The shortcut is ignored while a text field has focus
  or another dialog is open. The row's `Xóa đoạn` button uses the same confirmation. `[verify]` how the GPUI action
  and key context keep the shortcut away from focused inputs.

## Empty states

Teach the next action and look finished: a Phosphor *duotone* icon, one sentence, one main action as a default Button
("Add files…"), centred inside the region. No "Nothing here." Empty regions keep their final size so the layout
does not jump when content arrives.
