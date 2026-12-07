# UI review checklist (run every item against the real window)

Combines the GPUI Design Review and Accessibility checklists with this product's rules. Mark each item
pass / fail / not applicable, and say what you could **not** judge (for example "no rendered image seen").

## 1. Task and hierarchy
- [ ] A new user can name the screen's purpose, primary action and next step within 5 seconds.
- [ ] One focal point per region; strong colour, bold type and primary Buttons are scarce.
- [ ] Hide the accent in your head: the structure alone still shows the task, the selection and the result.
- [ ] Nothing exists only because the backend can do it (every action has object, state, scope, result).

## 2. Look and feel (the "alive" test)
- [ ] The palette is the committed one from the theme tokens; panels use the second neutral layer; not black on white.
- [ ] Frequent, well-known commands are icons (+ tooltip); the region's primary action and every destructive or
      unfamiliar command keep a label; one icon family; weights used by rule.
- [ ] Empty, first-run and finished-export states look finished (duotone icon, one sentence, one action).
- [ ] Hover, pressed, selected, focus, disabled, loading, error are all visibly different and consistent.

## 3. Structure and responsiveness
- [ ] Opened at the minimum window (960 × 600), 1280 × 720, 1920 × 1080, and 125 % / 150 % zoom: nothing clipped,
      overlapped or unreachable; only the overflowing region scrolls.
- [ ] Collapse order followed; every hidden action still has a path.
- [ ] Peers share alignment spines; equal gaps equal to the pixel (measured, not eyeballed).
- [ ] No fixed `px(...)` in layout except documented physical boundaries.
- [ ] Window size, position and maximised state restore, and are clamped to the displays.

## 4. Inputs and information
- [ ] Folder path field: full width, middle ellipsis (the end stays visible), tooltip with the full path.
- [ ] File-name field: full width, extension always visible, tooltip with the full name when truncated.
- [ ] Only decision-relevant information is shown; the rest is in "Video details…". Nothing is repeated.
- [ ] Time shows and validates in the chosen unit (seconds by default); stored in ms.
- [ ] Copy follows `copy-and-units.md`; Vietnamese and English both fit.

## 5. Feedback and overlays
- [ ] Toast: auto-dismiss with a countdown bar, pauses on hover/focus, × always visible, grouped by id, ≤ 3 stacked;
      an action toast or error is never evicted before its timer; every toast is also in the activity log.
- [ ] Every error also lives somewhere persistent (activity log, plus the job row for job errors), not only in a toast.
- [ ] Dialog scrim is clearly visible over bright and dark frames in both themes; Escape closes the top layer;
      focus returns to the trigger.
- [ ] Splash: shown alone ≥ 1 s, then main window; splash removed the instant the main window is presented;
      never two windows together.

## 6. Accessibility
- [ ] Everything reachable and operable by keyboard; logical focus order; focus visible, never clipped.
- [ ] Icon-only controls have accessible names and tooltips; tooltips do not carry essential text alone.
- [ ] Contrast checked with `contrast.py` for every pair in both themes (text 4.5:1, large/controls 3:1).
- [ ] Status is never colour-only; reduced motion respected; hit targets comfortable in dense layouts.

## 7. Evidence
- [ ] Verified in a real window with real content (not only a screenshot or the HTML mockup).
- [ ] Failure, long text, small window, light and dark were each exercised.
- [ ] Anything not verifiable here is listed with `[verify]` and an owner.

## Regression list: the 10 customer bugs

Re-check each after any UI change: (1) splash/main overlap · (2) window size not restored · (3) misaligned empty
state/footer overlap · (4) toast (autoclose, X, countdown) · (5) text-only buttons · (6) time unit setting ·
(7) narrow path/name inputs · (8) layout when window shrinks · (9) redundant details / details dialog ·
(10) scrim strength.
