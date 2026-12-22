//! Renders one segment row using `SourceTimes` errors and unit-formatted fields.
use super::{inputs::RowView, text_node, SegmentEditor};
use crate::ui::icons::AppIcon;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
        ActiveTheme, Disableable, Sizable, StyledExt,
    },
    div,
    prelude::*,
    px, Anchor, Context, Entity, IntoElement, SharedString, TestSupportExt,
};
use vaio_core::{
    domain::time::{TimeMs, TimeParseError, TimeUnit},
    draft::{
        list::{AddError, Edge, EditError, SegmentId},
        times::FieldError,
    },
    i18n::{tr, tr_fmt, Language, Text},
};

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

/// The row's length: whole seconds in `Seconds` (the difference of the displayed starts and ends),
/// otherwise the exact difference with its fraction.
fn length_text(span: (TimeMs, TimeMs), unit: TimeUnit, language: Language) -> String {
    let (start, end) = span;
    let value = match unit {
        TimeUnit::Seconds => (end.floor_secs().0 / 1_000)
            .saturating_sub(start.floor_secs().0 / 1_000)
            .to_string(),
        TimeUnit::Milliseconds => format!("{:.3}", end.0.saturating_sub(start.0) as f64 / 1_000.0),
    };
    tr_fmt(language, Text::SegmentLength, &[&value])
}

fn set_from_preview_text(edge: Edge) -> Text {
    match edge {
        Edge::Start => Text::SegmentSetStartFromPreview,
        Edge::End => Text::SegmentSetEndFromPreview,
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
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                div()
                    .min_w_0()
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
            .small()
            .flex_1()
            .min_w_0()
            .min_h(px(32.))
            .label(tr(language, set_from_preview_text(edge)))
            .disabled(!loaded)
            .on_click(
                cx.listener(move |this, _, window, cx| this.set_from_preview(id, edge, window, cx)),
            )
    };
    let editor = cx.entity();
    let more_label = tr(language, Text::SegmentMoreActions);

    div()
        .id(SharedString::from(format!("segment-{num}")))
        .test_support()
        .aria_selected(row.selected)
        .v_flex()
        .min_w_0()
        .px_2()
        .py_1()
        .gap_1p5()
        .rounded(px(10.))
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
                        .overflow_hidden()
                        .items_center()
                        .gap_2()
                        .child(
                            text_node(
                                format!("segment-{num}-name"),
                                tr_fmt(language, Text::SegmentName, &[&row.number.to_string()]),
                            )
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_semibold(),
                        )
                        .child(
                            text_node(
                                format!("segment-{num}-length"),
                                length_text(row.span, unit, language),
                            )
                            .flex_none()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().primary),
                        )
                        .when(row.is_short, |this| {
                            this.child(
                                text_node(
                                    format!("segment-{num}-short"),
                                    tr(language, Text::SegmentShortHint),
                                )
                                .flex_none()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground),
                            )
                        }),
                )
                .child(
                    div()
                        .h_flex()
                        .flex_none()
                        .items_center()
                        .gap_1()
                        .when(compact, |this| {
                            let editor = editor.clone();
                            this.child(
                                Button::new(SharedString::from(format!("segment-{num}-more")))
                                    .ghost()
                                    .xsmall()
                                    .flex_none()
                                    .icon(AppIcon::DotsThree.icon())
                                    .accessibility_label(more_label)
                                    .tooltip(more_label)
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        move |menu, _, _| {
                                            menu.item(preview_menu_item(
                                                &editor,
                                                id,
                                                loaded,
                                                language,
                                                Text::SegmentSetStartFromPreview,
                                                Edge::Start,
                                            ))
                                            .item(
                                                preview_menu_item(
                                                    &editor,
                                                    id,
                                                    loaded,
                                                    language,
                                                    Text::SegmentSetEndFromPreview,
                                                    Edge::End,
                                                ),
                                            )
                                        },
                                    ),
                            )
                        })
                        .child(
                            Button::new(SharedString::from(format!("segment-{num}-remove")))
                                .ghost()
                                .xsmall()
                                .flex_none()
                                .icon(AppIcon::Trash.icon())
                                .label(tr(language, Text::SegmentRemove))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.remove_row(id, window, cx)
                                })),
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
        .when(!compact, |this| {
            this.child(
                div()
                    .h_flex()
                    .min_w_0()
                    .w_full()
                    .gap_1()
                    .child(preview_button("start", Edge::Start))
                    .child(preview_button("end", Edge::End)),
            )
        })
}

fn preview_menu_item(
    editor: &Entity<SegmentEditor>,
    id: SegmentId,
    loaded: bool,
    language: Language,
    text: Text,
    edge: Edge,
) -> PopupMenuItem {
    let editor = editor.clone();
    PopupMenuItem::new(tr(language, text))
        .disabled(!loaded)
        .on_click(move |_, window, cx| {
            editor.update(cx, |this, cx| this.set_from_preview(id, edge, window, cx));
        })
}
