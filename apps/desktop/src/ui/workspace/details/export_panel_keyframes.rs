use super::*;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::segment::normalize,
    services::media_planner::{merged_output_matches_source, reencode_flags},
};
use vaio_media::{
    process_runner::RunError,
    verification::{source_keyframes, starts_on_keyframe},
};

pub(super) struct ProbeGuard(CancellationToken);
impl Drop for ProbeGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

fn needs_keyframes(source: &Path, mode: ExportMode) -> bool {
    reencode_flags(source, mode, &[false]) != reencode_flags(source, mode, &[true])
}

impl ExportPanel {
    pub(super) fn clear_probe_task(&mut self) {
        if self.probe_task.take().is_some() {
            self.probe_generation += 1;
        }
    }

    pub(super) fn invalidate_reimported_sources(&mut self, cx: &gpui_kit::App) {
        let sources: Vec<(PathBuf, u64)> = self
            .state
            .read(cx)
            .sources()
            .iter()
            .map(|s| (s.path().to_owned(), s.import_revision()))
            .collect();
        for (path, revision) in sources {
            let changed = self
                .source_revisions
                .get(&path)
                .is_some_and(|prev| *prev != revision);
            if changed {
                self.keys.remove(&path);
                if self
                    .probe_task
                    .as_ref()
                    .is_some_and(|(probing, _, _)| probing == &path)
                {
                    self.clear_probe_task();
                }
            }
            self.source_revisions.insert(path, revision);
        }
    }

    /// Probes source keyframes off the UI thread when Fast mode is active and the source is not yet cached.
    pub(in crate::ui::workspace) fn ensure_keyframe_probe(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_ffprobe = self.state.read(cx).tools().map(|t| t.ffprobe.clone());
        if current_ffprobe != self.last_ffprobe {
            self.last_ffprobe = current_ffprobe;
            self.keys.retain(|_, res| res.is_ok());
            self.clear_probe_task();
        }
        if self.format == OutputFormat::Wav || self.cut != CutMode::Fast {
            self.clear_probe_task();
            return;
        }
        let Some(source) = self.source.clone() else {
            self.clear_probe_task();
            return;
        };
        if !needs_keyframes(&source, self.mode) {
            self.clear_probe_task();
            return;
        }
        if self.keys.contains_key(&source) {
            self.clear_probe_task();
            return;
        }
        if self
            .probe_task
            .as_ref()
            .is_some_and(|(path, _, _)| path == &source)
        {
            return;
        }
        let state = self.state.read(cx);
        let Some(tools) = state.tools() else {
            return;
        };
        let runtime = state.runtime().clone();
        self.clear_probe_task();
        self.probe_generation += 1;
        let generation = self.probe_generation;
        let cancel = CancellationToken::new();
        let source_for_task = source.clone();
        let cancel_for_task = cancel.clone();
        let cancel_for_ui = cancel.clone();
        let job = runtime.spawn(async move {
            source_keyframes(&source_for_task, &tools, cancel_for_task).await
        });
        let guard = ProbeGuard(cancel);
        let source_for_ui = source.clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = job.await else {
                return;
            };
            if cancel_for_ui.is_cancelled()
                || matches!(result, Err(VerifyFailure::Process(RunError::Cancelled)))
            {
                return;
            }
            let _ = this.update_in(cx, |this, _, cx| {
                if cancel_for_ui.is_cancelled() || this.probe_generation != generation {
                    return;
                }
                this.keys.entry(source_for_ui.clone()).or_insert(result);
                if this
                    .probe_task
                    .as_ref()
                    .is_some_and(|(path, _, _)| path == &source_for_ui)
                {
                    this.probe_task = None;
                }
                cx.notify();
            });
        });
        self.probe_task = Some((source, guard, task));
    }

    /// Returns `(any_reencode, keyframe_error)` for the preview in Fast mode; `(false, false)` in Precise or WAV mode.
    pub(in crate::ui::workspace) fn preview_reencode_state(
        &self,
        cx: &gpui_kit::App,
    ) -> (bool, bool) {
        if self.format == OutputFormat::Wav || self.cut != CutMode::Fast {
            return (false, false);
        }
        let Some(source) = self.source.as_deref() else {
            return (false, false);
        };
        if !needs_keyframes(source, self.mode) {
            return (false, false);
        }
        match self.keys.get(source) {
            None => (false, false),
            Some(Err(_)) => (false, true),
            Some(Ok(keys)) => {
                let Some(segments) = self.editor.read(cx).segments(cx) else {
                    return (false, false);
                };
                let Some(selected) = self.state.read(cx).selected() else {
                    return (false, false);
                };
                let Ok(segments) = normalize(&segments, selected.info().duration) else {
                    return (false, false);
                };
                let on_keyframe: Vec<bool> = segments
                    .iter()
                    .map(|segment| {
                        starts_on_keyframe(
                            source,
                            Duration::from_millis(segment.start().0),
                            Duration::from_millis(segment.end().0),
                            keys,
                        )
                    })
                    .collect();
                let flags = reencode_flags(source, self.mode, &on_keyframe);
                let any_reencode = flags.into_iter().any(|flag| flag);
                let collision_reencode =
                    self.mode == ExportMode::Merged && selected.info().video.is_some() && {
                        let folder = self.folder.read(cx).value();
                        let stem = self.stem.read(cx).value();
                        let out_dir = Path::new(folder.trim());
                        let stem = stem.trim();
                        merged_output_matches_source(source, out_dir, stem, CutMode::Fast)
                            && !merged_output_matches_source(
                                source,
                                out_dir,
                                stem,
                                CutMode::Precise,
                            )
                    };
                (any_reencode || collision_reencode, false)
            }
        }
    }
}

#[cfg(test)]
#[path = "export_panel_keyframe_tests.rs"]
mod tests;
