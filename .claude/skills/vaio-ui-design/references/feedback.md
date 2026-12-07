# Feedback: toast, dialog scrim, splash, errors

## Toast (Bug 4)

### What was wrong (verified in source, `gpui-component 0.11.0`, `src/notification.rs`)

| Symptom the customer saw | Cause |
| --- | --- |
| The error toast never closed | `apps/desktop/src/ui/toast.rs` sets `autohide(false)` for Warning and Error (`autohides()` is true only for Info and Success) |
| The X appears only on hover | the library draws the close button with `.invisible()` and `.group_hover(...)` makes it visible |
| No countdown | the library has none; auto-hide uses a fixed `Duration::from_secs(5)` in `push` and cannot be configured per toast |

So the stock `Notification` as shipped lacks what the owner asked for. The library does expose custom `content` and a
programmatic `dismiss`, but the hover-only close and the fixed 5 s timeout sit in the component itself, so **the app owns
its toast** (an app-level overlay stack): a design choice that follows from the requirement. Keep the library's good
ideas: top-right placement, replace-by-id grouping, a stable accessibility label.

### Anatomy

```
┌──────────────────────────────────────────┐
│ [level icon]  Title (names the object)  [×] │   × is always visible, 24 px hit target
│               Message / next step          │
│               [ Action ]   (optional)       │
│▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░░░░░░░░░░░░░│   countdown bar, 2–3 px, bottom edge
└──────────────────────────────────────────┘
```

- **Level icon** differs by shape per level (info, success, warning, error), tinted by the status role; level is
  never told by colour alone.
- **Title** names what happened and to what (`Couldn't export "League of Legends 08-02.mp4"`); **message** gives the
  reason and the next step. No "successfully", no "Error:" prefix. Full sentences end with a period.
- **Close button** is a ghost icon button, **always visible**, with a visible focus ring, reachable by keyboard,
  accessible name "Close". It never steals focus when the toast appears.
- **Countdown bar** at the bottom edge shows the time remaining. It drains with **linear** easing (a timer is a
  literal quantity; do not ease it), fill = status role for that level, track = a faint tint.
- **Width** ≈ 360–420 px, max two lines of message before wrapping, `raised` surface, popover elevation, radius
  from the theme tier. Top-right, 16 px from the window edges, stack gap 8 px.

### Behaviour

| Rule | Value (proposal; tune in mockup) |
| --- | --- |
| Every toast auto-dismisses and shows its countdown | yes, including warning and error |
| Duration | `clamp(4 s, 2 s + 0.06 s × characters, 10 s)`; info/success floor 4 s; warning floor 6 s; error floor 8 s |
| Pause | countdown **pauses** while the pointer is over the toast or any of its controls has keyboard focus; resumes on leave/blur with the remaining time |
| Toast with an action (Undo, Open folder) | does not close before 10 s; pauses the same way |
| Click the toast body | no dismissal by accident; only the × (or the action) dismisses |
| Esc | dismisses the focused toast |
| Stacking | at most 3 visible; same-kind events are **grouped by id** (one toast, "3 exports failed"). When a 4th arrives, the oldest **plain info/success** toast that is **not hovered or keyboard-focused** leaves first. An action toast, an error, a warning and any hovered or focused toast are **never evicted before their timer ends**. If there is **no eligible candidate** (for example three plain warnings), the newcomer **waits in a queue** and appears when a slot frees |
| Where a closed or expired toast is still findable | every toast is also appended to an **activity log** (status-bar button, last ~50 entries, with time and level). Job errors additionally stay on their job row. Errors with no job (for example a rejected source file at import) live only in the activity log, so the log is mandatory |
| Enter / exit | enter 200 ms (fade + 8 px slide), exit 150 ms; reduced motion: fade only |
| Screen readers | errors announce assertively (`role=alert` equivalent), others politely `[verify: GPUI accessibility API]` |

Why errors also auto-close: the owner's requirement. The risk (a user misses an error) is covered by the **activity log**
(and the job row when the error belongs to a job), so closing or timing out a toast never loses information. Never use a toast for something the user must decide; use a dialog.

### Don't

- Toast for something already visible in the UI (a saved state, a finished obvious action).
- Stack ten toasts, or reuse the same toast for different meanings.
- Put critical, irreversible choices in a toast.

## Dialog and scrim (Bug 10)

- The backdrop must make the dialog obviously the topmost layer. **Scrim alpha ≥ 0.5 on light, ≥ 0.6 on dark**
  (proposal); the content behind should drop to roughly half its contrast. Verify by looking at the dialog over a
  bright preview frame and over a dark one, in both themes. If you cannot tell at a glance which layer is active,
  the scrim is too pale.
- Scrim is a theme role (`scrim`), not an inline colour. Fade in 150 ms, out 120 ms.
- Elevation: the dialog is the strongest shadow in the window; nothing else uses it.
- Width by decision: short confirm ≈ 400 px, form ≈ 480–560 px, dense info (Video details) ≈ 560–640 px, never
  wider than the window minus margins. Title = decision; actions = Cancel + verb; destructive result in `danger`.
- Escape closes, focus returns to the trigger, background is not clickable-through, scroll inside the dialog only.
- Do not open a dialog to say something a toast or inline text can say.

## Splash and start-up (Bug 1)

Owner decision (2026-11-29): the splash stays at least 1 second. The v0.4.0 code (`splash.rs`, `main.rs`
`finish_start`) opens the main window as soon as the data is ready and keeps the splash for the *rest of the
second*, so on a fast start both are visible together. Correct sequence:

Distinguish *preparation* (no window, invisible) from *visibility* (what the user sees). One sequence only:

1. **t = 0** open the splash (icon, name, version, status "Starting…"). Start the hold timer when it has painted.
2. **Preparation** (opening the app data on a background thread) may start at t = 0; it creates no window.
   **Visibility:** the splash is **alone** on screen for the whole hold (≥ 1.0 s). The main window is **not** created yet.
3. **After the hold *and* when preparation is done:** create the main window.
4. **Visibility handoff.** Goal: **no frame on screen ever shows both windows**, and no gap with neither. Two candidate
   mechanisms, to be chosen by a spike: (a) create the main window hidden or off-screen, wait until it has presented its first
   frame, then show it and close the splash in the same step; (b) if (a) is impossible on a platform, show the main window
   over the splash at the splash's own position and size and close the splash on its first presented frame.
   `[verify: how to create a hidden window, detect the first presented frame, and order the two windows in GPUI 0.11 on
   Windows, macOS and Linux]`. No fade.
5. If start-up takes longer than the hold, the splash stays until step 4; show a quiet progress hint after 3 s.
6. Never show the splash on a reopen from the Dock/taskbar; never show it twice.
7. Failure: the startup-error window replaces the splash; the splash is removed first.
8. **Required check, frame by frame** (screen recording, not a glance): a fast start (data ready before the hold ends),
   a slow start (data ready after 3 s), and a failed start. In none of them may two windows appear in the same frame.

Trade-off to tell the owner: a fixed 1 s hold adds up to 1 s to a fast start. That is the owner's choice.
Visual: calm, committed look (accent-soft wash or duotone icon over `background`), 420 × 240 or larger, no title bar,
centred on the display the app will open on.

## Error and empty states

- Errors name the problem and the recovery: `Couldn't create the save folder. Choose another folder or check its
  permissions.` Never a code alone, never "Something went wrong".
- Inline errors sit next to the field; background failures live in the job row; toasts only announce them.
- Loading uses a skeleton only when the shape is known and the wait is real; otherwise a determinate bar or none.
- First-run and finished-export moments may spend the one allowed celebration (a duotone icon and a soft accent
  wash). Routine saves just feel certain.
