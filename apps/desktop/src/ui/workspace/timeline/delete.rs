//! Deleting a segment: which one a key targets, the confirmation and the undo.
use super::{
    super::{preview::PreviewView, WorkspaceView},
    TimelineView,
};
use crate::{
    state::AppState,
    ui::{
        modal::{open_modal, ModalAction},
        settings::SettingsView,
        toast::{notify_action, notify_grouped, notify_titled, ToastLevel},
    },
};
use gpui_kit::{
    actions, component::WindowExt, div, prelude::*, App, Context, Div, Entity, FocusHandle, Global,
    IntoElement, KeyBinding, MouseDownEvent, RenderOnce, SharedString, TestSupportExt, Window,
};
use std::path::{Path, PathBuf};
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    draft::{
        list::{DraftList, Edge, SegmentId},
        times::SourceTimes,
    },
    i18n::{tr, tr_fmt, Text},
};

actions!(workspace, [DeleteSegment]);

/// Marks the one toast that says a delete key had no segment to act on.
struct NoDeleteTarget;

/// Binds Backspace and Delete in the workspace, except while a text field has the focus.
pub fn bind_keys(cx: &mut App) {
    struct Bound;
    impl Global for Bound {}
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    cx.bind_keys([
        KeyBinding::new("backspace", DeleteSegment, Some("Workspace && !Input")),
        KeyBinding::new("delete", DeleteSegment, Some("Workspace && !Input")),
    ]);
}

/// The segment a delete key acts on: the selected one while it still exists, else the one
/// under the playhead.
pub fn target(
    selected: Option<SegmentId>,
    list: &DraftList,
    playhead: TimeMs,
) -> Option<SegmentId> {
    selected
        .filter(|id| list.segments().iter().any(|segment| segment.id() == *id))
        .or_else(|| list.at(playhead))
}

/// Binds the keys and returns the handle that holds the workspace focus when no field does,
/// so the Delete key reaches the `Workspace` key context. It is focused from the start, and
/// the `timeline` gives the focus back to it when a resize ends.
pub(in crate::ui::workspace) fn init(
    timeline: &Entity<TimelineView>,
    window: &mut Window,
    cx: &mut App,
) -> FocusHandle {
    bind_keys(cx);
    let focus = cx.focus_handle();
    focus.focus(window, cx);
    timeline.update(cx, |timeline, _| {
        timeline.return_focus = Some(focus.clone())
    });
    focus
}

/// Makes `root` the `Workspace` key context that reacts to the Delete key.
pub(in crate::ui::workspace) fn wire(
    root: Div,
    focus: &FocusHandle,
    cx: &mut Context<WorkspaceView>,
) -> Div {
    root.key_context("Workspace")
        .track_focus(focus)
        .capture_any_mouse_down(cx.listener(WorkspaceView::take_focus))
        .on_action(cx.listener(WorkspaceView::delete_segment))
}

impl WorkspaceView {
    /// Runs the Delete and Backspace keys.
    pub(in crate::ui::workspace) fn delete_segment(
        &mut self,
        _: &DeleteSegment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        delete_command(&self.state, &self.settings, &self.preview, window, cx);
    }

    /// Takes the focus before the clicked control does, so a click on a segment or the timeline
    /// leaves a text field and the Delete key no longer edits its text.
    pub(in crate::ui::workspace) fn take_focus(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus.focus(window, cx);
    }
}

/// Handles the delete key: asks to delete the targeted segment, or tells that there is none.
pub(in crate::ui::workspace) fn delete_command(
    state: &Entity<AppState>,
    settings: &Entity<SettingsView>,
    preview: &Entity<PreviewView>,
    window: &mut Window,
    cx: &mut App,
) {
    if window.has_active_dialog(cx) {
        return;
    }
    // The timeline hides the playhead until the preview is ready, so it is no target then.
    let (ready, playhead) = {
        let preview = preview.read(cx);
        (preview.is_ready(), preview.position())
    };
    let found = {
        let state = state.read(cx);
        state.selected().and_then(|source| {
            let draft = state.draft(source.path())?;
            let list = draft.times.list();
            let id = if ready {
                target(draft.selected, list, playhead)?
            } else {
                draft
                    .selected
                    .filter(|id| list.segments().iter().any(|s| s.id() == *id))?
            };
            Some((source.path().to_owned(), id))
        })
    };
    match found {
        Some((path, id)) => request(state, settings, path, id, window, cx),
        None => {
            let language = settings.read(cx).language();
            notify_grouped::<NoDeleteTarget>(
                window,
                cx,
                ToastLevel::Info,
                tr(language, Text::DeleteSegmentConfirm),
                tr(language, Text::DeleteSegmentHint),
            );
        }
    }
}

/// Opens the confirmation for segment `id` of the source at `path`. Both are kept in the
/// dialog, so a later change of the selected source never redirects the answer.
pub(in crate::ui::workspace) fn request(
    state: &Entity<AppState>,
    settings: &Entity<SettingsView>,
    path: PathBuf,
    id: SegmentId,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(segment) = state
        .read(cx)
        .draft(&path)
        .and_then(|draft| draft.times.list().segments().iter().find(|s| s.id() == id))
        .copied()
    else {
        return;
    };
    let (language, unit) = {
        let settings = settings.read(cx);
        (settings.language(), settings.time_unit())
    };
    let name = tr_fmt(
        language,
        Text::SegmentName,
        &[&segment.number().to_string()],
    );
    let range = format!(
        "{} \u{2013} {}",
        segment.start().format(unit),
        segment.end().format(unit)
    );
    let (state, settings) = (state.clone(), settings.clone());
    let confirm = ModalAction::new(
        "delete-confirm",
        tr(language, Text::DeleteSegmentConfirm),
        move |window, cx| {
            delete_now(&state, &settings, &path, id, window, cx);
            true
        },
    )
    .danger();
    let cancel = ModalAction::new(
        "delete-cancel",
        tr(language, Text::DeleteSegmentCancel),
        |_, _| true,
    )
    .focused();
    open_modal(
        window,
        cx,
        tr_fmt(language, Text::DeleteSegmentTitle, &[&name]).into(),
        RangeBody(range.into()),
        vec![cancel, confirm],
    );
}

#[derive(Clone, IntoElement)]
struct RangeBody(SharedString);

impl RenderOnce for RangeBody {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("delete-range")
            .test_support()
            .aria_label(self.0.clone())
            .child(self.0)
    }
}

/// The text of each field of segment `id` that holds typed text the list did not accept.
fn pending_texts(times: &SourceTimes, id: SegmentId, unit: TimeUnit) -> Vec<(Edge, String)> {
    let Some(segment) = times.list().segments().iter().find(|s| s.id() == id) else {
        return Vec::new();
    };
    [(Edge::Start, segment.start()), (Edge::End, segment.end())]
        .into_iter()
        .filter_map(|(edge, stored)| {
            let text = times.text(id, edge, unit);
            (text != stored.format(unit)).then_some((edge, text))
        })
        .collect()
}

/// Removes the segment from the source the dialog was opened for and offers the undo.
fn delete_now(
    state: &Entity<AppState>,
    settings: &Entity<SettingsView>,
    path: &Path,
    id: SegmentId,
    window: &mut Window,
    cx: &mut App,
) {
    let unit = settings.read(cx).time_unit();
    let removed = state.update(cx, |state, cx| {
        state.edit_draft(path, cx, |draft| {
            if draft.selected == Some(id) {
                draft.selected = None;
            }
            let pending = pending_texts(&draft.times, id, unit);
            draft.times.remove(id).map(|segment| (segment, pending))
        })
    });
    let Some((segment, pending)) = removed else {
        return;
    };
    let language = settings.read(cx).language();
    let name = tr_fmt(
        language,
        Text::SegmentName,
        &[&segment.number().to_string()],
    );
    let (state, path) = (state.clone(), path.to_path_buf());
    notify_action(
        window,
        cx,
        ToastLevel::Success,
        tr_fmt(language, Text::DeleteSegmentDoneTitle, &[&name]),
        tr(language, Text::DeleteSegmentDoneBody),
        tr(language, Text::DeleteSegmentUndo),
        {
            let settings = settings.clone();
            move |window, cx| {
                let language = settings.read(cx).language();
                let selected = state.read(cx).selected().map(|s| s.path().to_owned());
                let duration = state
                    .read(cx)
                    .selected()
                    .map_or(TimeMs(0), |s| s.info().duration);
                let refusal = if selected.as_deref() != Some(path.as_path()) {
                    Some(Text::UndoOtherSourceBody)
                } else {
                    let restored = state.update(cx, |state, cx| {
                        state.edit_draft(&path, cx, |draft| {
                            let restored = draft.times.restore(segment);
                            if restored.is_ok() {
                                draft.selected = Some(id);
                                for (edge, text) in &pending {
                                    draft.times.type_edge(id, *edge, text, unit, duration);
                                }
                            }
                            restored
                        })
                    });
                    restored.err().map(|_| Text::UndoTakenBody)
                };
                if let Some(reason) = refusal {
                    notify_titled(
                        window,
                        cx,
                        ToastLevel::Warning,
                        tr(language, Text::UndoTakenTitle),
                        tr(language, reason),
                    );
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use vaio_core::domain::time::TimeUnit;

    fn two() -> (DraftList, SegmentId, SegmentId) {
        let mut list = DraftList::default();
        let unit = TimeUnit::Milliseconds;
        let first = list.create_drag(TimeMs(1_000), TimeMs(3_000), TimeMs(8_000), unit);
        let second = list.create_drag(TimeMs(4_000), TimeMs(6_000), TimeMs(8_000), unit);
        (list, first.unwrap(), second.unwrap())
    }

    #[test]
    fn the_selected_segment_wins_over_the_playhead() {
        let (list, first, second) = two();
        assert_eq!(target(Some(second), &list, TimeMs(1_500)), Some(second));
        assert_ne!(Some(first), Some(second));
    }

    #[test]
    fn without_a_selection_the_segment_under_the_playhead_is_taken() {
        let (list, first, _) = two();
        assert_eq!(target(None, &list, TimeMs(1_500)), Some(first));
    }

    #[test]
    fn a_selection_that_no_longer_exists_falls_back_to_the_playhead() {
        let (list, first, _) = two();
        assert_eq!(
            target(Some(SegmentId(99)), &list, TimeMs(1_500)),
            Some(first)
        );
    }

    #[test]
    fn nothing_is_taken_between_segments() {
        let (list, _, _) = two();
        assert_eq!(target(None, &list, TimeMs(3_500)), None);
    }
}
