//! The source list: one card per video, each with a button that removes it from the list.
mod card;
mod remove_dialog;

use super::{layout::Layout, WorkspaceView};
use crate::ui::settings::label;
use gpui_kit::{
    component::StyledExt, div, prelude::*, Context, FocusHandle, IntoElement, TestSupportExt,
    Window,
};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;
use vaio_core::i18n::{tr, Text};

/// The keyboard focus of one listed source: its select button and its remove button.
pub(super) struct SourceFocus {
    card: FocusHandle,
    cross: FocusHandle,
}

impl WorkspaceView {
    /// Selects a listed source and loads its preview.
    fn select_source(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.state
            .update(cx, |state, cx| state.select(path.clone(), cx));
        self.preview
            .update(cx, |preview, cx| preview.load(path, window, cx));
    }
    /// Remembers an analysis of `path`, so that removing the source cancels it.
    pub(super) fn track_probe(&mut self, path: &Path, probe: CancellationToken) {
        self.probes.entry(path.to_owned()).or_default().push(probe);
    }
    /// Creates the focus handles of `path` when it is first listed.
    pub(super) fn ensure_source_focus(&mut self, path: &Path, cx: &mut Context<Self>) {
        self.source_focus
            .entry(path.to_owned())
            .or_insert_with(|| SourceFocus {
                card: cx.focus_handle(),
                cross: cx.focus_handle(),
            });
    }
}

pub(super) fn render(
    view: &WorkspaceView,
    layout: Layout,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let unit = view.settings.read(cx).time_unit();
    let state = view.state.read(cx);
    let rail = layout.source_rail;
    div()
        .id("workspace-sources")
        .test_support()
        .v_flex()
        .size_full()
        .min_w_0()
        .overflow_hidden()
        .when(!rail, |this| {
            this.child(
                label("sources-title", tr(language, Text::SourcesTitle))
                    .min_w_0()
                    .truncate()
                    .p_3()
                    .font_semibold(),
            )
        })
        .child(
            div()
                .id("source-rows")
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .when(rail, |this| this.p_1())
                .when(!rail, |this| this.p_3())
                .when(state.sources().is_empty() && !rail, |this| {
                    this.child(
                        label("sources-empty", tr(language, Text::SourcesEmpty))
                            .min_w_0()
                            .truncate(),
                    )
                })
                .children(state.sources().iter().enumerate().map(|(index, source)| {
                    let selected = state
                        .selected()
                        .is_some_and(|selected| selected.path() == source.path());
                    card::render(view, index, source, selected, rail, unit, cx)
                })),
        )
}
