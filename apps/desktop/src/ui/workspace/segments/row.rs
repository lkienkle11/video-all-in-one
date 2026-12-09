//! Renders one segment row using `SourceTimes` errors and unit-formatted fields.
use super::{reveal::RevealScroll, text_node, SegmentEditor};
use crate::ui::icons::AppIcon;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEditsEvent, InputEvent, InputState},
        ActiveTheme, Disableable, Sizable, StyledExt,
    },
    div,
    prelude::*,
    AppContext, Context, Entity, IntoElement, SharedString, TestSupportExt, Window,
};
use std::collections::HashMap;
use vaio_core::{
    domain::time::{TimeMs, TimeParseError, TimeUnit},
    draft::{
        list::{AddError, Edge, EditError, SegmentId},
        times::FieldError,
    },
    i18n::{tr, tr_fmt, Language, Text},
};

pub(super) struct RowInputs {
    pub(super) start: Entity<InputState>,
    pub(super) end: Entity<InputState>,
    _subscriptions: Vec<gpui_kit::Subscription>,
}

impl RowInputs {
    pub(super) fn new(
        id: SegmentId,
        start_text: String,
        end_text: String,
        window: &mut Window,
        cx: &mut Context<SegmentEditor>,
    ) -> Self {
        let start = cx.new(|cx| InputState::new(window, cx).default_value(start_text));
        let end = cx.new(|cx| InputState::new(window, cx).default_value(end_text));
        let subscriptions = [(Edge::Start, &start), (Edge::End, &end)]
            .into_iter()
            .flat_map(|(edge, input)| {
                [
                    // Read the text at the time of the edit, before any draft-driven refresh.
                    cx.subscribe(input, move |editor, input, event: &InputEditsEvent, cx| {
                        if let Some((edit, text)) = event.edits().last() {
                            let replaces_field = edit.start_byte == 0
                                && edit.old_end_byte > 0
                                && edit.new_end_byte > 0
                                && edit.new_end_byte == text.len();
                            editor.on_input_change(
                                id,
                                edge,
                                &input,
                                &text.to_string(),
                                replaces_field,
                                cx,
                            );
                        }
                    }),
                    cx.subscribe(input, move |editor, input, event: &InputEvent, _| {
                        if matches!(event, InputEvent::Blur) {
                            editor.on_input_blur(id, edge, &input);
                        }
                    }),
                ]
            })
            .collect();
        Self {
            start,
            end,
            _subscriptions: subscriptions,
        }
    }

    pub(super) fn input(&self, edge: Edge) -> &Entity<InputState> {
        match edge {
            Edge::Start => &self.start,
            Edge::End => &self.end,
        }
    }
}

pub(super) struct RowView {
    pub(super) id: SegmentId,
    pub(super) number: u64,
    pub(super) selected: bool,
    pub(super) is_short: bool,
    pub(super) start_error: Option<FieldError>,
    pub(super) end_error: Option<FieldError>,
    pub(super) preview_message: Option<(Edge, EditError)>,
    pub(super) start: Entity<InputState>,
    pub(super) end: Entity<InputState>,
    /// Set while one of this row's fields still has to be scrolled into view.
    pub(super) reveal: Option<(Edge, RevealScroll)>,
}

pub(super) fn desired_texts(
    state: &crate::state::AppState,
    unit: TimeUnit,
) -> Option<Vec<(SegmentId, String, String)>> {
    let times = state.selected_times()?;
    Some(
        times
            .list()
            .segments()
            .iter()
            .map(|s| {
                let id = s.id();
                (
                    id,
                    times.text(id, Edge::Start, unit),
                    times.text(id, Edge::End, unit),
                )
            })
            .collect(),
    )
}

pub(super) fn collect_rows(
    rows: &HashMap<SegmentId, RowInputs>,
    state: &crate::state::AppState,
    preview_message: Option<(SegmentId, Edge, EditError)>,
    scroll: &RevealScroll,
) -> (Option<TimeMs>, Vec<RowView>) {
    let Some(source) = state.selected() else {
        return (None, Vec::new());
    };
    let duration = source.info().duration;
    let Some(draft) = state.draft(source.path()) else {
        return (Some(duration), Vec::new());
    };
    let views = draft
        .times
        .list()
        .segments()
        .iter()
        .filter_map(|segment| {
            let id = segment.id();
            let inputs = rows.get(&id)?;
            Some(RowView {
                id,
                number: segment.number(),
                selected: draft.selected == Some(id),
                is_short: segment.segment().len_ms() < 1_000,
                start_error: draft.times.error(id, Edge::Start, duration),
                end_error: draft.times.error(id, Edge::End, duration),
                preview_message: preview_message
                    .filter(|(row, _, _)| *row == id)
                    .map(|(_, edge, error)| (edge, error)),
                start: inputs.start.clone(),
                end: inputs.end.clone(),
                reveal: scroll.pending_edge(id).map(|edge| (edge, scroll.clone())),
            })
        })
        .collect();
    (Some(duration), views)
}

pub(crate) fn add_error_text(error: AddError, language: Language) -> &'static str {
    let key = match error {
        AddError::AtEnd => Text::SegmentAddAtEnd,
        AddError::Overlaps => Text::SegmentAddOverlaps,
        AddError::NoRoom => Text::SegmentAddNoRoom,
    };
    tr(language, key)
}

fn error_text(error: FieldError, duration: TimeMs, unit: TimeUnit, language: Language) -> String {
    match error {
        FieldError::Parse(TimeParseError::Fraction) => {
            tr(language, Text::SegmentErrorFraction).to_owned()
        }
        FieldError::Parse(_) => match unit {
            TimeUnit::Seconds => tr(language, Text::SegmentErrorInvalidSeconds).to_owned(),
            TimeUnit::Milliseconds => tr(language, Text::SegmentErrorInvalid).to_owned(),
        },
        FieldError::Range(EditError::NotIncreasing) => {
            tr(language, Text::SegmentErrorReversed).to_owned()
        }
        FieldError::Range(EditError::BeyondDuration) => tr_fmt(
            language,
            Text::SegmentErrorBeyond,
            &[&duration.format(unit)],
        ),
        FieldError::Range(EditError::Overlaps) => {
            tr(language, Text::SegmentErrorOverlaps).to_owned()
        }
        FieldError::Range(EditError::TooShort) => {
            tr(language, Text::SegmentErrorTooShort).to_owned()
        }
    }
}

pub(super) fn render(
    row: RowView,
    duration: TimeMs,
    unit: TimeUnit,
    loaded: bool,
    compact: bool,
    language: Language,
    cx: &mut Context<SegmentEditor>,
) -> impl IntoElement {
    let id = row.id;
    let num = id.0;

    let field = |edge, text: Text, input: &Entity<InputState>, error: Option<FieldError>| {
        let key = match edge {
            Edge::Start => "start",
            Edge::End => "end",
        };
        div()
            .v_flex()
            .flex_1()
            .min_w_0()
            .when(!compact, |this| this.gap_1())
            .when_some(
                row.reveal.as_ref().filter(|(target, _)| *target == edge),
                |this, (_, scroll)| {
                    let scroll = scroll.clone();
                    this.on_children_prepainted(move |parts, window, cx| {
                        scroll.bring_into_view(&parts, window, cx);
                    })
                },
            )
            .child(
                text_node(format!("segment-{num}-{key}-label"), tr(language, text))
                    .when(compact, |this| this.text_xs())
                    .when(!compact, |this| this.text_sm()),
            )
            .child(
                div()
                    .when(error.is_some(), |this| {
                        this.border_1()
                            .border_color(cx.theme().danger)
                            .rounded(cx.theme().radius)
                    })
                    .child(
                        Input::new(input)
                            .id(SharedString::from(format!("segment-{num}-{key}")))
                            .aria_label(tr(language, text))
                            .small()
                            .bordered(error.is_none()),
                    ),
            )
            .when_some(
                error.filter(|_| key == "start" || row.start_error.is_none()),
                |this, error| {
                    this.child(
                        text_node(
                            format!("segment-{num}-error"),
                            error_text(error, duration, unit, language),
                        )
                        .text_sm()
                        .text_color(cx.theme().danger),
                    )
                },
            )
            .when_some(
                row.preview_message.filter(|(target, _)| *target == edge),
                |this, (_, error)| {
                    this.child(
                        text_node(
                            format!("segment-{num}-preview-message"),
                            error_text(FieldError::Range(error), duration, unit, language),
                        )
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                    )
                },
            )
    };

    let preview_button = |key: &str, edge: Edge| {
        Button::new(SharedString::from(format!("segment-{num}-{key}-preview")))
            .ghost()
            .xsmall()
            .flex_1()
            .min_w_0()
            .label(tr(language, Text::SegmentSetFromPreview))
            .disabled(!loaded)
            .on_click(
                cx.listener(move |this, _, window, cx| this.set_from_preview(id, edge, window, cx)),
            )
    };

    div()
        .id(SharedString::from(format!("segment-{num}")))
        .test_support()
        .aria_selected(row.selected)
        .v_flex()
        .min_w_0()
        .px_2()
        .py_1()
        .gap_1()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(if row.selected {
            cx.theme().primary
        } else {
            cx.theme().border
        })
        .on_click(cx.listener(move |this, _, _, cx| this.select_row(id, cx)))
        .child(
            div()
                .h_flex()
                .min_w_0()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .h_flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(
                            text_node(
                                format!("segment-{num}-name"),
                                tr_fmt(language, Text::SegmentName, &[&row.number.to_string()]),
                            )
                            .text_sm()
                            .font_semibold()
                            .truncate(),
                        )
                        .when(row.is_short, |this| {
                            this.child(
                                text_node(
                                    format!("segment-{num}-short"),
                                    tr(language, Text::SegmentShortHint),
                                )
                                .text_xs()
                                .text_color(cx.theme().muted_foreground),
                            )
                        }),
                )
                .child(
                    Button::new(SharedString::from(format!("segment-{num}-remove")))
                        .ghost()
                        .xsmall()
                        .flex_shrink_0()
                        .icon(AppIcon::Trash.icon())
                        .label(tr(language, Text::SegmentRemove))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.remove_row(id, window, cx)),
                        ),
                ),
        )
        .child(
            div()
                .h_flex()
                .min_w_0()
                .items_start()
                .gap_2()
                .child(field(
                    Edge::Start,
                    Text::SegmentStart,
                    &row.start,
                    row.start_error,
                ))
                .child(field(Edge::End, Text::SegmentEnd, &row.end, row.end_error)),
        )
        .child(
            div()
                .h_flex()
                .min_w_0()
                .gap_1()
                .child(preview_button("start", Edge::Start))
                .child(preview_button("end", Edge::End)),
        )
}
