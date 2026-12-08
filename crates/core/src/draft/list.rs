//! The segment list: sorted by start, never overlapping; touching is allowed.

use crate::domain::segment::Segment;
use crate::domain::time::{TimeMs, TimeUnit};

/// Identifies a segment inside its `DraftList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SegmentId(pub u64);

/// One of the two ends of a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    /// Where the segment starts.
    Start,
    /// Where the segment stops.
    End,
}

/// A segment being edited. Its range is half-open, like [`Segment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DraftSegment {
    number: u64,
    start: TimeMs,
    end: TimeMs,
}

impl DraftSegment {
    /// The identity of the segment.
    pub fn id(&self) -> SegmentId {
        SegmentId(self.number)
    }

    /// The number in the shown name, from 1 in creation order.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// The first millisecond of the segment.
    pub fn start(&self) -> TimeMs {
        self.start
    }

    /// The millisecond where the segment stops.
    pub fn end(&self) -> TimeMs {
        self.end
    }

    /// The range that export consumes.
    pub fn segment(&self) -> Segment {
        Segment::new(self.start, self.end)
    }
}

/// Why a segment cannot be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddError {
    /// The position is at the end of the clip.
    AtEnd,
    /// The free space is too small.
    NoRoom,
    /// The position is inside a segment.
    Overlaps,
}

/// Why a range cannot be given to a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// The end is not after the start.
    NotIncreasing,
    /// The end is after the end of the clip.
    BeyondDuration,
    /// The range overlaps another segment.
    Overlaps,
    /// Edited in seconds, shorter than one second and not ending at the clip end.
    TooShort,
}

/// The length of a segment added at a position.
pub const DEFAULT_LENGTH: TimeMs = TimeMs(5_000);

const SECOND: u64 = 1_000;

/// The segments of one source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftList {
    segments: Vec<DraftSegment>,
    last_number: u64,
}

impl DraftList {
    /// The segments, sorted by start.
    pub fn segments(&self) -> &[DraftSegment] {
        &self.segments
    }

    /// The segment containing `time`.
    pub fn at(&self, time: TimeMs) -> Option<SegmentId> {
        self.segments
            .iter()
            .find(|s| s.start <= time && time < s.end)
            .map(DraftSegment::id)
    }

    /// Adds a segment of [`DEFAULT_LENGTH`] at `at`, shortened to the free space.
    ///
    /// # Errors
    /// `AtEnd` at or after the clip end, `Overlaps` inside a segment, and
    /// `NoRoom` when less than one second is free.
    pub fn add_at(
        &mut self,
        at: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<SegmentId, AddError> {
        if at >= duration {
            return Err(AddError::AtEnd);
        }
        if self.at(at).is_some() {
            return Err(AddError::Overlaps);
        }
        let (free_from, free_to) = self.gap(at, duration);
        // Measured before snapping, which would count time behind the position.
        if free_to.0.saturating_sub(at.0) < SECOND {
            return Err(AddError::NoRoom);
        }
        let start = snap(at, Edge::Start, unit).max(free_from);
        let end = TimeMs(start.0.saturating_add(DEFAULT_LENGTH.0)).min(free_to);
        Ok(self.push(start, end))
    }

    /// Creates a segment by dragging from `anchor` in empty space to `to`,
    /// stopping at the neighbours.
    ///
    /// # Errors
    /// `AtEnd` for an empty clip, `Overlaps` when `anchor` is inside a segment,
    /// and `NoRoom` when the drag covers nothing.
    pub fn create_drag(
        &mut self,
        anchor: TimeMs,
        to: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<SegmentId, AddError> {
        if duration.0 == 0 {
            return Err(AddError::AtEnd);
        }
        let anchor = anchor.min(duration);
        if self.at(anchor).is_some() {
            return Err(AddError::Overlaps);
        }
        let (free_from, free_to) = self.gap(anchor, duration);
        let to = to.max(free_from).min(free_to);
        if to == anchor {
            return Err(AddError::NoRoom);
        }
        let start = snap(anchor.min(to), Edge::Start, unit).max(free_from);
        let end = snap(anchor.max(to), Edge::End, unit).min(free_to);
        Ok(self.push(start, end))
    }

    /// Moves one handle, stopping at the neighbour and keeping the shortest
    /// length of `unit`. An unknown `id` does nothing.
    pub fn drag_edge(
        &mut self,
        id: SegmentId,
        edge: Edge,
        to: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) {
        let Some(index) = self.index(id) else {
            return;
        };
        let DraftSegment { start, end, .. } = self.segments[index];
        let shortest = match unit {
            TimeUnit::Seconds => SECOND,
            TimeUnit::Milliseconds => 1,
        };
        match edge {
            Edge::Start => {
                let free_from = match index.checked_sub(1) {
                    Some(previous) => self.segments[previous].end,
                    None => TimeMs(0),
                };
                // At the clip end a segment may be shorter than one second.
                let latest = if end >= duration {
                    duration.0.saturating_sub(1)
                } else {
                    end.0.saturating_sub(shortest)
                };
                let latest = snap(TimeMs(latest), Edge::Start, unit);
                let new_start = snap(to, Edge::Start, unit).min(latest).max(free_from);
                if new_start < end.min(duration) {
                    self.segments[index].start = new_start;
                }
            }
            Edge::End => {
                let free_to = self
                    .segments
                    .get(index + 1)
                    .map_or(duration, |next| next.start.min(duration));
                if free_to <= start {
                    return;
                }
                let earliest = TimeMs(start.0.saturating_add(shortest));
                let earliest = snap(earliest, Edge::End, unit);
                self.segments[index].end = snap(to, Edge::End, unit).max(earliest).min(free_to);
            }
        }
    }

    /// Sets both ends in milliseconds. An unknown `id` does nothing.
    ///
    /// # Errors
    /// The range is empty, ends after the clip or overlaps another segment.
    pub fn set_range(
        &mut self,
        id: SegmentId,
        start: TimeMs,
        end: TimeMs,
        duration: TimeMs,
    ) -> Result<(), EditError> {
        self.check(id, start, end, duration)?;
        if let Some(index) = self.index(id) {
            self.segments[index].start = start;
            self.segments[index].end = end;
            self.segments.sort_by_key(|s| s.start);
        }
        Ok(())
    }

    /// Sets one end from the preview position: in seconds the start rounds down
    /// and the end rounds up. An unknown `id` does nothing.
    ///
    /// # Errors
    /// As [`DraftList::set_range`], and `TooShort` in seconds.
    pub fn take_position(
        &mut self,
        id: SegmentId,
        edge: Edge,
        position: TimeMs,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<(), EditError> {
        let Some(index) = self.index(id) else {
            return Ok(());
        };
        let DraftSegment { start, end, .. } = self.segments[index];
        let position = position.min(duration);
        let rounded = snap(position, edge, unit).min(duration);
        let others = self.segments.iter().filter(|s| s.id() != id);
        // Rounding must not create an overlap the position itself does not have.
        let (start, end) = match edge {
            Edge::Start => {
                let before = others.map(|s| s.end).filter(|&e| e <= position).max();
                (before.map_or(rounded, |e| rounded.max(e)), end)
            }
            Edge::End => {
                let after = others.map(|s| s.start).filter(|&s| s >= position).min();
                (start, after.map_or(rounded, |s| rounded.min(s)))
            }
        };
        long_enough(start, end, duration, unit)?;
        self.set_range(id, start, end, duration)
    }

    /// Removes a segment and returns it, so it can be restored.
    pub fn remove(&mut self, id: SegmentId) -> Option<DraftSegment> {
        self.index(id).map(|index| self.segments.remove(index))
    }

    /// Puts a removed segment back.
    ///
    /// # Errors
    /// `Overlaps` when its range is taken or it is already in the list.
    pub fn restore(&mut self, segment: DraftSegment) -> Result<(), EditError> {
        if self.index(segment.id()).is_some()
            || self.taken(segment.id(), segment.start, segment.end)
        {
            return Err(EditError::Overlaps);
        }
        self.insert(segment);
        Ok(())
    }

    /// The segment with this `id`.
    pub(super) fn get(&self, id: SegmentId) -> Option<&DraftSegment> {
        self.segments.iter().find(|s| s.id() == id)
    }

    /// Whether segment `id` could take this range.
    pub(super) fn check(
        &self,
        id: SegmentId,
        start: TimeMs,
        end: TimeMs,
        duration: TimeMs,
    ) -> Result<(), EditError> {
        if start >= end {
            Err(EditError::NotIncreasing)
        } else if end > duration {
            Err(EditError::BeyondDuration)
        } else if self.taken(id, start, end) {
            Err(EditError::Overlaps)
        } else {
            Ok(())
        }
    }

    fn index(&self, id: SegmentId) -> Option<usize> {
        self.segments.iter().position(|s| s.id() == id)
    }

    fn taken(&self, id: SegmentId, start: TimeMs, end: TimeMs) -> bool {
        self.segments
            .iter()
            .any(|s| s.id() != id && s.start < end && start < s.end)
    }

    /// The free range around a position that is outside every segment.
    fn gap(&self, at: TimeMs, duration: TimeMs) -> (TimeMs, TimeMs) {
        let ends = self.segments.iter().map(|s| s.end);
        let starts = self.segments.iter().map(|s| s.start);
        (
            ends.filter(|&end| end <= at).max().unwrap_or(TimeMs(0)),
            // A saved segment may lie past the end of a shorter clip.
            starts
                .filter(|&start| start >= at)
                .min()
                .map_or(duration, |start| start.min(duration)),
        )
    }

    fn push(&mut self, start: TimeMs, end: TimeMs) -> SegmentId {
        self.last_number += 1;
        let segment = DraftSegment {
            number: self.last_number,
            start,
            end,
        };
        self.insert(segment);
        segment.id()
    }

    fn insert(&mut self, segment: DraftSegment) {
        let index = self.segments.partition_point(|s| s.start < segment.start);
        self.segments.insert(index, segment);
    }
}

/// In seconds an edited segment lasts at least one second, unless it ends with the clip.
pub(super) fn long_enough(
    start: TimeMs,
    end: TimeMs,
    duration: TimeMs,
    unit: TimeUnit,
) -> Result<(), EditError> {
    // A range that does not increase is reported as such by `check`.
    let short = start < end && end.0 - start.0 < SECOND;
    if unit == TimeUnit::Seconds && short && end != duration {
        return Err(EditError::TooShort);
    }
    Ok(())
}

/// Rounds to the unit: a start goes down and an end goes up.
fn snap(time: TimeMs, edge: Edge, unit: TimeUnit) -> TimeMs {
    match (unit, edge) {
        (TimeUnit::Milliseconds, _) => time,
        (TimeUnit::Seconds, Edge::Start) => time.floor_secs(),
        (TimeUnit::Seconds, Edge::End) => time.ceil_secs(),
    }
}
