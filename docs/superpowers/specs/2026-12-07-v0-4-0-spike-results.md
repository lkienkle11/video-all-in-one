# v0.4.0 window spike results

## S1 · Splash handover

| System | Hidden window works (Y/N) | First-frame API | Frames with two windows | Empty frames on fallback |
| --- | --- | --- | --- | --- |
| macOS 27.2 | No, fallback needed | `Window::on_next_frame` | Unmeasured | Unmeasured |
| Windows | pending CI (needs the owner's permission to push) | `Window::on_next_frame` | pending CI | pending CI |
| Linux (X11) | pending CI (needs the owner's permission to push) | `Window::on_next_frame` | pending CI | pending CI |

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
| Windows | pending CI (needs the owner's permission to push) | pending CI | pending CI | pending CI |
| Linux (X11) | pending CI (needs the owner's permission to push) | pending CI | pending CI | pending CI |
| Linux (Wayland) | pending CI (needs the owner's permission to push) | pending CI | pending CI | pending CI |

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
