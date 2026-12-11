# Sources, licences and what is unverified

## Distilled sources

| Source | What was used | Licence / status | How it is included |
| --- | --- | --- | --- |
| **GPUI Kit Design Guides** (`gpui-kit-design-guides`, copy of gpui-kit.com/docs/design-guides.md) | native-first thesis, tokens, spacing scale, state, overlays, copy, checklists | from the gpui-kit project | referenced, never copied; it stays the floor |
| **impeccable** v4.13.1 (github.com/pbakaus/impeccable) | Operate-mode rules, craft floor (contrast, states, banned patterns), colour roles/OKLCH, motion timing, delight "one moment" | Apache-2.0 | installed as knowledge only in `.claude/skills/impeccable/` (scripts, hooks, live files removed); ideas restated here |
| **taste-skill** 2.5.1 (github.com/Leonxlnx/taste-skill, installed as `design-taste-frontend`) | one system, hover/press tokens (150/120/90 ms), icon policy and real-brand-logo sources, anti-slop attitude | MIT | installed as knowledge only (Stop hook, scripts, assets removed) |
| **website-redesign-skill** (github.com/akashsahu0612/website-redesign-skill) | solid CTA colours with hover/active states, 150–300 ms transitions, pre-delivery checklist ideas | **no licence file** | read only, **not copied or installed**; ideas paraphrased |
| Customer bug report v0.4.0 (10 bugs, 18 screenshots) | the permanent rules table | owner | `SKILL.md` |
| Source inspection of `gpui-component 0.11.0` `notification.rs` and `gpui-kit-assets 0.11.0` README | toast limitations, icon embedding costs | Apache-2.0 | facts quoted in `feedback.md`, `icons.md` |

## Web research (2026-12-07) used for numbers and cautions

- Toast durations and behaviour: LogRocket (blog.logrocket.com/ux-design/toast-notifications), Wikimedia Codex toast
  (doc.wikimedia.org/codex/main/components/demos/toast.html: 4 s default, hover pauses), Canva design guidelines
  (canva.dev/docs/apps/design-guidelines/toasts: 5 s default, 10 s max), Chrome developer guidance on persistent
  toasts (keyboard-focusable dismiss, no focus stealing), Red Hat UX accessibility for alerts (auto-dismiss can lose
  the message), Primer accessible notifications (primer.style/accessibility/toasts), Chameleon patterns.
  The searches found **no authoritative source for countdown progress bars**; that part is a design proposal.
- Colour and tokens: impeccable `color-and-contrast` reference (OKLCH, semantic tokens, dark surface steps), WCAG
  thresholds (4.5:1 body, 3:1 large and UI components). Lightness steps for dark surfaces vary by source and are
  **illustrative**, not standard.
- Icon licences: Phosphor core README (MIT); Simple Icons (CC0 collection; a dashboard site warns individual marks
  may differ); gilbarbara/logos listed CC0 by Iconify. **Trademarks apply to every logo regardless of licence.**
  The taste-skill notes also record `logos` CC0 at a pinned commit. Re-check each set's licence file when vendoring.

## Unverified or proposal (must be confirmed before reliance)

| Item | Where | Status |
| --- | --- | --- |
| Phosphor weights list and the 256-unit grid / 16-unit stroke | `icons.md` | from memory of the project's site, `[verify]` on the downloaded files |
| Whether the `icon_assets!` macro (gpui-kit-assets README) fits the app's embedding needs | `icons.md` | `[verify]` with a spike (`Icon::default().path(..)` is confirmed in `icon.rs:175`) |
| Duotone and multi-colour SVG rendering in GPUI | `icons.md` | `[verify]` with a spike |
| Detecting the main window's first presented frame; opening it hidden | `feedback.md` | `[verify]` |
| Reading/writing window bounds and maximised state; opening maximised | `controls-and-layout.md` | `[verify]` |
| Reduced-motion OS query, easing helpers, accessibility live-region API | `motion.md`, `feedback.md` | `[verify]` |
| Keyboard-focus tooltip behaviour (`Button::tooltip_show_delay` is confirmed for hover in `button/button.rs:433`) | `icons.md` | `[verify]` |
| All numbers: scrim alpha, toast durations/formula, motion tokens, surface lightness steps, default accent hue | various | **proposals** to tune in the mockup and approve |
| Default time unit = Seconds | `copy-and-units.md` | proposal; owner did not state a default |

## Review history

| Round | Reviewer | Result |
| --- | --- | --- |
| 1 | codex gpt-6.2-sol (medium), fresh session, manual review against the brief | 11 findings (6 Important, 5 Minor); 16 contrast entries in `color.md` re-computed and matching within 0.1; all findings fixed by the writer (splash sequence, label rules for destructive commands, toast eviction and activity log, Seconds-mode rounding, GPUI colour-role mapping, ellipsis and Add-files variant, toast claim wording, icon facts, Iris hue, raw hex, setting label) |
| 2 | codex gpt-6.2-sol (medium), on the corrected draft | 5 Important, 3 Minor, 4 partial fixes (splash visibility handoff, collapse order vs the GPUI guide, toast eviction edge cases, validation of stored vs typed seconds, selected-row second cue, `Icon::default().path` form, tab indicator, countdown colour rule); all fixed by the writer |
| 3 | none (owner waived) | After the mockups were reviewed (MC: Sonnet 7 Important + 11 Minor, MU: 2 Important + 16 Minor, all fixed) and tested by the owner, `controls-and-layout.md` was updated with the owner's decisions: plain empty timeline, draggable playhead head, keyboard delete with confirmation |
