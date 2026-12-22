//! Responsive workspace layout decisions from window size in `rem`.

use gpui_kit::{Pixels, Window};
use std::ops::Range;

/// Responsive flags for the workspace regions, derived from viewport size in `rem`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub toolbar_labels: bool,
    pub details_tabs: bool,
    pub source_strip: bool,
    pub queue_collapsed: bool,
}

/// Computes the responsive layout flags for a viewport of `width_rem` × `height_rem`.
pub fn layout_for(width_rem: f32, height_rem: f32) -> Layout {
    Layout {
        toolbar_labels: width_rem >= 48.0,
        details_tabs: width_rem < 64.0 || height_rem < 40.0,
        source_strip: width_rem < 68.75,
        queue_collapsed: height_rem <= 40.0,
    }
}

/// Computes [`Layout`] and viewport size in `rem` for `window`.
pub(super) fn window_metrics(window: &Window) -> (Layout, f32, f32) {
    let rem = f32::from(window.rem_size()).max(1.0);
    let viewport = window.viewport_size();
    let width_rem = f32::from(viewport.width) / rem;
    let height_rem = f32::from(viewport.height) / rem;
    (layout_for(width_rem, height_rem), width_rem, height_rem)
}

/// Computes [`Layout`] for `window`'s current viewport and `rem_size`.
pub(super) fn layout_for_window(window: &Window) -> Layout {
    window_metrics(window).0
}

/// Vertical range for the preview/inspector row above the timeline.
pub(super) fn top_range(layout: Layout, rem: Pixels) -> Range<Pixels> {
    let min = if layout.source_strip {
        rem * 8.
    } else {
        rem * 12.
    };
    min..rem * 1000.
}

/// Default `(source_rem, details_rem)` that fits alongside the 16 rem preview minimum
/// within `width_rem`, keeping each sidebar at or above its minimum.
pub(super) fn column_defaults_rem(width_rem: f32, layout: Layout) -> (f32, f32) {
    const SOURCE_MIN_REM: f32 = 10.0;
    const SOURCE_DEFAULT_REM: f32 = 14.0;
    const PREVIEW_MIN_REM: f32 = 16.0;
    const DETAILS_MIN_REM: f32 = 14.0;
    const DETAILS_DEFAULT_REM: f32 = 19.0;

    if layout.source_strip {
        let surplus = (width_rem - PREVIEW_MIN_REM - DETAILS_MIN_REM).max(0.0);
        return (0.0, DETAILS_DEFAULT_REM.min(DETAILS_MIN_REM + surplus));
    }
    let surplus = (width_rem - SOURCE_MIN_REM - PREVIEW_MIN_REM - DETAILS_MIN_REM).max(0.0);
    let wanted = (SOURCE_DEFAULT_REM - SOURCE_MIN_REM) + (DETAILS_DEFAULT_REM - DETAILS_MIN_REM);
    if surplus >= wanted {
        return (SOURCE_DEFAULT_REM, DETAILS_DEFAULT_REM);
    }
    let scale = surplus / wanted;
    (
        SOURCE_MIN_REM + (SOURCE_DEFAULT_REM - SOURCE_MIN_REM) * scale,
        DETAILS_MIN_REM + (DETAILS_DEFAULT_REM - DETAILS_MIN_REM) * scale,
    )
}
