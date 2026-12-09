//! Takes the user to the time field that stopped Process All.
use super::SegmentEditor;
use crate::commands::batch::InvalidField;
use gpui_kit::{px, App, Bounds, Context, Pixels, ScrollHandle, Window};
use std::{cell::Cell, rc::Rc};
use vaio_core::draft::list::{Edge, SegmentId};

/// The inspector's scroll position and the field it still has to bring into view.
#[derive(Clone, Default)]
pub(super) struct RevealScroll {
    handle: ScrollHandle,
    pending: Rc<Cell<Option<(SegmentId, Edge)>>>,
}

impl RevealScroll {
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

    /// Selects the source and row of the field that stopped Process All, focuses it and
    /// scrolls it into view.
    pub(in crate::ui::workspace) fn reveal(
        &mut self,
        field: &InvalidField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
