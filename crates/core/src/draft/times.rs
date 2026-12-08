//! Typed time text over the segment list. Text the list cannot take stays here,
//! shown in its field, while the list keeps the last valid values.

use std::collections::HashMap;

use super::list::{long_enough, AddError, DraftList, DraftSegment, Edge, EditError, SegmentId};
use crate::domain::segment::Segment;
use crate::domain::time::{TimeMs, TimeParseError, TimeUnit};

/// Why a time field is in error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldError {
    /// The text is not a time in the unit it was typed in.
    Parse(TimeParseError),
    /// The time is readable but the segment cannot take it.
    Range(EditError),
}

/// Typed text not yet accepted, with the unit it was typed in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    text: String,
    unit: TimeUnit,
}

/// The segment list of one source with the text not yet accepted into it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceTimes {
    list: DraftList,
    pending: HashMap<(SegmentId, Edge), Pending>,
    /// The clip duration of the latest edit, for edits that are not given one.
    duration: TimeMs,
}

impl SourceTimes {
    /// The accepted segments.
    pub fn list(&self) -> &DraftList {
        &self.list
    }

    /// See [`DraftList::add_at`].
    ///
    /// # Errors
    /// As [`DraftList::add_at`].
    pub fn add_at(
        &mut self,
        at: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<SegmentId, AddError> {
        self.duration = duration;
        self.list.add_at(at, duration, unit)
    }

    /// See [`DraftList::create_drag`].
    ///
    /// # Errors
    /// As [`DraftList::create_drag`].
    pub fn create_drag(
        &mut self,
        anchor: TimeMs,
        to: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<SegmentId, AddError> {
        self.duration = duration;
        self.list.create_drag(anchor, to, duration, unit)
    }

    /// See [`DraftList::drag_edge`].
    pub fn drag_edge(
        &mut self,
        id: SegmentId,
        edge: Edge,
        to: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) {
        self.duration = duration;
        self.list.drag_edge(id, edge, to, duration, unit);
        self.pending.remove(&(id, edge));
        self.settle();
    }

    /// See [`DraftList::set_range`].
    ///
    /// # Errors
    /// As [`DraftList::set_range`].
    pub fn set_range(
        &mut self,
        id: SegmentId,
        start: TimeMs,
        end: TimeMs,
        duration: TimeMs,
    ) -> Result<(), EditError> {
        self.duration = duration;
        self.list.set_range(id, start, end, duration)?;
        self.forget(id);
        self.settle();
        Ok(())
    }

    /// See [`DraftList::take_position`].
    ///
    /// # Errors
    /// As [`DraftList::take_position`].
    pub fn take_position(
        &mut self,
        id: SegmentId,
        edge: Edge,
        position: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<(), EditError> {
        self.duration = duration;
        self.list
            .take_position(id, edge, position, duration, unit)?;
        self.pending.remove(&(id, edge));
        self.settle();
        Ok(())
    }

    /// See [`DraftList::remove`].
    pub fn remove(&mut self, id: SegmentId) -> Option<DraftSegment> {
        let removed = self.list.remove(id);
        self.forget(id);
        self.settle();
        removed
    }

    /// See [`DraftList::restore`].
    ///
    /// # Errors
    /// As [`DraftList::restore`].
    pub fn restore(&mut self, segment: DraftSegment) -> Result<(), EditError> {
        self.list.restore(segment)
    }

    /// Takes the text the user typed in a field. The segment changes only when
    /// both fields, typed or stored, make a valid range. The text of the value
    /// already shown changes nothing, so a hidden fraction survives.
    pub fn type_edge(
        &mut self,
        id: SegmentId,
        edge: Edge,
        text: &str,
        unit: TimeUnit,
        duration: TimeMs,
    ) {
        let Some(stored) = self.stored(id, edge) else {
            return;
        };
        if text.trim() == stored.format(unit) {
            self.pending.remove(&(id, edge));
        } else {
            let pending = Pending {
                text: text.to_owned(),
                unit,
            };
            self.pending.insert((id, edge), pending);
        }
        self.duration = duration;
        self.settle();
    }

    /// What the field shows: the pending text, or else the stored value in `unit`.
    pub fn text(&self, id: SegmentId, edge: Edge, unit: TimeUnit) -> String {
        match self.pending.get(&(id, edge)) {
            Some(pending) => pending.text.clone(),
            None => self
                .stored(id, edge)
                .map_or_else(String::new, |time| time.format(unit)),
        }
    }

    /// The error of one field in a clip of this `duration`: its pending text
    /// cannot be taken, or its stored value is past the end.
    pub fn error(&self, id: SegmentId, edge: Edge, duration: TimeMs) -> Option<FieldError> {
        self.resolved(duration).field_error(id, edge)
    }

    /// The first field in error, by segment start, then start before end.
    pub fn first_error(&self, duration: TimeMs) -> Option<(SegmentId, Edge, FieldError)> {
        self.resolved(duration).first_field_error()
    }

    /// The segments to export, or `None` when there are none or a field is in error.
    pub fn export_segments(&self, duration: TimeMs) -> Option<Vec<Segment>> {
        let resolved = self.resolved(duration);
        let segments = resolved.list.segments();
        if segments.is_empty() || resolved.first_field_error().is_some() {
            return None;
        }
        Some(segments.iter().map(DraftSegment::segment).collect())
    }

    fn stored(&self, id: SegmentId, edge: Edge) -> Option<TimeMs> {
        self.list.get(id).map(|segment| match edge {
            Edge::Start => segment.start(),
            Edge::End => segment.end(),
        })
    }

    /// A copy that has taken in the pending text this `duration` allows, so the
    /// reads agree with what the fields show.
    fn resolved(&self, duration: TimeMs) -> Self {
        let mut resolved = self.clone();
        resolved.duration = duration;
        resolved.settle();
        resolved
    }

    fn field_error(&self, id: SegmentId, edge: Edge) -> Option<FieldError> {
        let Some(pending) = self.pending.get(&(id, edge)) else {
            let stored = self.stored(id, edge)?;
            let past_the_end = match edge {
                Edge::Start => stored >= self.duration,
                Edge::End => stored > self.duration,
            };
            return past_the_end.then_some(FieldError::Range(EditError::BeyondDuration));
        };
        match TimeMs::parse_in(&pending.text, pending.unit) {
            Err(error) => Some(FieldError::Parse(error)),
            Ok(_) => self.candidate(id)?.err().map(FieldError::Range),
        }
    }

    fn first_field_error(&self) -> Option<(SegmentId, Edge, FieldError)> {
        self.list.segments().iter().find_map(|segment| {
            [Edge::Start, Edge::End].into_iter().find_map(|edge| {
                let id = segment.id();
                self.field_error(id, edge).map(|error| (id, edge, error))
            })
        })
    }

    /// The range the two fields ask for and whether the list can take it.
    /// `None` when a field cannot be read.
    fn candidate(&self, id: SegmentId) -> Option<Result<(TimeMs, TimeMs), EditError>> {
        let duration = self.duration;
        let mut unit = TimeUnit::Milliseconds;
        let mut value = |edge| match self.pending.get(&(id, edge)) {
            Some(pending) => {
                if pending.unit == TimeUnit::Seconds {
                    unit = TimeUnit::Seconds;
                }
                TimeMs::parse_in(&pending.text, pending.unit).ok()
            }
            None => self.stored(id, edge),
        };
        let (start, end) = (value(Edge::Start)?, value(Edge::End)?);
        Some(
            self.list
                .check(id, start, end, duration)
                .and_then(|()| long_enough(start, end, duration, unit))
                .map(|()| (start, end)),
        )
    }

    /// Accepts every pending text the list can now take. When two segments
    /// compete, the one that starts first wins.
    fn settle(&mut self) {
        loop {
            let ids: Vec<SegmentId> = self.list.segments().iter().map(DraftSegment::id).collect();
            if !ids.into_iter().any(|id| self.commit(id)) {
                return;
            }
        }
    }

    fn commit(&mut self, id: SegmentId) -> bool {
        let typed = [Edge::Start, Edge::End]
            .into_iter()
            .any(|edge| self.pending.contains_key(&(id, edge)));
        if !typed {
            return false;
        }
        let Some(Ok((start, end))) = self.candidate(id) else {
            return false;
        };
        if self.list.set_range(id, start, end, self.duration).is_err() {
            return false;
        }
        self.forget(id);
        true
    }

    fn forget(&mut self, id: SegmentId) {
        self.pending.remove(&(id, Edge::Start));
        self.pending.remove(&(id, Edge::End));
    }
}
