# v0.4.0 window spike results

## S1 · Splash handover

| System | Hidden window works (Y/N) | First-frame API | Frames with two windows | Empty frames on fallback |
| --- | --- | --- | --- | --- |
| macOS 27.2 | No, fallback needed | `Window::on_next_frame` | Unmeasured | Unmeasured |
| Windows | No, the callback never fires: fallback needed | `Window::on_next_frame` | Unmeasured | Unmeasured |
| Linux (X11) | No, gpui maps the window at once, so the app uses the fallback on every system | `Window::on_next_frame` | Unmeasured | Unmeasured |

The locked window implementation is GPUI Pre 0.3.14. `App::open_window`
draws synchronously. In the native frame-request handler, GPUI invokes
`Window::on_next_frame` callbacks before drawing and presenting for that tick.
A callback log records a scheduling event. A visible frame requires separate
screen evidence.

The macOS S1 and S2 results come from the first probe binary, built before these
corrections with an 1800 ms hidden-handover wait. The orchestrator ran it on
macOS 27.2 outside the sandbox on 2026-12-08. Hidden mode created the main
window with `show=false` and `focus=false` and logged
`hidden: Window::on_next_frame did not fire within 1800 ms`.
The hidden-window handover needs the fallback on macOS. Fallback mode logged
`fallback: splash removed and visible main created in the same update` and exited
with status 0. Empty and overlapping frames remain unmeasured.

The prior macOS AVFoundation probe listed no capture devices and
`Capture screen 0:none` returned `Video device not found`. Whether macOS
refused Screen Recording permission remains open.

## S2 · Native bounds

| System | Resize and move events | Maximized opening and restore | Position restore | `bounds()` while minimized |
| --- | --- | --- | --- | --- |
| macOS 27.2 | Resize event fired. Manual move untested. | `is_maximized()` was `true`. `zoom_window()` restored to (240, 160). | Requested and got (240, 160). | Unchanged at (240, 160), 1000 × 736 after `minimize_window()`. Actual minimization unconfirmed. |
| Windows | Not tested | Opening maximized works; `window_bounds()` is `Maximized(restore rect)`. `zoom_window()` did not restore it. | Not tested | While minimized `bounds()` is (-32000, -32000): never save it. `window_bounds()` returns the requested rectangle; `bounds()` is 12 px lower, so save `window_bounds()`. |
| Linux (X11, openbox) | Not tested | `WindowBounds::Maximized` was ignored. | Not honoured: asked (240, 160), got (300, 137). | Minimized state is real (Iconic); `bounds()` stays unchanged. |
| Linux (Wayland) | Unmeasured: headless weston has no `wl_seat` and GPUI panics | Unmeasured | Unmeasured | Unmeasured |

CI run 48084439203 (2026-12-08) measured the Windows and Linux X11 cells.
On macOS `bounds()` and `window_bounds()` include the 32 px title bar while the
requested size does not, so reopening with the saved value grows the window by
32 px each time; `window_bounds()` says `Windowed` while maximized, so use
`is_maximized()`. Position restore works on macOS.

GPUI wires both native resize and move callbacks to
`Context::observe_window_bounds`. The example requests explicit coordinates
through `WindowOptions::window_bounds` when reopening. It also logs
`WindowBounds::Maximized` on reopen, the bounds after restoring, and the
bounds after requesting minimization. GPUI exposes `is_maximized()` and
`is_fullscreen()`. Actual minimization needs independent confirmation.

The orchestrator's macOS bounds run exited with status 0. The requested bounds
were 960 × 600 at (80, 110), and `bounds()` reported 960 × 632 at (80, 110).
Calling `resize(1000 × 640)` gave 1000 × 672. Reopening using the reported
bounds gave 1000 × 704, then 1000 × 736 on the next reopen. Each reopen added the
32 px title bar to the height. Restoring size requires adjusting the saved
`bounds()` height before passing it back to window creation.

Opening with `WindowBounds::Maximized` gave bounds of 1728 × 1084 at (0, 33).
`window_bounds()` reported `Windowed` even though `is_maximized()` was `true`.
Use `is_maximized()` to record the maximized state.

## Reading captures

The CI workflow uses Xvfb with Openbox and FFmpeg `x11grab` on Linux,
and FFmpeg `gdigrab` on Windows. It records the hidden and fallback runs
separately at 30 fps. The sample counts use the two theme colors printed by
the example. An empty handover sample contains neither marker between the
first splash and last main sample. A missing endpoint leaves the gap
unmeasured. The workflow uploads the recordings, per-run GPUI logs, and frame
indices for review. The headless Weston run probes bounds separately.
On X11 the workflow also samples `WM_STATE` and `_NET_WM_STATE` after the
minimize request so the bounds can be compared with the window manager's state.

## S3 · Duotone and full-colour SVG

The example registers original duotone and three-colour logo fixtures with
`Application::with_assets(SpikeAssets)`. Each row renders the same asset
through `Icon::default().path(path)` on the left and `img(path)` on the right.
The headless asset test verifies both paths are listed and load SVG bytes.

| Probe | Result from locked sources | Native window |
| --- | --- | --- |
| Duotone with a translucent layer | `Icon` keeps alpha differences and tints both layers with one foreground colour. Use `img()` if the supplied RGB matters. | needs a visual run |
| Full-colour logo | Use `img()` to preserve the separate fill colours. `Icon` discards the source RGB. | needs a visual run |

`Icon::into_svg` supplies one text colour in `gpui-component-0.11.0/src/icon.rs:243–266`.
GPUI builds an alpha mask in `gpui-pre-0.3.14/src/svg_renderer.rs:289–310`
and paints it as a `MonochromeSprite` in `gpui-pre-0.3.14/src/window.rs:5484–5527`.
`img()` resolves embedded paths through `AssetSource::load` and decodes
SVG through `render_single_frame` in `gpui-pre-0.3.14/src/elements/img.rs:644–669`.
That path preserves colour channels and alpha in
`gpui-pre-0.3.14/src/svg_renderer.rs:253–286`.

Run outside the sandbox and compare both columns for each fixture.

History only: the `spike_ui` example was removed; the commands below are no longer runnable.

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
# removed, history only: cargo run --locked -p vaio-desktop --example spike_ui
```

## S4 · Input, cursor, theme and tooltip

| Question | Answer and source evidence |
| --- | --- |
| Can a shortcut skip a focused `Input`? | Yes. Use `KeyBinding::new` with `Some("SpikeUi && !Input")` and `key_context("SpikeUi")` on the enclosing view. `InputBaseState` registers the `Input` context in `gpui-base-0.11.0/src/input/base/state.rs:165,5478`. GPUI checks negation against the full context stack in `gpui-pre-0.3.14/src/keymap/context.rs:271–299`. Both simulated keys preserve the segment with an empty input focused and delete it with focus on the probe row. The test also types text and verifies normal Backspace editing. |
| Is there a grab cursor? | Yes. `Styled::cursor_grab()` sets `CursorStyle::OpenHand` and `Styled::cursor_grabbing()` sets `CursorStyle::ClosedHand`. See `gpui-pre-macros-0.3.14/src/styles.rs:246–260`. |
| Can an unfocused editable `Input` use middle ellipsis? | There is no built-in focus-dependent option. The single-line input shapes the full text in `gpui-base-0.11.0/src/input/base/element.rs:2848–2862`. Use a read-only text element with `text_ellipsis_middle()` while unfocused and display the retained `Input` when editing. `text_ellipsis_middle()` sets `TextOverflow::TruncateMiddle` in `gpui-pre-0.3.14/src/styled.rs:102–108`, which is handled by the text element in `gpui-pre-0.3.14/src/elements/text.rs:644–649`. Use `FocusHandle::is_focused` or `Context::on_focus` and `on_blur` for the switch. |
| Can the app read system appearance? | Yes. Prefer `Window::appearance()` once a window exists, with `App::window_appearance()` available before that. Use `Window::observe_window_appearance` for changes. `Theme::sync_system_appearance` uses both getters, and `ThemeMode::from` maps dark and vibrant dark to dark. See `gpui-pre-0.3.14/src/window.rs:2680,3315`, `gpui-component-0.11.0/src/theme/mod.rs:373–383,856–862` and macOS `effectiveAppearance` in `gpui-pre-macos-0.3.14/src/platform.rs:782–787`. |
| Where do `accent_soft` and `timeline_*` go? | Keep the app roles in an app-owned `Global` and update it when applying the effective theme. Read it via `App::global` and install it via `App::set_global`. The component theme itself uses this pattern in `gpui-component-0.11.0/src/theme/mod.rs:254–272`. Keep the accent family on `primary*` and `ThemeColor::accent` on the hover surface. See `gpui-component-0.11.0/src/theme/theme_color.rs:61–65,207–213`. |
| Does a standard `.tooltip()` show on keyboard focus? | No. The element checks pointer hover and registers mouse and long-press handlers. Its prepaint check suppresses hover when the last input was keyboard. See `gpui-pre-0.3.14/src/elements/div.rs:3315–3338,3821–3887`. A focus-triggered tooltip needs explicit focus and blur handling. |

| Native check | Status |
| --- | --- |
| Hover the `segment_present` row to check the grab cursor and tooltip. Move the pointer away, then Tab to that row to check keyboard focus. The S3 command opens this probe and also displays the current window appearance. | needs a visual run |

## S5 · Exact 4K seek timing

| Run | Samples | Median | P95 | Maximum | Latest-wins drag without a throttle |
| --- | ---: | ---: | ---: | ---: | --- |
| macOS 27.2.1 arm64, debug, headless | 50 | 22.536 ms | 32.992 ms | 34.513 ms | needs a visual run |

The fixture is eight seconds of 3840 × 2160 H.264 at 30 fps with a 30-frame
GOP. The player was paused, with a 640 × 360 software render output and audio
disabled. mpv logged that VideoToolbox initialization failed and all 50 samples
completed. The timer starts immediately before each `MpvPlayer::seek` and ends
when the call returns. The adapter sends `absolute+exact` and waits for a
post-command frame, the seeking flag to clear, and the playback time to be
within 40 ms of the target. See `crates/media/src/player/mod.rs:78–104,144–167`.
The figures exclude the UI image conversion and presentation. A 22.536 ms
median is above the 16.7 ms budget for one settled frame per 60 Hz tick.

The visual probe sends requests on `SliderEvent::Change` and the worker drains
them to the newest pending target between seeks. There is no time-based
throttle. The headless queue test verifies that a batch of pending requests
returns the newest target. To judge responsiveness, drag rapidly in both
directions and check that the preview settles at the final position on release.

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
ffmpeg -nostdin -n -hide_banner -loglevel error -f lavfi -i testsrc2=size=3840x2160:rate=30 -t 8 -an -c:v libx264 -preset ultrafast -crf 23 -g 30 -pix_fmt yuv420p "${TMPDIR%/}/vaio-s5-4k.mp4"
# removed, history only: cargo run --locked -p vaio-desktop --example spike_ui -- --seek "${TMPDIR%/}/vaio-s5-4k.mp4"
# removed, history only: cargo run --locked -p vaio-desktop --example spike_ui -- --scrub "${TMPDIR%/}/vaio-s5-4k.mp4"
```
