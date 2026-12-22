//! The source list: one card per video, each with a button that removes it from the list.
mod card;
mod remove_dialog;

use super::{layout::Layout, WorkspaceView};
use crate::{
    state::AppState,
    thumbnails::Thumbnails,
    ui::settings::{label, SettingsView},
};
use gpui_kit::{
    component::{ActiveTheme, StyledExt},
    div,
    prelude::*,
    Context, Entity, FocusHandle, IntoElement, Subscription, TestSupportExt, Window,
};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::time::TimeMs,
    i18n::{tr, Text},
};

/// The file name of `path`, or the whole path when it has none.
pub(crate) fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Representative timestamp for a video card or remove-dialog preview frame.
pub(super) fn thumb_time(duration: TimeMs) -> TimeMs {
    TimeMs((duration.0 / 5).min(3_000))
}

/// Creates the shared thumbnail cache backed by the app data directory holding `settings.json`.
pub(super) fn thumbnails(
    state: &Entity<AppState>,
    settings: &Entity<SettingsView>,
    window: &mut Window,
    cx: &mut Context<WorkspaceView>,
) -> (Entity<Thumbnails>, Subscription) {
    let runtime = state.read(cx).runtime().clone();
    let tools = state.read(cx).tool_cell();
    let data_dir = settings
        .read(cx)
        .data_dir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("vaio-thumbnails"));
    let entity = cx.new(|_| Thumbnails::new(runtime, data_dir, tools));
    // Refresh the whole window so both source cards and an open remove dialog pick up new frames.
    let observed = cx.observe_in(&entity, window, |_, _, window, cx| {
        window.refresh();
        cx.notify();
    });
    (entity, observed)
}

/// The keyboard focus of one listed source: its select button and its remove button.
pub(super) struct SourceFocus {
    card: FocusHandle,
    cross: FocusHandle,
}

impl WorkspaceView {
    /// The preview frames shown by the cards and the remove dialog.
    pub fn thumbnails(&self) -> &Entity<Thumbnails> {
        &self.thumbnails
    }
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
    window: &Window,
    cx: &mut Context<WorkspaceView>,
) -> impl IntoElement {
    let language = view.language(cx);
    let unit = view.settings.read(cx).time_unit();
    let strip = layout.source_strip;
    let rem = window.rem_size();
    let items: Vec<card::CardItem> = {
        let state = view.state.read(cx);
        let selected = state.selected().map(|source| source.path());
        state
            .sources()
            .iter()
            .map(|source| {
                let path = source.path();
                card::CardItem {
                    path: path.to_path_buf(),
                    duration: source.info().duration,
                    has_video: source.info().video.is_some(),
                    cut_count: state
                        .draft(path)
                        .map(|draft| draft.times.list().segments().len())
                        .unwrap_or(0),
                    selected: selected == Some(path),
                }
            })
            .collect()
    };
    let count = items.len();
    let cards: Vec<_> = items
        .into_iter()
        .map(|item| card::render(view, item, strip, unit, rem, cx))
        .collect();
    div()
        .id("workspace-sources")
        .test_support()
        .v_flex()
        .min_w_0()
        .overflow_hidden()
        .bg(cx.theme().muted.opacity(0.35))
        .when(strip, |this| {
            this.w_full()
                .flex_shrink_0()
                .border_b_1()
                .border_color(cx.theme().border)
        })
        .when(!strip, |this| {
            this.size_full().child(
                div()
                    .h_flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .pt_3()
                    .pb_2()
                    .gap_2()
                    .child(
                        label("sources-title", tr(language, Text::SourcesTitle))
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_semibold(),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(count.to_string()),
                    ),
            )
        })
        .child(
            div()
                .id("source-rows")
                .test_support()
                .min_w_0()
                .when(strip, |this| {
                    this.h_flex()
                        .w_full()
                        .items_stretch()
                        .overflow_x_scroll()
                        .px_2()
                        .py(gpui_kit::px(4.))
                        .gap_2()
                })
                .when(!strip, |this| {
                    this.v_flex()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_2()
                        .pb_2()
                        .gap_1p5()
                        .when(count == 0, |this| {
                            this.child(
                                label("sources-empty", tr(language, Text::SourcesEmpty))
                                    .min_w_0()
                                    .truncate()
                                    .px_1()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground),
                            )
                        })
                })
                .children(cards),
        )
}
