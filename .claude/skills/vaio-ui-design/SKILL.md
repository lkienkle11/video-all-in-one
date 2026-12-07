---
name: vaio-ui-design
description: Use when designing, redesigning, mocking up, building or reviewing any screen, control, icon, colour, toast, dialog, splash, window behaviour or UI copy of the Video All-in-One GPUI desktop app, or when a customer reports the UI as plain, text-only, cramped, ugly or inconsistent.
---

# Video All-in-One UI design

The UI of v0.4.0 was reported by customers as text-only, grey, cramped, clipped when the window shrinks, and
careless in small details (toast, dialog, splash, units). This skill is the design brief that stops that. It is
self-contained: it distils four sources (see `references/sources.md`) and adds what this product needs.

## Authority order (when rules conflict)

1. **The owner's written decisions** in `docs/` and in the current bug report (the 10 bugs below).
2. **This skill.**
3. **GPUI Kit Design Guides** (`gpui-kit-design-guides` skill): the floor for native behaviour, tokens, state,
   keyboard, overlays, copy. This skill goes beyond it only where the table "Where we go beyond" says so.
4. **Generic web design advice** (impeccable, taste-skill): method and taste only. Never copy web mechanics
   (CSS, Tailwind, HTML tooling, browser shots) into GPUI.

If a rule here would break keyboard access, contrast, or a GPUI lifecycle constraint, the rule loses.

## Design thesis

**Native, precise, and alive.** A video tool is used for long sessions on top of big pictures, so the chrome
stays calm and the content leads. "Alive" comes from four things, not from decoration:

1. A **committed palette** (one confident accent, tinted neutrals, a second neutral layer for panels), not black on white.
2. **Icons that carry meaning**, one family, with text only where text decides (primary actions, uncommon commands).
3. **Responsive structure** that never clips: every region has a minimum, a default and a way to give up space.
4. **Small moments of feedback** (hover, press, toast countdown, selection) that are fast, consistent and honest.

Restraint rule: emphasis is a budget. One focal point per region. Strong colour only on the primary action,
the current selection and real state. If everything is coloured, nothing is.

## Where we go beyond the GPUI Design Guides (explicit, owner-approved)

| GPUI guide says | This product does | Why |
| --- | --- | --- |
| Tooltip only for unfamiliar symbols; recognisable commands need only an accessible name | **Every icon-only button has an accessible name AND a hover tooltip** (name + shortcut) | Owner's Bug 5: icon + tooltip is the wanted pattern |
| Quiet, near-neutral surfaces | **A committed accent palette** defined as theme tokens (`references/color.md`) | Owner's complaint: black-and-white, lifeless |
| (the guide does not prescribe a toast; the library `Notification` ships a hover-only close and a fixed 5 s timeout, no countdown) | **App-owned toast** with auto-dismiss, always-visible close, countdown bar | Owner's Bug 4; the stock component lacks it (`references/feedback.md`) |
| Primary emphasis = `primary`, focus = `ring` | Our **accent maps to GPUI `primary` / `primary_hover` / `primary_active` / `primary_foreground`**, focus to `ring`, progress to `progress_bar`. GPUI `accent` stays the hover surface of menu and list items | Avoids recolouring ordinary hovers (`references/color.md`) |
| Ellipsis on dialog triggers; primary only for the default commit | **Kept as the guide says**: `…` on every dialog trigger; Add-files is a default Button, Export is the primary | No departure |
| No raw colours at call sites | Same rule kept. New roles (accent, accent-soft, scrim, timeline) are added to the **theme/token layer**, never inline | Keeps light/dark and re-theming possible |
| One icon family | Kept: Phosphor for UI glyphs. Brand logos and file-type icons are *data* (their colours are the content) and are the only exception | Logos must look like the real brand |

Everything the guide says that is not listed here still applies (state coverage, alignment spines, density
tiers, overlays and Escape, `rem` scale, sentence case, Cancel/verb dialogs, accessibility checklist).

## Process for any UI task

1. **State the task** in one line: user, object, primary action, keyboard path, states (empty, loading, error, long text, small window).
2. **Pick the mode:** this app is *Operate* (a tool): ambition appears as precision and restraint; delight is concentrated at moments (first run, finished export, recovery).
3. **Mock before build.** Changing a layout, palette or component family starts with an HTML mockup with fake logic that the owner reviews. No GPUI code before the owner has seen it.
4. **Use tokens.** Colours from `cx.theme()` roles, spacing from the scale, sizes from component `Size`. No `px(...)` in layout unless it is a physical boundary (hairline, bitmap, window inset), and say why.
5. **Run `references/review-checklist.md`** before declaring done, including the minimum window size, a long Vietnamese string, light and dark.
6. **Verify in a real window.** A screenshot is not proof; resize, tab through, trigger every state.

## The 10 customer bugs, as permanent rules

| # | Customer symptom (v0.4.0) | Rule that prevents it | Detail |
| --- | --- | --- | --- |
| 1 | Splash and main window show together | One sequence: the splash is shown **alone** for ≥ 1 s; data may be prepared in the background meanwhile (no window); the main window is created only after the hold **and** when ready; the splash is removed the instant the main window has presented. Never two windows visible | `feedback.md` |
| 2 | Main window always opens at one fixed size | Persist size, position and maximised state; restore and clamp to the current displays; first run gets a sensible default | `controls-and-layout.md` |
| 3 | Empty state misaligned with a dark bar above; footer overlaps | One shared inset and alignment spine per level; no region draws over its neighbour; the **empty timeline is plain** (no text or inner box); check bounds, not a glance | `controls-and-layout.md` |
| 4 | Toast never closes; X only on hover; no countdown | Auto-dismiss with a visible countdown bar, pause on hover/focus, close button always visible; every toast also goes to an activity log | `feedback.md` |
| 5 | Buttons are all text (Phát, Tạm dừng, Thêm tệp, Cài đặt, Xuất…) | Frequent, well-known commands are icon + tooltip; the region's primary action and every **destructive or unfamiliar** command keep a label (icon + label) | `icons.md`, `controls-and-layout.md` |
| 6 | Milliseconds shown everywhere | Setting "Smallest time unit": Seconds (default) or Milliseconds; storage stays in ms; display, parse and validation follow the setting | `copy-and-units.md` |
| 7 | Path and file-name inputs too narrow, text scrolls away | Full-width stacked fields at narrow widths; middle-ellipsis for paths; tooltip with the full value | `controls-and-layout.md` |
| 8 | Controls badly placed when the window shrinks | Defined collapse order per region; minimum window size; never clip | `controls-and-layout.md` |
| 9 | "Audio: 2 channels" three times; "Image … pixels"; raw container list | Show only what changes a decision; move the rest behind a full-width "Video details…" button into a dialog | `copy-and-units.md` |
| 10 | Dialog backdrop so pale that a dialog looks absent | Scrim alpha ≥ 0.5 (light) / ≥ 0.6 (dark), checked by looking at it | `feedback.md` |

## Reference index (load only what the task touches)

| File | Read when |
| --- | --- |
| `references/color.md` | Palette, tokens, surfaces, light/dark, contrast |
| `references/icons.md` | Choosing, adding, sizing or drawing an icon; brand logos; file-type icons |
| `references/controls-and-layout.md` | Toolbar, buttons, inputs, panels, window size, responsive collapse, alignment |
| `references/feedback.md` | Toast, dialog and scrim, splash, empty and error states |
| `references/motion.md` | Any hover, press, transition or animation |
| `references/copy-and-units.md` | Any visible text, the time-unit setting, the details dialog |
| `references/review-checklist.md` | Before saying a UI task is done |
| `references/sources.md` | Where a rule came from, licences, what is unverified |
| `contrast.py` | Checking a colour pair: `python3 contrast.py "oklch(0.78 0.16 40)" "oklch(0.2 0.02 40)"` |

## Honest limits

- GPUI facts marked `[verify]` were not confirmed against 0.11.0 source; confirm the real API before relying on them.
- Palette values and the scrim, countdown and duration numbers are **proposals** to be tuned in the mockup and approved by the owner.
- This skill does not replace looking at the rendered result with the owner.
