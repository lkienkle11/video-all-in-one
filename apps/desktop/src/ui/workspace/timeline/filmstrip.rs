//! The strip of source frames behind the timeline segments.
use super::TimelineView;
use crate::{
    state::AppState,
    thumbnails::Thumbnails,
    ui::{icons::AppIcon, settings::SettingsView},
};
use gpui_kit::{
    canvas, component::ActiveTheme, div, img, prelude::*, App, Context, Entity, IntoElement,
    ObjectFit,
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use vaio_core::domain::time::TimeMs;

/// The narrowest a frame is drawn; the strip holds as many as fit.
const FRAME_MIN_PX: f32 = 96.0;
const MAX_FRAMES: usize = 32;
const EXTRACT_WIDTH_PX: u32 = 160;

fn frame_count(width: f32) -> usize {
    if !width.is_finite() || width <= 0.0 {
        return 0;
    }
    ((width / FRAME_MIN_PX) as usize).clamp(1, MAX_FRAMES)
}

/// The middle of each of the equal parts of the source that the visible frames stand for.
fn frame_times(width: f32, duration: TimeMs) -> Vec<TimeMs> {
    if duration.0 == 0 {
        return Vec::new();
    }
    let parts = 2 * frame_count(width) as u64;
    (1..parts)
        .step_by(2)
        .map(|part| TimeMs(duration.0.saturating_mul(part) / parts))
        .collect()
}

pub(super) struct Filmstrip {
    pub(super) thumbnails: Entity<Thumbnails>,
    width: f32,
    source: Option<PathBuf>,
    /// One entry per visible frame; `None` is drawn as a placeholder.
    frames: Vec<Option<Arc<Path>>>,
}

impl Filmstrip {
    pub(super) fn new(
        state: &Entity<AppState>,
        settings: &Entity<SettingsView>,
        cx: &mut App,
    ) -> Self {
        let dir = settings.read(cx).store.dir().map(Path::to_path_buf);
        let dir = dir.unwrap_or_else(std::env::temp_dir);
        let state = state.read(cx);
        let (runtime, tools) = (state.runtime().clone(), state.tools.clone());
        Self::with(cx.new(|_| Thumbnails::new(runtime, dir, tools)))
    }

    fn with(thumbnails: Entity<Thumbnails>) -> Self {
        Self {
            thumbnails,
            width: 0.0,
            source: None,
            frames: Vec::new(),
        }
    }

    /// Records the visible width; true when a different number of frames fits now.
    pub(super) fn set_width(&mut self, width: f32) -> bool {
        let changed = frame_count(width) != frame_count(self.width);
        self.width = width;
        changed
    }

    /// Asks for the frames of the selected source, without waiting for any of them.
    pub(super) fn refresh(&mut self, source: Option<(PathBuf, TimeMs)>, cx: &mut App) {
        let times = source
            .as_ref()
            .map_or_else(Vec::new, |(_, duration)| frame_times(self.width, *duration));
        let path = source.map(|(path, _)| path);
        let stale = self.source != path || self.frames.len() != times.len();
        // Nothing left to ask for; state changes such as export progress arrive often.
        if !stale && self.frames.iter().all(Option::is_some) {
            return;
        }
        let old = std::mem::replace(&mut self.source, path);
        let (path, frames) = (&self.source, &mut self.frames);
        self.thumbnails.update(cx, |thumbnails, cx| {
            // Extractions for another source or another width are no longer wanted.
            if let Some(old) = old.filter(|_| stale) {
                thumbnails.forget(&old);
            }
            *frames = path.as_ref().map_or_else(Vec::new, |path| {
                times
                    .iter()
                    .map(|&at| thumbnails.request(path, at, EXTRACT_WIDTH_PX, cx))
                    .collect()
            });
        });
    }

    pub(super) fn render(&self, cx: &mut Context<TimelineView>) -> impl IntoElement {
        let view = cx.entity().clone();
        let shown = frame_count(self.width);
        let muted = cx.theme().muted_foreground;
        div()
            .absolute()
            .size_full()
            .flex()
            .overflow_hidden()
            .rounded(cx.theme().radius)
            .children(self.frames.iter().map(|frame| {
                let cell = div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .opacity(0.45);
                match frame {
                    Some(path) => {
                        cell.child(img(path.clone()).size_full().object_fit(ObjectFit::Cover))
                    }
                    None => cell.text_color(muted).child(AppIcon::Stack.icon()),
                }
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let width = f32::from(bounds.size.width);
                        if frame_count(width) != shown {
                            let view = view.clone();
                            window.defer(cx, move |_, cx| {
                                view.update(cx, |view, cx| view.fit_filmstrip(width, cx));
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::TestAppContext;
    use vaio_media::{export_runner::ToolPathsCell, ffmpeg::FfmpegPaths};

    #[gpui_kit::test]
    async fn filmstrip_asks_for_frames_that_fit_the_width(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let dir = std::env::temp_dir().join(format!("vaio-strip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("clip.mp4");
        std::fs::write(&clip, b"not a video").unwrap();
        let tools = ToolPathsCell::new(FfmpegPaths {
            ffmpeg: PathBuf::new(),
            ffprobe: PathBuf::new(),
        });
        let handle = runtime.handle().clone();
        let data = dir.join("data");
        let thumbnails = cx.new(|_| Thumbnails::new(handle, data, tools));
        let mut strip = Filmstrip::with(thumbnails.clone());
        let source = Some((clip, TimeMs(50_000)));

        cx.update(|cx| strip.refresh(source.clone(), cx));
        assert_eq!(strip.frames.len(), 0, "no width yet, nothing to ask for");

        assert!(strip.set_width(500.0));
        cx.update(|cx| strip.refresh(source, cx));
        assert_eq!(strip.frames.len(), 5);
        assert_eq!(thumbnails.read_with(cx, |t, _| t.extractions()), 5);
        assert!(!strip.set_width(520.0), "still five frames");
        assert_eq!(
            frame_times(500.0, TimeMs(50_000)),
            [5, 15, 25, 35, 45].map(|s| TimeMs(s * 1_000))
        );
        assert!(frame_times(500.0, TimeMs(0)).is_empty());
    }
}
