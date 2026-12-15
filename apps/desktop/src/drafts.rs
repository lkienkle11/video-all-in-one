//! In-memory segment and export drafts for each source in the workspace.
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, OutputFormat},
        time::{TimeMs, TimeUnit},
    },
    draft::{
        list::{AddError, Edge, SegmentId},
        times::SourceTimes,
    },
};

/// What the user has edited and chosen for one source: segment times and export options.
/// A source the user has not configured has no draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDraft {
    pub times: SourceTimes,
    pub cut: CutMode,
    pub mode: ExportMode,
    pub format: OutputFormat,
    /// Empty means the default output folder of the source.
    pub folder: String,
    /// Empty means the source's file name without its extension.
    pub stem: String,
    pub selected: Option<SegmentId>,
}

impl Default for SourceDraft {
    fn default() -> Self {
        Self {
            times: SourceTimes::default(),
            cut: CutMode::Fast,
            mode: ExportMode::Separate,
            format: OutputFormat::Source,
            folder: String::new(),
            stem: String::new(),
            selected: None,
        }
    }
}

impl SourceDraft {
    pub(crate) fn revalidate_times(&mut self, duration: TimeMs, unit: TimeUnit) {
        let previous = self.times.clone();
        for segment in previous.list().segments() {
            let id = segment.id();
            for edge in [Edge::Start, Edge::End] {
                let text = previous.text(id, edge, TimeUnit::Seconds);
                // Pending text is returned verbatim in either unit.
                if text == previous.text(id, edge, TimeUnit::Milliseconds) {
                    self.times.type_edge(id, edge, &text, unit, duration);
                }
            }
        }
    }

    pub(crate) fn add_in_first_gap(
        &mut self,
        duration: TimeMs,
        unit: TimeUnit,
    ) -> Result<SegmentId, AddError> {
        if duration == TimeMs(0) {
            return Err(AddError::AtEnd);
        }
        let mut start = TimeMs(0);
        for segment in self.times.list().segments() {
            if segment.start().min(duration).0.saturating_sub(start.0) >= 1_000 {
                return self.times.add_at(start, duration, unit);
            }
            start = segment.end();
        }
        if duration.0.saturating_sub(start.0) < 1_000 {
            return Err(AddError::NoRoom);
        }
        self.times.add_at(start, duration, unit)
    }
}
