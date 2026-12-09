//! Segment rows driven by the core `SourceTimes` draft model.
mod inputs;
mod reveal;
mod row;

pub(super) use super::export_panel::text_node;
use super::preview::PreviewView;
use crate::{state::AppState, ui::settings::SettingsView};
use gpui_kit::{
    component::{button::Button, input::InputState, ActiveTheme, Disableable, Sizable, StyledExt},
    div,
    prelude::*,
    App, Context, Entity, Focusable, IntoElement, Render, Subscription, TestSupportExt, Window,
};
use inputs::RowInputs;
pub(in crate::ui::workspace) use reveal::DetailsTabChanged;
pub(super) use row::add_error_text;
use std::{collections::HashMap, path::PathBuf};
use vaio_core::{
    domain::{
        segment::Segment,
        time::{TimeMs, TimeUnit},
    },
    draft::list::{AddError, Edge, EditError, SegmentId},
    draft::times::SourceTimes,
    i18n::{tr, Text},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::ui::workspace) enum DetailsTab {
    #[default]
    Segments = 0,
    Export = 1,
}

pub(super) struct SegmentEditor {
    state: Entity<AppState>,
    settings: Entity<SettingsView>,
    preview: Entity<PreviewView>,
    rows: HashMap<SegmentId, RowInputs>,
    source: Option<PathBuf>,
    unit: TimeUnit,
    editing: Option<(SegmentId, Edge, TimeMs)>,
    add_hint: Option<AddError>,
    preview_message: Option<(SegmentId, Edge, EditError, SourceTimes)>,
    scroll: reveal::RevealScroll,
    active_tab: DetailsTab,
    preview_loaded: bool,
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
        let unit = settings.read(cx).time_unit();
        let preview_loaded = preview.read(cx).loaded();
        let subscriptions = vec![
            cx.observe_in(&state, window, |this, _, window, cx| {
                this.sync_rows(window, cx);
                cx.notify();
            }),
            cx.observe_in(&settings, window, |this, _, window, cx| {
                let unit = this.settings.read(cx).time_unit();
                if this.unit != unit {
                    this.unit = unit;
                    this.editing = None;
                    this.state
                        .update(cx, |state, cx| state.revalidate_draft_times(unit, cx));
                }
                this.sync_rows(window, cx);
                cx.notify();
            }),
            cx.observe(&preview, |this, preview, cx| {
                let loaded = preview.read(cx).loaded();
                if this.preview_loaded != loaded {
                    this.preview_loaded = loaded;
                    cx.notify();
                }
            }),
        ];
        let mut editor = Self {
            state,
            settings,
            preview,
            rows: HashMap::new(),
            source,
            unit,
            editing: None,
            add_hint: None,
            preview_message: None,
            scroll: Default::default(),
            active_tab: DetailsTab::Segments,
            preview_loaded,
            _subscriptions: subscriptions,
        };
        editor.sync_rows(window, cx);
        editor
    }

    /// Validated export segments for the selected source, or `None` when empty or invalid.
    pub(super) fn segments(&self, cx: &App) -> Option<Vec<Segment>> {
        let state = self.state.read(cx);
        let duration = state.selected()?.info().duration;
        state.selected_times()?.export_segments(duration)
    }

    fn selected_source(&self, cx: &App) -> Option<(PathBuf, TimeMs)> {
        let selected = self.state.read(cx).selected()?;
        Some((selected.path().to_owned(), selected.info().duration))
    }

    fn sync_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = selected_path(&self.state, cx);
        let unit = self.settings.read(cx).time_unit();
        let state = self.state.read(cx);
        let draft = selected.as_deref().and_then(|path| state.draft(path));
        let message_times = self.preview_message.as_ref().map(|(.., times)| times);
        if selected != self.source || message_times != draft.map(|draft| &draft.times) {
            self.preview_message = None;
        }
        if selected != self.source {
            self.editing = None;
            self.source = selected;
            self.rows.clear();
            self.add_hint = None;
        }
        let Some(desired) = inputs::desired_texts(state, unit) else {
            self.rows.clear();
            return;
        };
        self.rows
            .retain(|id, _| desired.iter().any(|(kept, _, _)| kept == id));
        for (id, start_text, end_text) in desired {
            if let Some(row) = self.rows.get(&id) {
                for (input, text) in [(&row.start, start_text), (&row.end, end_text)] {
                    let state = input.read(cx);
                    if !state.focus_handle(cx).is_focused(window) && state.value().as_ref() != text
                    {
                        input.update(cx, |input, cx| input.set_value(text, window, cx));
                    }
                }
            } else {
                let row = RowInputs::new(id, start_text, end_text, window, cx);
                self.rows.insert(id, row);
            }
        }
    }

    fn on_input_change(
        &mut self,
        id: SegmentId,
        edge: Edge,
        input: &Entity<InputState>,
        text: &str,
        replaces_field: bool,
        cx: &mut Context<Self>,
    ) {
        let Some((path, duration)) = self.selected_source(cx) else {
            return;
        };
        if self.source.as_deref() != Some(&path) {
            return;
        }
        if self.rows.get(&id).map(|row| row.input(edge)) != Some(input) {
            return;
        }
        self.add_hint = None;
        let unit = self.settings.read(cx).time_unit();
        self.editing = self.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                let times = &mut draft.times;
                let segment = times.list().segments().iter().find(|s| s.id() == id)?;
                let stored = match edge {
                    Edge::Start => segment.start(),
                    Edge::End => segment.end(),
                };
                let original = self
                    .editing
                    .filter(|(active, field, _)| !replaces_field && (*active, *field) == (id, edge))
                    .map_or(stored, |(_, _, original)| original);
                let exact = TimeUnit::Milliseconds;
                if text == original.format(unit) {
                    times.type_edge(id, edge, &original.format(exact), exact, duration);
                } else {
                    times.type_edge(id, edge, text, unit, duration);
                    if stored != original && times.error(id, edge, duration).is_some() {
                        // Restore the edge from before the valid prefix, keeping the invalid text.
                        times.type_edge(id, edge, &original.format(exact), exact, duration);
                        times.type_edge(id, edge, text, unit, duration);
                    }
                }
                Some((id, edge, original))
            })
        });
        cx.notify();
    }

    fn on_input_blur(&mut self, id: SegmentId, edge: Edge, input: &Entity<InputState>) {
        if self.is_editing(id, edge)
            && self
                .rows
                .get(&id)
                .is_some_and(|row| row.input(edge) == input)
        {
            self.editing = None;
        }
    }

    fn is_editing(&self, id: SegmentId, edge: Edge) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|(active, field, _)| (*active, *field) == (id, edge))
    }

    fn add_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((path, duration)) = self.selected_source(cx) else {
            return;
        };
        let preview = self.preview.read(cx);
        let position = preview.loaded().then(|| preview.position());
        let unit = self.settings.read(cx).time_unit();
        let result = self.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                let id = match position {
                    Some(position) => draft.times.add_at(position, duration, unit),
                    None => draft.add_in_first_gap(duration, unit),
                }?;
                draft.selected = Some(id);
                Ok::<_, AddError>(())
            })
        });
        self.add_hint = result.err();
        self.sync_rows(window, cx);
        cx.notify();
    }

    /// Asks to delete the row's segment; the same dialog as the Delete key.
    pub(super) fn remove_row(
        &mut self,
        id: SegmentId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((path, _)) = self.selected_source(cx) else {
            return;
        };
        self.add_hint = None;
        super::timeline::delete::request(&self.state, &self.settings, path, id, window, cx);
        cx.notify();
    }

    pub(super) fn select_row(&mut self, id: SegmentId, cx: &mut Context<Self>) {
        let Some((path, _)) = self.selected_source(cx) else {
            return;
        };
        self.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                if draft
                    .times
                    .list()
                    .segments()
                    .iter()
                    .any(|segment| segment.id() == id)
                {
                    draft.selected = Some(id);
                }
            });
        });
    }

    pub(super) fn set_from_preview(
        &mut self,
        id: SegmentId,
        edge: Edge,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = self.preview.read(cx);
        if !preview.loaded() {
            return;
        }
        let position = preview.shown_position();
        let Some((path, duration)) = self.selected_source(cx) else {
            return;
        };
        if self.is_editing(id, edge) {
            self.editing = None;
        }
        let unit = self.settings.read(cx).time_unit();
        self.add_hint = None;
        let result = self.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                draft
                    .times
                    .take_position(id, edge, position, duration, unit)
            })
        });
        let draft = self.state.read(cx).draft(&path);
        self.preview_message = match result {
            Ok(()) => {
                if let (Some(row), Some(draft)) = (self.rows.get(&id), draft) {
                    let text = draft.times.text(id, edge, unit);
                    let input = row.input(edge);
                    if input.read(cx).value().as_ref() != text {
                        input.update(cx, |input, cx| input.set_value(text, window, cx));
                    }
                }
                None
            }
            Err(error) => draft.map(|draft| (id, edge, error, draft.times.clone())),
        };
        self.sync_rows(window, cx);
        cx.notify();
    }
}

fn selected_path(state: &Entity<AppState>, cx: &App) -> Option<PathBuf> {
    state.read(cx).selected().map(|s| s.path().to_owned())
}
impl Render for SegmentEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let language = settings.language();
        let unit = settings.time_unit();
        let loaded = self.preview.read(cx).loaded();
        let compact = super::layout::layout_for_window(window).details_tabs;
        let message = self
            .preview_message
            .as_ref()
            .map(|&(id, edge, error, _)| (id, edge, error));
        let (duration, rows_data) = inputs::collect_rows(
            &self.rows,
            self.state.read(cx),
            message,
            &self.scroll,
            window,
            cx,
        );
        let duration_present = duration.is_some();
        let clip_duration = duration.unwrap_or_default();
        let rows: Vec<_> = rows_data
            .into_iter()
            .map(|data| row::render(data, clip_duration, unit, loaded, compact, language, cx))
            .collect();
        let empty = rows.is_empty();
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
            .when(empty, |this| {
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
                    .min_w_0()
                    .label(tr(language, Text::SegmentAdd))
                    .disabled(!duration_present)
                    .on_click(cx.listener(|this, _, window, cx| this.add_row(window, cx))),
            )
            .when_some(self.add_hint, |this, err| {
                this.child(
                    text_node("segment-add-hint", row::add_error_text(err, language))
                        .text_sm()
                        .text_color(cx.theme().muted_foreground),
                )
            })
    }
}
