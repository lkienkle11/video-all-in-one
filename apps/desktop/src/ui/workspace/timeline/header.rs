//! The line above the ruler: the timeline title and the total length kept by the segments.
use crate::ui::settings::label;
use gpui_kit::{component::StyledExt, div, prelude::*, IntoElement};
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    i18n::{tr, tr_fmt, Language, Text},
};

/// "Kept hh:mm:ss" for the segments given as `(start, end)`, or nothing without segments.
fn kept_label(
    spans: impl Iterator<Item = (TimeMs, TimeMs)>,
    language: Language,
    unit: TimeUnit,
) -> Option<String> {
    let total = spans
        .map(|(start, end)| end.0.saturating_sub(start.0))
        .reduce(u64::saturating_add)?;
    let time = TimeMs(total).format(unit);
    Some(tr_fmt(language, Text::TimelineKept, &[&time]))
}

pub(super) fn render(
    spans: impl Iterator<Item = (TimeMs, TimeMs)>,
    language: Language,
    unit: TimeUnit,
) -> impl IntoElement {
    div()
        .h_flex()
        .justify_between()
        .items_center()
        .text_xs()
        .child(label("timeline-title", tr(language, Text::TimelineTitle)).font_semibold())
        .when_some(kept_label(spans, language, unit), |this, kept| {
            this.child(label("timeline-kept", kept))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_total_is_shown() {
        let label = |spans: &[(u64, u64)]| {
            let spans = spans.iter().map(|&(a, b)| (TimeMs(a), TimeMs(b)));
            kept_label(spans, Language::English, TimeUnit::Seconds)
        };
        assert_eq!(label(&[(10_000, 30_000)]).as_deref(), Some("Kept 00:00:20"));
        assert_eq!(
            label(&[(0, 5_000), (10_000, 30_000)]).as_deref(),
            Some("Kept 00:00:25")
        );
        assert_eq!(label(&[]), None);
    }
}
