# Colour

Goal: an app that is **recognisably coloured and alive** without becoming loud, readable for hours next to
video, and fully re-themable. Colour is a system of roles, not a bag of swatches.

## Rules

1. **Roles, not values.** Application code reads `cx.theme()` roles. No raw hex, `rgb` or `hsla` at call sites
   (GPUI guide). New roles are added to the product's theme/token layer, then used by name.
2. **Two layers.** *Primitives* (a ramp of OKLCH values) are private to the theme definition. *Semantic roles*
   (`accent`, `panel`, `danger`…) are what components use. Light and dark are two bindings of the same roles.
3. **Tinted neutrals.** Greys carry a trace of the brand hue (chroma 0.008–0.018) so the app feels designed, not
   default. Never pure black or pure white for large areas (pure white is allowed for the "raised" light surface).
4. **A second neutral layer** for sidebars, toolbars and panels, slightly different from the content surface, so
   regions read without heavy borders.
5. **One accent.** It marks the primary action, the current selection, focus, progress and the timeline playhead.
   It is never used for decoration, for inactive states, or for body text.
6. **Semantic colours keep their meaning** (`danger`, `warning`, `success`, `info`) and never double as
   decoration. Meaning is also carried by icon shape and text, never by colour alone.
7. **Accent hue stays at least ~35° (circular distance) away from every semantic hue** (danger ≈ 25°, warning ≈ 85°, success ≈ 155°,
   info ≈ 255°). An orange accent (≈ 40°) is rejected: it is 15° from the danger red and reads as an error.
8. **Dark is designed, not inverted.** Elevation = lighter surface. Reduce chroma of red/green/orange status
   colours slightly on dark so they do not vibrate.
9. **Colour budget (weight, not pixels):** ~70 % neutral surfaces, ~20 % text and structure, ≤ 10 % accent and
   status. A *Committed* moment is allowed in the splash, the empty state backdrop and the finished-export
   celebration, where one soft tinted gradient or accent-soft wash may fill the area. Never gradient text, never
   gradient on buttons.
10. **Verify every pair** (below). Body text ≥ 4.5:1, large text ≥ 3:1, controls, icons and focus rings ≥ 3:1.

## Surface and role set (app-owned roles, mapped onto the GPUI theme)

These are **our** role names. GPUI 0.11 `ThemeColor` (non-exhaustive) already has `primary`, `primary_hover`,
`primary_active`, `primary_foreground`, `ring`, `progress_bar` and an `accent` that means *hover background of menu/list
items* (`theme/theme_color.rs`). Map ours so ordinary hovers are not recoloured:

| Our role | GPUI field |
| --- | --- |
| `accent`, `accent_hover`, `on_accent` | `primary`, `primary_hover`, `primary_foreground` |
| pressed accent | `primary_active` |
| focus ring | `ring` |
| export / job progress fill | `progress_bar` (the toast countdown is the named exception: it uses the toast's status colour, see `feedback.md`) |
| `hover` | GPUI `accent` (and list/menu hover tokens) |
| `accent_soft`, `scrim`, `timeline_*`, `*_soft` | not in `ThemeColor`: product token layer `[verify: how the app extends the theme without forking the struct]` |

| Role | Used for | Notes |
| --- | --- | --- |
| `background` | window and main work area | darkest in dark theme |
| `panel` | sidebars, toolbars, inspectors | second neutral layer |
| `raised` | cards, popovers, toasts, dialogs | strongest elevation is the topmost layer only |
| `hover` / `pressed` | row and button feedback | 1 step lighter / 1 step stronger |
| `border` | hairlines | one weight; the boundary owner draws it |
| `text` / `text_muted` | primary / secondary text | muted must still pass 4.5:1 |
| `accent` / `accent_hover` / `on_accent` | primary button fill, selection, focus ring, progress | `on_accent` text passes 4.5:1 on `accent` |
| `accent_soft` | selected row fill, soft badges, empty-state wash | low-chroma tint of the accent |
| `scrim` | dialog backdrop | see `feedback.md` |
| `danger` `warning` `success` `info` | status only | each also has a `*_soft` tint for backgrounds |
| `timeline_*` | clip track, playhead, handles | accent family; keep ≥ 3:1 against the track |

## How to choose the palette (mockup phase)

Present **three** directions to the owner in the HTML mockup, each fully tokenised for light and dark, applied to
the same screens, so the choice is made by looking. Suggested starting hues (all keep the ≥ 35° rule):

| Direction | Accent hue (OKLCH h) | Mood |
| --- | --- | --- |
| Lagoon | ≈ 195 (teal/cyan) | clean, modern, calm next to video |
| Iris | ≈ 295 (indigo/violet) | creative, "studio" feel |
| Rose | ≈ 350 (magenta/rose) | warm, energetic, distinctive |

Success green (≈ 155°) is only 40° from Lagoon: keep success identified by its check icon, and if they still
confuse in review, move success to ≈ 145° and the accent to ≈ 210°.

## Example theme definition (Lagoon, one direction, NOT final)

Values were computed with `contrast.py` from the OKLCH source. This is the only place raw colour values belong.

| Role | Dark (OKLCH → hex) | Light (OKLCH → hex) |
| --- | --- | --- |
| background | `0.16 0.014 195` → `#060f0f` | `0.985 0.004 195` → `#f7fbfb` |
| panel | `0.20 0.014 195` → `#0f1818` | `0.96 0.006 195` → `#edf3f3` |
| raised | `0.24 0.015 195` → `#172221` | `1 0 0` → `#ffffff` |
| hover | `0.28 0.017 195` → `#1f2c2b` | derive: one step darker than panel |
| border | `0.32 0.017 195` → `#293635` | `0.88 0.008 195` → `#d2d9d9` |
| text | `0.94 0.008 195` → `#e5eded` | `0.22 0.01 195` → `#151c1c` |
| text_muted | `0.72 0.012 195` → `#9ca7a7` | `0.45 0.012 195` → `#4e5757` |
| accent | `0.76 0.13 195` → `#00cacb` | `0.50 0.10 195` → `#007475` |
| accent_hover | `0.82 0.12 195` → `#4ddcdc` | derive: 0.04 darker |
| accent_soft | `0.30 0.05 195` → `#023536` | `0.94 0.03 195` → `#d5f2f1` |
| on_accent | `0.16 0.014 195` → `#060f0f` | `0.99 0.005 195` → `#f8fdfd` |
| danger | `0.74 0.15 25` → `#fb817a` | `0.52 0.19 27` → `#be2323` |
| warning | `0.80 0.14 85` → `#e7b643` | `0.50 0.12 85` → `#825c00` |
| success | `0.76 0.14 155` → `#5ccb89` | `0.48 0.12 155` → `#00713e` |
| info | `0.76 0.12 255` → `#7cb4fc` | `0.50 0.13 255` → `#2863ab` |

Measured contrast (WCAG ratio, `contrast.py`):

| Pair | Dark | Light |
| --- | --- | --- |
| text on raised / background | 13.8 | 16.6 |
| text_muted on raised (dark) / panel (light) | 6.6 | 6.6 |
| on_accent on accent | 9.5 | 5.4 |
| accent on panel (dark) / background (light) | 8.9 | 5.4 |
| danger / warning / success / info on raised (dark) / background (light) | 6.7 / 8.7 / 8.1 / 7.6 | 5.8 / 5.8 / 5.9 / 5.8 |

## Deriving a ramp

- Work in OKLCH. Change **lightness** for elevation and states; keep **hue** constant per family; lower chroma near
  very light and very dark lightness. Dark surface steps ≈ 0.16 / 0.20 / 0.24 / 0.28 / 0.32 (proposal).
- Prefer explicit opaque colours over stacks of translucent overlays, so contrast does not depend on what is behind.
- Selection and focus must be visible in both themes. A **tint alone is too faint** (the example `accent_soft` measures about
  1.35:1 against `panel` in dark and 1.05:1 in light). A selected row therefore carries **two cues on the item itself**: the
  `accent_soft` fill **and** a second cue such as heavier text weight or the filled variant of its icon, with `text` (not accent
  text). Review selected, hovered and resting rows side by side. Focus ring = 2 px `ring`, outside the control, never clipped
  by an `overflow` parent.

## Check before you commit a palette

```bash
python3 contrast.py "oklch(0.76 0.13 195)" "oklch(0.20 0.014 195)"   # accent on panel
```

Then look at: every state (hover, pressed, selected, disabled, focus, error), the toast and dialog over a bright
video frame and over a dark one, and a colour-blind simulation (accent vs success vs danger must stay
distinguishable by shape and text).

## Anti-patterns (reject on review)

- Black text on white panels with one grey line between regions (the v0.4.0 look).
- A rainbow of badges. Most badges are neutral.
- Accent on inactive or decorative things; a coloured bar down one side of a rounded item (use fill or icon).
- Text colour copied between themes. Re-check every pair when theme changes.
- A status colour as the only signal.
