//! Typed start and end rows for the segments to export, validated as the user types.
use super::preview::PreviewView;
use crate::{
    commands::segment_rows::{check_row, RowError},
    state::AppState,
    ui::settings::SettingsView,
};
use gpui_kit::TestSupportExt;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        ActiveTheme, Disableable, Sizable, StyledExt,
    },
    div,
    prelude::*,
    px, App, AppContext, Context, Entity, IntoElement, Render, SharedString, Subscription, Window,
};
use std::path::PathBuf;
use vaio_core::{
    domain::{segment::Segment, time::TimeMs},
    i18n::{tr, tr_fmt, Language, Text},
};

fn error_text(error: RowError, duration: TimeMs, language: Language) -> String {
    match error {
        RowError::Invalid => tr(language, Text::SegmentErrorInvalid).to_owned(),
        RowError::NotIncreasing => tr(language, Text::SegmentErrorReversed).to_owned(),
        RowError::BeyondDuration => {
            tr_fmt(language, Text::SegmentErrorBeyond, &[&duration.to_string()])
        }
    }
}

struct Row {
    id: u64,
    start: Entity<InputState>,
    end: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

pub(super) struct SegmentEditor {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    preview: Entity<PreviewView>,
    rows: Vec<Row>,
    next_id: u64,
    source: Option<PathBuf>,
    _subscriptions: Vec<Subscription>,
}
impl SegmentEditor {
    pub(super) fn new(
        state: Entity<AppState>,
        settings: Entity<SettingsView>,
        preview: Entity<PreviewView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let source = selected_path(&state, cx);
        let subscriptions = vec![
            cx.observe_in(&state, window, |this, state, window, cx| {
                // Rows belong to one source; another source shows its own draft, or no rows.
                let selected = selected_path(&state, cx);
                if selected != this.source {
                    this.source = selected;
                    this.rows.clear();
                    let saved = this
                        .source
                        .as_deref()
                        .and_then(|path| state.read(cx).draft(path).map(|d| d.rows.clone()))
                        .unwrap_or_default();
                    for (start, end) in saved {
                        this.push_row(start, end, window, cx);
                    }
                }
                cx.notify();
            }),
            cx.observe(&settings, |_, _, cx| cx.notify()),
            cx.observe(&preview, |_, _, cx| cx.notify()),
        ];
        Self {
            state,
            settings,
            preview,
            rows: vec![],
            next_id: 1,
            source,
            _subscriptions: subscriptions,
        }
    }

    fn duration(&self, cx: &App) -> Option<TimeMs> {
        self.state.read(cx).selected().map(|s| s.info().duration)
    }

    /// Every row as a segment, or `None` when the list is empty or any row is invalid.
    pub(super) fn segments(&self, cx: &App) -> Option<Vec<Segment>> {
        let duration = self.duration(cx)?;
        let segments: Result<Vec<_>, _> = self
            .rows
            .iter()
            .map(|row| {
                check_row(
                    &row.start.read(cx).value(),
                    &row.end.read(cx).value(),
                    duration,
                )
            })
            .collect();
        segments.ok().filter(|segments| !segments.is_empty())
    }

    fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(duration) = self.duration(cx) else {
            return;
        };
        let start = self
            .rows
            .last()
            .map(|row| row.end.read(cx).value())
            .filter(|text| TimeMs::parse(text).is_ok())
            .map(|text| text.to_string())
            .unwrap_or_else(|| TimeMs(0).to_string());
        let end = duration.to_string();
        self.push_row(start, end, window, cx);
        self.save_rows(cx);
        cx.notify();
    }

    /// Appends a row holding `start` and `end` as typed.
    fn push_row(
        &mut self,
        start: String,
        end: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        let start = cx.new(|cx| InputState::new(window, cx).default_value(start));
        let end = cx.new(|cx| InputState::new(window, cx).default_value(end));
        let subscriptions = [&start, &end]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.save_rows(cx);
                        cx.notify();
                    }
                })
            })
            .collect();
        self.rows.push(Row {
            id,
            start,
            end,
            _subscriptions: subscriptions,
        });
    }

    /// Keeps the typed rows as the draft of the selected source, for Process All.
    fn save_rows(&self, cx: &mut Context<Self>) {
        let Some(path) = self.source.clone() else {
            return;
        };
        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|row| {
                (
                    row.start.read(cx).value().to_string(),
                    row.end.read(cx).value().to_string(),
                )
            })
            .collect();
        self.state.update(cx, |state, _| {
            state.edit_draft(&path, |draft| draft.rows = rows)
        });
    }

    fn remove_row(&mut self, id: u64, cx: &mut Context<Self>) {
        self.rows.retain(|row| row.id != id);
        self.save_rows(cx);
        cx.notify();
    }

    fn set_from_preview(
        &mut self,
        id: u64,
        start: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = self.preview.read(cx);
        if !preview.loaded() {
            return;
        }
        let value = preview.position().to_string();
        if let Some(row) = self.rows.iter().find(|row| row.id == id) {
            let input = if start { &row.start } else { &row.end };
            input.update(cx, |input, cx| input.set_value(value, window, cx));
            self.save_rows(cx);
            cx.notify();
        }
    }
}

fn selected_path(state: &Entity<AppState>, cx: &App) -> Option<PathBuf> {
    state.read(cx).selected().map(|s| s.path().to_owned())
}

/// A text element with a runtime id that tests and assistive tools can find.
pub(super) fn text_node(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
) -> impl IntoElement + gpui_kit::Styled {
    let text = text.into();
    div()
        .id(id.into())
        .test_support()
        .aria_label(text.clone())
        .child(text)
}

impl Render for SegmentEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = self.settings.read(cx).language();
        let duration = self.duration(cx);
        let loaded = self.preview.read(cx).loaded();
        let compact = window.viewport_size().height <= px(640.);
        let rows = self.rows.iter().map(|row| {
            let id = row.id;
            let error = duration.and_then(|duration| {
                check_row(
                    &row.start.read(cx).value(),
                    &row.end.read(cx).value(),
                    duration,
                )
                .err()
                .map(|error| error_text(error, duration, language))
            });
            let field = |key: &str, text: Text, input: &Entity<InputState>| {
                div()
                    .v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().text_sm().child(tr(language, text)))
                    .child(
                        Input::new(input)
                            .id(SharedString::from(format!("segment-{id}-{key}")))
                            .small(),
                    )
            };
            let preview_button = |key: &str, start: bool| {
                Button::new(SharedString::from(format!("segment-{id}-{key}-preview")))
                    .ghost()
                    .xsmall()
                    .flex_1()
                    .min_w_0()
                    .label(tr(language, Text::SegmentSetFromPreview))
                    .disabled(!loaded)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_from_preview(id, start, window, cx)
                    }))
            };
            div()
                .id(SharedString::from(format!("segment-{id}")))
                .v_flex()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .h_flex()
                        .min_w_0()
                        .items_end()
                        .gap_2()
                        .child(field("start", Text::SegmentStart, &row.start))
                        .child(field("end", Text::SegmentEnd, &row.end))
                        .child(
                            Button::new(SharedString::from(format!("segment-{id}-remove")))
                                .ghost()
                                .small()
                                .label(tr(language, Text::SegmentRemove))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.remove_row(id, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .h_flex()
                        .min_w_0()
                        .gap_1()
                        .child(preview_button("start", true))
                        .child(preview_button("end", false)),
                )
                .when_some(error, |this, text| {
                    this.child(
                        text_node(format!("segment-{id}-error"), text)
                            .text_sm()
                            .text_color(cx.theme().danger),
                    )
                })
        });
        div()
            .id("segment-editor")
            .test_support()
            .v_flex()
            .min_w_0()
            .gap_1()
            .child(
                div()
                    .id("segments-title")
                    .test_support()
                    .aria_label(tr(language, Text::SegmentsTitle))
                    .font_semibold()
                    .child(tr(language, Text::SegmentsTitle)),
            )
            .when(self.rows.is_empty(), |this| {
                this.child(
                    text_node("segments-empty", tr(language, Text::SegmentsEmptyHint))
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            })
            .children(rows)
            .when(!compact, |this| {
                this.child(
                    text_node(
                        "segment-preview-hint",
                        tr(language, Text::SegmentSetFromPreviewHint),
                    )
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
                )
            })
            .child(
                Button::new("segment-add")
                    .small()
                    .label(tr(language, Text::SegmentAdd))
                    .disabled(duration.is_none())
                    .on_click(cx.listener(|this, _, window, cx| this.add_row(window, cx))),
            )
    }
}
