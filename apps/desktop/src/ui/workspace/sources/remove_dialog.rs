//! The dialog that confirms removing a video from the list, and the removal it confirms.
use super::super::{file_name, WorkspaceView};
use super::thumb_time;
use crate::{
    thumbnails::Thumbnails,
    ui::{
        icons::AppIcon,
        modal::{open_with_policy, ModalAction},
        settings::label,
        toast::{notify, ToastLevel},
    },
};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div, img,
    prelude::*,
    px, App, Context, Entity, FocusHandle, IntoElement, ObjectFit, RenderOnce, SharedString,
    TestSupportExt, Window,
};
use std::path::{Path, PathBuf};
use vaio_core::{
    domain::{job::JobState, time::TimeMs},
    i18n::{tr, tr_fmt, Text},
};

const REMOVE_THUMB_WIDTH: u32 = 320;

/// The facts shown beside the frame. The frame itself updates as soon as extraction finishes.
#[derive(Clone, IntoElement)]
struct RemoveBody {
    thumbnails: Entity<Thumbnails>,
    path: PathBuf,
    has_video: bool,
    duration: TimeMs,
    title: SharedString,
    name: SharedString,
    length: SharedString,
    cuts: Option<SharedString>,
    file_kept: SharedString,
    export_running: Option<SharedString>,
}

impl RenderOnce for RemoveBody {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = if self.has_video {
            let at = thumb_time(self.duration);
            self.thumbnails.update(cx, |thumbs, cx| {
                thumbs.request(&self.path, at, REMOVE_THUMB_WIDTH, cx)
            })
        } else {
            None
        };
        let preview = match frame {
            Some(frame_path) => div()
                .id("remove-frame")
                .test_support()
                .w(px(160.))
                .h(px(96.))
                .rounded_md()
                .overflow_hidden()
                .flex_shrink_0()
                .bg(cx.theme().muted)
                .child(img(frame_path).size_full().object_fit(ObjectFit::Cover)),
            None => div()
                .id("remove-placeholder")
                .test_support()
                .w(px(160.))
                .h(px(96.))
                .rounded_md()
                .bg(cx.theme().muted)
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .flex_shrink_0()
                .child(AppIcon::Play.icon().size(px(28.))),
        };
        div().h_flex().gap_4().child(preview).child(
            div()
                .v_flex()
                .gap_2()
                .min_w_0()
                .flex_1()
                .child(label("remove-title", self.title).font_semibold())
                .child(label("remove-name", self.name))
                .child(label("remove-duration", self.length))
                .when_some(self.cuts, |this, cuts| {
                    this.child(label("remove-cuts", cuts))
                })
                .child(label("remove-file-kept", self.file_kept))
                .when_some(self.export_running, |this, running| {
                    this.child(label("remove-export-running", running))
                }),
        )
    }
}

impl WorkspaceView {
    /// Opens the confirmation for removing `path`. Keep is focused; Keep, Esc and the backdrop
    /// change nothing and return the focus to the remove button of the card.
    pub(super) fn open_remove_dialog(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.language(cx);
        let unit = self.settings.read(cx).time_unit();
        let (name, duration, has_video, length, cuts, running) = {
            let state = self.state.read(cx);
            let Some(source) = state.sources().iter().find(|source| source.path() == path) else {
                return;
            };
            let segments = state
                .draft(&path)
                .map(|draft| draft.times.list().segments())
                .unwrap_or_default();
            let cuts = (!segments.is_empty()).then(|| {
                let list = segments
                    .iter()
                    .map(|cut| format!("{} – {}", cut.start().format(unit), cut.end().format(unit)))
                    .collect::<Vec<_>>()
                    .join(", ");
                if segments.len() == 1 {
                    tr_fmt(language, Text::RemoveCutOne, &[&list])
                } else {
                    tr_fmt(
                        language,
                        Text::RemoveCuts,
                        &[&segments.len().to_string(), &list],
                    )
                }
            });
            let running = state.jobs().iter().any(|job| {
                job.source() == Some(path.as_path())
                    && matches!(job.state(), Some(JobState::Running))
            });
            (
                file_name(&path),
                source.info().duration,
                source.info().video.is_some(),
                source.info().duration.format(unit),
                cuts,
                running,
            )
        };
        let body = RemoveBody {
            thumbnails: self.thumbnails.clone(),
            path: path.clone(),
            has_video,
            duration,
            title: tr(language, Text::RemoveTitle).into(),
            name: name.clone().into(),
            length: tr_fmt(language, Text::RemoveLength, &[&length]).into(),
            cuts: cuts.map(Into::into),
            file_kept: tr(language, Text::RemoveFileKept).into(),
            export_running: running.then(|| tr(language, Text::RemoveExportRunning).into()),
        };
        let cross = self
            .source_focus
            .get(&path)
            .map(|focus| focus.cross.clone());
        let keep_cross = cross.clone();
        let keep = ModalAction::new(
            "remove-keep",
            tr(language, Text::RemoveKeep),
            move |window, cx| {
                refocus(&keep_cross, window, cx);
                true
            },
        )
        .focused();
        let view = cx.entity().downgrade();
        let confirm = ModalAction::new(
            "remove-confirm",
            tr(language, Text::RemoveConfirm),
            move |window, cx| {
                let _ = view.update(cx, |view, cx| view.remove_listed(&path, window, cx));
                true
            },
        )
        .danger();
        let dismiss = ModalAction::new("remove-dismiss", "", move |window, cx| {
            refocus(&cross, window, cx);
            true
        });
        open_with_policy(
            window,
            cx,
            SharedString::default(),
            body,
            vec![keep, confirm],
            Some(dismiss),
        );
    }

    /// Removes `path` from the list and its draft, never the file. The selection moves as the
    /// state decides; the preview follows it and the next card takes the focus.
    fn remove_listed(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let was_selected = self
            .state
            .read(cx)
            .selected()
            .is_some_and(|selected| selected.path() == path);
        let next = self
            .state
            .update(cx, |state, cx| state.remove_source(path, cx));
        // A probe or thumbnail extraction still in flight for this path must not reappear.
        for token in self.probes.remove(path).unwrap_or_default() {
            token.cancel();
        }
        self.thumbnails.update(cx, |thumbnails, _| {
            thumbnails.forget(path);
        });
        self.source_focus.remove(path);
        if was_selected {
            match next.clone() {
                Some(next) => self
                    .preview
                    .update(cx, |preview, cx| preview.load(next, window, cx)),
                None => self
                    .preview
                    .update(cx, |preview, cx| preview.clear(window, cx)),
            }
        }
        let language = self.language(cx);
        notify(
            window,
            cx,
            ToastLevel::Success,
            tr_fmt(language, Text::RemoveToast, &[&file_name(path)]),
        );
        let card = next
            .as_ref()
            .and_then(|next| self.source_focus.get(next))
            .map(|focus| focus.card.clone());
        refocus(&card, window, cx);
    }
}

/// Moves the focus to `handle` once the dialog has closed.
fn refocus(handle: &Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    if let Some(handle) = handle.clone() {
        window.defer(cx, move |window, cx| handle.focus(window, cx));
    }
}
