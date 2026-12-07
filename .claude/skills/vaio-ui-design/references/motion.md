# Motion

Motion explains change; it is not ambient decoration (GPUI guide). In an Operate app it serves feedback, state and
continuity, never page-load choreography. The app should feel responsive and a little alive, not busy.

## Tokens (proposal; tune in the mockup)

| Token | Value | Use |
| --- | --- | --- |
| `press` | 90 ms | pressed state change |
| `hover-out` | 120 ms | hover leaving, popover close |
| `hover-in` | 150 ms | hover entering, focus ring appearing |
| `panel` | 200 ms | menu, popover, toast entering, panel opening |
| `slide` | 240 ms | an indicator travelling between tabs/items |
| `dialog` | 150 ms in / 120 ms out | scrim and dialog |
| `emphasis` | 400–600 ms | one authored moment (finished export, first-run) |

Exit is faster than enter. Curves: UI ease-out `cubic-bezier(.2, .8, .2, 1)`; entrance settle
`cubic-bezier(.22, 1, .36, 1)`; **linear** only for timers (toast countdown) and loops. No bounce, no overshoot.
`[verify]` how GPUI 0.11 expresses easing (animation helpers on elements) before writing helpers; build one shared
motion module so every component reads the same tokens.

## What moves

1. **State feedback:** hover fill steps toward the next surface level; pressed steps one more (or 1 px down);
   selection fills with `accent_soft`; focus ring fades in (150 ms).
2. **Overlays:** toast slides 8 px + fades; dialog fades with the scrim; popover fades with a 6 px drop.
3. **Continuity:** the selected state moves to the new item by animating the item's **own fill and foreground** (240 ms); no
   one-sided bar or underline marker (GPUI guide); a list item removed
   collapses after the toast or undo, not before.
4. **Progress:** determinate bars move linearly with real progress; never fake progress or delay to stage an effect.
5. **One authored moment** per surface at most: the finished-export celebration, or the first-run welcome.

## What does not move

- Nothing animates width, height, margin or padding of layout-driving elements (use transform or opacity).
- No scroll-triggered reveals, no staggered entrance of list rows on load, no looping shimmer on static content.
- No hover effect that moves the hovered element out from under the pointer; let a child carry the motion.
- The splash → main window hand-off is instant (see `feedback.md`).

## Accessibility and control

- Honour the OS "reduce motion" setting `[verify: API]`; with it on, keep only opacity changes and remove slides.
- Provide a Settings switch "Reduce animations" `[proposal]` so users on slow machines can opt out.
- No animation is required to understand a state; every state is also a colour, shape or text change.
- Keep frame cost low: animate only small isolated regions; measure on the slowest supported machine.
- Nonessential loops stop when the window is hidden or minimised.

## Review questions

Does each motion say what changed? Is it < 250 ms (except the one authored moment)? Does it still work with
reduced motion? Would the interface be just as clear without it?
