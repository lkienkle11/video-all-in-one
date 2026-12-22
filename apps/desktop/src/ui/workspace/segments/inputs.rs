use super::{reveal::RevealScroll, SegmentEditor};
use gpui_kit::{
    component::input::{InputEditsEvent, InputEvent, InputState},
    AppContext, Context, Entity, Focusable, Window,
};
use std::collections::HashMap;
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    draft::{
        list::{Edge, EditError, SegmentId},
        times::FieldError,
    },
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
    /// The row's start and end, for its length label.
    pub(super) span: (TimeMs, TimeMs),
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
    window: &Window,
    cx: &gpui_kit::App,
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
            let reveal_edge = scroll.pending_edge(id).or_else(|| {
                scroll.is_pending_focus().then(|| {
                    [Edge::Start, Edge::End].into_iter().find(|&edge| {
                        inputs
                            .input(edge)
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window)
                    })
                })?
            });
            Some(RowView {
                id,
                number: segment.number(),
                selected: draft.selected == Some(id),
                is_short: segment.segment().len_ms() < 1_000,
                span: (segment.start(), segment.end()),
                start_error: draft.times.error(id, Edge::Start, duration),
                end_error: draft.times.error(id, Edge::End, duration),
                preview_message: preview_message
                    .filter(|(row, _, _)| *row == id)
                    .map(|(_, edge, error)| (edge, error)),
                start: inputs.start.clone(),
                end: inputs.end.clone(),
                reveal: reveal_edge.map(|edge| (edge, scroll.clone())),
            })
        })
        .collect();
    (Some(duration), views)
}
