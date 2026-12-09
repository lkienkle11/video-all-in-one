//! Takes the user to the time field that stopped Process All.
use super::SegmentEditor;
use crate::commands::batch::InvalidField;
use gpui_kit::{
    px, App, Bounds, Context, Div, EventEmitter, FocusHandle, Pixels, ScrollHandle, Window,
};
use std::{cell::Cell, rc::Rc};
use vaio_core::draft::list::{Edge, SegmentId};

/// Emitted when `SegmentEditor`'s active details tab changes.
pub(in crate::ui::workspace) struct DetailsTabChanged;

impl EventEmitter<DetailsTabChanged> for SegmentEditor {}

/// The inspector's scroll position and the field it still has to bring into view.
#[derive(Clone, Default)]
pub(in crate::ui::workspace) struct RevealScroll {
    handle: ScrollHandle,
    pending: Rc<Cell<Option<(SegmentId, Edge)>>>,
    pending_focus: Rc<Cell<bool>>,
}

impl RevealScroll {
    /// Resets the scroll position to the top when switching details tabs.
    pub(super) fn reset(&self) {
        self.handle.set_offset(Default::default());
    }

    /// Requests that whichever inspector field currently holds focus be scrolled into view
    /// once its tabbed bounds are known.
    pub(in crate::ui::workspace) fn request_focus_reveal(&self) {
        self.pending_focus.set(true);
    }

    /// Returns whether a focus-triggered reveal is pending.
    pub(super) fn is_pending_focus(&self) -> bool {
        self.pending_focus.get()
    }

    /// Clears any unconsumed focus-triggered reveal after layout prepaint completes.
    pub(in crate::ui::workspace) fn clear_focus_reveal(&self) {
        self.pending_focus.set(false);
    }

    /// Attaches a prepaint reveal hook to `el` when a focus reveal is pending and `focus`
    /// contains the currently focused element.
    pub(in crate::ui::workspace) fn reveal_focused(
        &self,
        el: Div,
        focus: &FocusHandle,
        window: &Window,
        cx: &App,
    ) -> Div {
        if !self.pending_focus.get() || !focus.contains_focused(window, cx) {
            return el;
        }
        let scroll = self.clone();
        el.on_children_prepainted(move |parts, window, cx| {
            scroll.bring_into_view(&parts, window, cx);
        })
    }

    /// The field of row `id` that still has to be scrolled to.
    pub(super) fn pending_edge(&self, id: SegmentId) -> Option<Edge> {
        let (row, edge) = self.pending.get()?;
        (row == id).then_some(edge)
    }

    /// Scrolls just far enough to show the pending field, once. Call it while the field is
    /// being prepainted: only then is its place known, also right after a change of source.
    pub(super) fn bring_into_view(
        &self,
        parts: &[Bounds<Pixels>],
        window: &mut Window,
        cx: &mut App,
    ) {
        self.pending.set(None);
        self.pending_focus.set(false);
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            return;
        };
        let view = self.handle.bounds();
        // The top wins when the field with its message is taller than the view.
        let shift = if first.top() < view.top() {
            view.top() - first.top()
        } else {
            -(last.bottom() - view.bottom())
                .max(px(0.))
                .min(first.top() - view.top())
        };
        if shift == px(0.) {
            return;
        }
        let mut offset = self.handle.offset();
        offset.y += shift;
        self.handle.set_offset(offset);
        // A refresh requested while drawing is ignored, so ask for the next frame afterwards.
        window.defer(cx, |window, _| window.refresh());
    }
}

impl SegmentEditor {
    /// The handle the surrounding scroll area must track for [`Self::reveal`] to scroll it.
    pub(in crate::ui::workspace) fn scroll_handle(&self) -> &ScrollHandle {
        &self.scroll.handle
    }

    /// Shared scroll-reveal helper for inspector fields inside the same scroll area.
    pub(in crate::ui::workspace) fn reveal_scroll(&self) -> RevealScroll {
        self.scroll.clone()
    }

    pub(in crate::ui::workspace) fn active_tab(&self) -> super::DetailsTab {
        self.active_tab
    }

    pub(in crate::ui::workspace) fn set_active_tab(
        &mut self,
        tab: super::DetailsTab,
        cx: &mut Context<Self>,
    ) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.scroll.reset();
            cx.emit(DetailsTabChanged);
            cx.notify();
        }
    }

    /// Updates the active tab during render synchronization without emitting notifications.
    pub(in crate::ui::workspace) fn select_tab_silent(&mut self, tab: super::DetailsTab) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.scroll.reset();
        }
    }

    /// Selects the Segments tab, source and row of the field that stopped Process All,
    /// focuses it and scrolls it into view.
    pub(in crate::ui::workspace) fn reveal(
        &mut self,
        field: &InvalidField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_active_tab(super::DetailsTab::Segments, cx);
        let source = &field.source;
        if self.source.as_ref() != Some(source) {
            self.state
                .update(cx, |state, cx| state.select(source.clone(), cx));
            self.preview
                .update(cx, |preview, cx| preview.load(source.clone(), window, cx));
        }
        self.select_row(field.segment, cx);
        self.sync_rows(window, cx);
        if let Some(row) = self.rows.get(&field.segment) {
            row.input(field.edge)
                .update(cx, |input, cx| input.focus(window, cx));
            self.scroll.pending.set(Some((field.segment, field.edge)));
        }
        cx.notify();
    }
}
