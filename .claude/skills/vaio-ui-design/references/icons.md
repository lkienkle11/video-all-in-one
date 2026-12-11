# Icons

v0.4.0 used icons only in the toast level glyphs and the folder button; every other command was a word. Lucide
(bundled with `gpui-kit`: 1,818 Lucide icons plus 12 retained GPUI Kit icons in the catalogue) is one thin line style,
and only the 101 default component icons are embedded unless the app adds more. The owner wants more variety, brand logos, and custom icons.

## The icon system (decision 2026-12-07, owner: "Phosphor, plus brand logos, plus custom")

| Layer | Source | Use | Licence |
| --- | --- | --- | --- |
| **UI glyphs** | **Phosphor** (all weights kept in the repo) | every command, state and navigation glyph | MIT (confirmed: phosphor-icons/core README) |
| **Brand logos** | `gilbarbara/logos` (full colour, ~1,500 brands) first; **Simple Icons** (one colour, brand hex) as fallback | naming a real service: YouTube, TikTok, Facebook, Google… | CC0 per Iconify listing; Simple Icons collection CC0 but check each icon. **Trademarks stay with their owners** |
| **File-type icons** | `vscode-icons` (via Iconify) | a document or media type in colour | MIT |
| **Custom icons** | drawn for this app | concepts no set has: cut segment, merge segments, export all, timeline marker, removed section | ours |
| Lucide (in `gpui-kit`) | already linked | keep only inside library components (toast close, etc.); do not mix into new product UI | ISC |

Rule: **one family for UI glyphs** (Phosphor + custom icons drawn to match it). Brand logos and file-type icons
are *data*: their own colours are the content, so they are the only multi-family exception.

## Phosphor weights: what each is for

| Weight | Use |
| --- | --- |
| **regular** | default for toolbar and inline icons |
| **fill** | the *active* state of a toggle or selected navigation item (Play ↔ Pause is two glyphs; Heart-style "on" is fill) |
| **bold** | very small sizes (≤ 16 px) where regular looks faint |
| **duotone** | emphasis moments only: empty states, splash, finished export, onboarding. Never a whole toolbar |
| thin / light | avoid in UI (low contrast); allowed in large decorative areas |

Size ladder: 16 (inline, dense), 20 (toolbar default), 24 (primary or touch-sized), 32+ (empty state), 48+ (splash).
Icons sit in a fixed square slot so labels do not shift when icons differ. Align by the slot centre.

## When to use icon-only, icon + label, or label-only

| Situation | Pattern |
| --- | --- |
| Region's primary action (Export, Add files) | **icon + short label**, primary or default Button |
| Frequent, well-known, non-destructive command (Play/Pause, Settings, Add, Close, Choose folder, Volume) | **icon-only + tooltip** + accessible name |
| Uncommon or ambiguous command | icon + label, or label only |
| Destructive command (Delete segment, Remove file, Clear list) | **keeps its label** next to the icon; never icon-only |
| Toggle (Play/Pause, Mute) | icon swaps glyph and weight (regular → fill) with the state; tooltip names the *action it will do* ("Pause"), and the accessible name updates too |
| Opens a dialog or needs more input | label ends with `…` (Settings…, Export…) |

**Tooltip content:** the action name, then the shortcut if there is one: `Play · Space`. Short, sentence case, no
trailing period. Show after ≈ 400–600 ms of hover (`Button::tooltip_show_delay(Duration)` exists in 0.11.0, `button/button.rs`), hide on leave and on press; keyboard-focus tooltips `[verify: behaviour]`. Tooltips are never the only copy of an essential or destructive action. Same verb, icon and shortcut
everywhere the command appears (toolbar, menu, context menu).

GPUI Kit: `Button::new("play").icon(IconName::…).tooltip("Play")` is the documented pattern (usage.md). Phosphor
icons are not in `IconName`; load them through the app's own asset source (below) with `Icon::new(..)` built from
`Icon::default().path("icons/foo.svg")` (a builder method on an `Icon` value; exists in 0.11.0, `icon.rs`; raw SVG bytes are
also accepted).

## Keeping the whole catalogue available without bloating the app

- Vendor the full Phosphor (all weights), `gilbarbara/logos` and Simple Icons SVGs under `assets/icons/` in the
  repo, with their licence files and a `THIRD_PARTY` note. Never fetch icons at runtime or from a CDN.
- Embed into the binary **only the icons referenced by code**. `gpui-kit-assets` documents the mechanism: an
  application `AssetSource` that falls back to the default `Assets`, plus an optional macro to select bundled
  extras by name. Its README measured one build (Linux x86_64, release): 10 extra icons ≈ +19 KiB; all 1,830 icons ≈ +1 MiB. Treat these as order of magnitude, not a promise. Do **not**
  register `AllAssets`.
- A check (in `xtask`) should fail the build when code names an icon that is not in the vendored set, and warn
  when an embedded icon is unused `[proposal]`.
- Record the origin of every vendored file (set, version/commit, licence). Trademark note in the app's About/
  licences page: "Product names and logos are trademarks of their owners."

## Colour and GPUI

- `svg()` renders a path in **one colour** (the text colour) `[verify: general single-colour behaviour]`. So Phosphor regular, fill and bold take a colour
  from the theme role (`text`, `text_muted`, `accent`, status).
- **Duotone** needs two tones: either draw two stacked layers (base at reduced opacity + outline), or render as an
  image. `[verify: which works on GPUI 0.11 and on all three platforms with a 20-minute spike before committing.]`
- **Brand logos in colour** need the multi-colour SVG: render through `img()` `[verify: 0.11.0 SVG-as-image colour support]`. Fallback: the Simple Icons one-colour glyph painted with the brand hex (hex is *data*, allowed).
- Never recolour a third-party logo to the app accent. Use its own colours, or a neutral one-colour version
  (`text_muted`) in a row of equal logos.
- Do not use emoji or Unicode glyphs as icons.

## Brand-logo rules

1. Use a logo only to **name the real service the feature works with** (a "YouTube" source button). Never to
   decorate or imply endorsement.
2. Show it on a surface where it stays legible in both themes: dark marks (GitHub, X, Apple) need a light tile in
   dark theme. Keep a small tile (`raised`) behind logos.
3. Do not alter shape, proportions or colours; do not use a drawn look-alike.
4. If a brand has no permitted source, name it in text. Do not invent its mark.

## Drawing custom icons (match Phosphor)

- Same canvas and stroke as the Phosphor weight it accompanies: Phosphor is drawn on a 256-unit grid with a
  16-unit stroke in *regular* `[verify: against the downloaded files]`, round caps and joins, no fills in regular.
- Keep a consistent optical size (live area inside the grid, same padding as Phosphor).
- Design the **fill** and **duotone** variants too if the icon has an active state.
- One concept per icon, recognisable at 16 px, tested in light, dark and at 125 %/150 % zoom.
- Store as `assets/icons/custom/<name>.svg`, named by meaning (`cut-segment`, `merge-segments`, `export-all`).
  Review each new custom icon in the mockup before it is used in code.

## Anti-patterns

- A row of buttons that are all text (v0.4.0: "Phát", "Tạm dừng", "Thêm tệp…", "Cài đặt…", "Xuất", "Xử lý tất cả").
- Icon-only buttons with no tooltip and no accessible name.
- Mixing Lucide and Phosphor in one toolbar.
- Brightly coloured icons everywhere (colour is for state and for brand data).
- A tooltip that repeats the visible label.
