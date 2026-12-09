use super::list::{Edge, EditError, SegmentId};
use super::times::{FieldError, SourceTimes};
use crate::domain::segment::Segment;
use crate::domain::time::{TimeMs, TimeParseError, TimeUnit};

const D: TimeMs = TimeMs(52_700);
const S: TimeUnit = TimeUnit::Seconds;
const MS: TimeUnit = TimeUnit::Milliseconds;

/// A source with exactly these ranges, in the order given.
fn source(ranges: &[(u64, u64)]) -> (SourceTimes, Vec<SegmentId>) {
    let mut t = SourceTimes::default();
    let ids = ranges
        .iter()
        .map(|&(start, end)| {
            t.create_drag(TimeMs(start), TimeMs(end), D, MS)
                .expect("free range")
        })
        .collect();
    (t, ids)
}

fn ranges(t: &SourceTimes) -> Vec<(u64, u64)> {
    t.list()
        .segments()
        .iter()
        .map(|s| (s.start().0, s.end().0))
        .collect()
}

fn range_error(error: EditError) -> Option<FieldError> {
    Some(FieldError::Range(error))
}

#[test]
fn invalid_text_stays_in_view_until_the_pair_is_valid() {
    let (mut t, ids) = source(&[(0, 5_000)]);
    let id = ids[0];
    t.type_edge(id, Edge::Start, "20", S, D);
    assert_eq!(ranges(&t), [(0, 5_000)]);
    assert_eq!(t.text(id, Edge::Start, S), "20");
    assert_eq!(
        t.error(id, Edge::Start, D),
        range_error(EditError::NotIncreasing)
    );
    assert_eq!(t.error(id, Edge::End, D), None);
    assert_eq!(t.export_segments(D), None);
    t.type_edge(id, Edge::End, "30", S, D);
    assert_eq!(ranges(&t), [(20_000, 30_000)]);
    assert_eq!(t.first_error(D), None);
    assert_eq!(t.text(id, Edge::Start, S), "00:00:20");
    assert_eq!(
        t.export_segments(D),
        Some(vec![Segment::new(TimeMs(20_000), TimeMs(30_000))])
    );
}

#[test]
fn typed_52_then_switch_unit_keeps_stored_52_700() {
    let (mut t, ids) = source(&[(0, 52_700)]);
    let id = ids[0];
    assert_eq!(t.text(id, Edge::End, S), "00:00:52");
    t.type_edge(id, Edge::End, "00:00:52", S, D);
    assert_eq!(t.text(id, Edge::End, MS), "00:00:52.700");
    assert_eq!(ranges(&t), [(0, 52_700)]);
    t.type_edge(id, Edge::End, "52", S, D);
    assert_eq!(ranges(&t), [(0, 52_000)]);
}

#[test]
fn retyping_the_shown_value_drops_the_pending_text() {
    let (mut t, ids) = source(&[(10_000, 52_700)]);
    let id = ids[0];
    t.type_edge(id, Edge::End, "5", S, D);
    t.type_edge(id, Edge::End, "00:00:52", S, D);
    assert_eq!(ranges(&t), [(10_000, 52_700)]);
    assert_eq!(t.first_error(D), None);
}

#[test]
fn typed_end_after_the_clip_is_refused() {
    let (mut t, ids) = source(&[(0, 5_000)]);
    t.type_edge(ids[0], Edge::End, "53", S, D);
    assert_eq!(
        t.error(ids[0], Edge::End, D),
        range_error(EditError::BeyondDuration)
    );
}

#[test]
fn typed_overlap_is_an_error() {
    let (mut t, ids) = source(&[(0, 5_000), (10_000, 15_000)]);
    t.type_edge(ids[0], Edge::End, "11", S, D);
    assert_eq!(
        t.first_error(D),
        Some((ids[0], Edge::End, FieldError::Range(EditError::Overlaps)))
    );
}

#[test]
fn typed_fraction_in_seconds_is_a_parse_error() {
    let (mut t, ids) = source(&[(0, 5_000)]);
    t.type_edge(ids[0], Edge::End, "4.5", S, D);
    assert_eq!(
        t.error(ids[0], Edge::End, D),
        Some(FieldError::Parse(TimeParseError::Fraction))
    );
    assert_eq!(t.text(ids[0], Edge::End, MS), "4.5");
    t.type_edge(ids[0], Edge::End, "4.5", MS, D);
    assert_eq!(ranges(&t), [(0, 4_500)]);
}

#[test]
fn manual_edit_under_one_second_in_seconds_is_too_short() {
    let (mut t, ids) = source(&[(5_200, 5_600)]);
    t.type_edge(ids[0], Edge::Start, "5", S, D);
    assert_eq!(
        t.error(ids[0], Edge::Start, D),
        range_error(EditError::TooShort)
    );
    assert_eq!(ranges(&t), [(5_200, 5_600)]);
}

#[test]
fn manual_edit_under_one_second_is_allowed_at_the_clip_end() {
    let (mut t, ids) = source(&[(10_000, 52_700)]);
    t.type_edge(ids[0], Edge::Start, "52", S, D);
    assert_eq!(ranges(&t), [(52_000, 52_700)]);
    assert_eq!(t.first_error(D), None);
}

#[test]
fn removing_a_segment_clears_its_pending_text() {
    let (mut t, ids) = source(&[(0, 5_000), (10_000, 15_000)]);
    t.type_edge(ids[0], Edge::Start, "x", S, D);
    let removed = t.remove(ids[0]).expect("present");
    assert_eq!(t.first_error(D), None);
    assert_eq!(t.restore(removed), Ok(()));
    assert_eq!(t.text(ids[0], Edge::Start, S), "00:00:00");
}

#[test]
fn setting_an_edge_clears_only_its_pending_text() {
    let (mut t, ids) = source(&[(10_000, 15_000)]);
    let id = ids[0];
    let bad = |t: &mut SourceTimes| {
        t.type_edge(id, Edge::Start, "x", S, D);
        t.type_edge(id, Edge::End, "y", S, D);
    };
    bad(&mut t);
    t.drag_edge(id, Edge::Start, TimeMs(8_000), D, S);
    assert_eq!(t.text(id, Edge::Start, S), "00:00:08");
    assert_eq!(t.text(id, Edge::End, S), "y");
    bad(&mut t);
    assert_eq!(t.take_position(id, Edge::End, TimeMs(20_000), D, S), Ok(()));
    assert_eq!(t.text(id, Edge::Start, S), "x");
    assert_eq!(t.text(id, Edge::End, S), "00:00:20");
    bad(&mut t);
    assert_eq!(t.set_range(id, TimeMs(1_000), TimeMs(2_000), D), Ok(()));
    assert_eq!(t.first_error(D), None);
}

#[test]
fn refused_edit_keeps_the_pending_text() {
    let (mut t, ids) = source(&[(10_000, 15_000)]);
    t.type_edge(ids[0], Edge::End, "y", S, D);
    assert_eq!(
        t.take_position(ids[0], Edge::End, TimeMs(5_000), D, S),
        Err(EditError::NotIncreasing)
    );
    assert_eq!(t.text(ids[0], Edge::End, S), "y");
}

#[test]
fn text_that_becomes_valid_is_accepted() {
    let (mut t, ids) = source(&[(0, 5_000), (10_000, 15_000)]);
    t.type_edge(ids[0], Edge::End, "12", S, D);
    t.remove(ids[1]);
    assert_eq!(ranges(&t), [(0, 12_000)]);
    assert_eq!(t.first_error(D), None);
}

#[test]
fn text_waiting_for_the_other_edge_is_accepted_when_it_is_set() {
    let (mut t, ids) = source(&[(0, 5_000)]);
    t.type_edge(ids[0], Edge::Start, "x", S, D);
    t.type_edge(ids[0], Edge::End, "30", S, D);
    assert_eq!(ranges(&t), [(0, 5_000)]);
    t.drag_edge(ids[0], Edge::Start, TimeMs(1_000), D, S);
    assert_eq!(ranges(&t), [(1_000, 30_000)]);
    assert_eq!(t.first_error(D), None);
}

#[test]
fn nothing_to_export_without_segments() {
    assert_eq!(SourceTimes::default().export_segments(D), None);
}

#[test]
fn stored_endpoints_are_checked_against_the_current_duration() {
    let (t, ids) = source(&[(0, 5_000), (10_000, 15_000)]);
    let short = TimeMs(3_000);
    let beyond = range_error(EditError::BeyondDuration);
    assert_eq!(t.error(ids[0], Edge::Start, short), None);
    assert_eq!(t.error(ids[0], Edge::End, short), beyond);
    assert_eq!(t.error(ids[1], Edge::Start, short), beyond);
    assert_eq!(t.error(ids[1], Edge::End, short), beyond);
    assert_eq!(t.export_segments(short), None);
}

#[test]
fn pending_text_is_resolved_with_the_current_duration() {
    let (mut t, ids) = source(&[(0, 4_000)]);
    let id = ids[0];
    t.type_edge(id, Edge::End, "8", S, TimeMs(5_000));
    let longer = TimeMs(10_000);
    assert_eq!(t.text(id, Edge::End, S), "8");
    assert_eq!(t.error(id, Edge::End, longer), None);
    assert_eq!(
        t.export_segments(longer),
        Some(vec![Segment::new(TimeMs(0), TimeMs(8_000))])
    );
}

#[test]
fn competing_pending_edits_are_settled_by_segment_start() {
    // Repeated because an unstable order only shows up in some runs.
    for _ in 0..64 {
        let (mut t, ids) = source(&[(20_000, 25_000), (0, 5_000), (8_000, 9_000)]);
        let (late, early) = (ids[0], ids[1]);
        t.type_edge(early, Edge::End, "15", S, D);
        t.type_edge(late, Edge::Start, "7", S, D);
        t.remove(ids[2]);
        assert_eq!(ranges(&t), [(0, 15_000), (20_000, 25_000)]);
        assert_eq!(
            t.error(late, Edge::Start, D),
            range_error(EditError::Overlaps)
        );
    }
}
