use super::list::*;
use crate::domain::segment::Segment;
use crate::domain::time::{TimeMs, TimeUnit};
use proptest::prelude::*;

const D: TimeMs = TimeMs(52_700);
const S: TimeUnit = TimeUnit::Seconds;
const MS: TimeUnit = TimeUnit::Milliseconds;

/// A list with exactly these ranges, in the order given.
fn list(ranges: &[(u64, u64)]) -> (DraftList, Vec<SegmentId>) {
    let mut list = DraftList::default();
    let ids = ranges
        .iter()
        .map(|&(start, end)| {
            list.create_drag(TimeMs(start), TimeMs(end), D, MS)
                .expect("free range")
        })
        .collect();
    (list, ids)
}

fn ranges(list: &DraftList) -> Vec<(u64, u64)> {
    list.segments()
        .iter()
        .map(|s| (s.start().0, s.end().0))
        .collect()
}

#[test]
fn add_uses_five_seconds() {
    let (mut l, _) = list(&[]);
    let id = l.add_at(TimeMs(10_000), D, S).expect("added");
    assert_eq!(ranges(&l), [(10_000, 15_000)]);
    let added = l.segments()[0];
    assert_eq!((added.id(), added.number()), (id, 1));
    assert_eq!(
        added.segment(),
        Segment::new(TimeMs(10_000), TimeMs(15_000))
    );
}

#[test]
fn add_is_shortened_to_the_gap() {
    let (mut l, _) = list(&[(12_000, 20_000)]);
    l.add_at(TimeMs(10_000), D, S).expect("added");
    assert_eq!(ranges(&l), [(10_000, 12_000), (12_000, 20_000)]);
}

#[test]
fn add_refused_when_gap_under_one_second() {
    let (mut l, _) = list(&[(10_500, 20_000)]);
    assert_eq!(l.add_at(TimeMs(10_000), D, S), Err(AddError::NoRoom));
    assert_eq!(ranges(&l), [(10_500, 20_000)]);
}

#[test]
fn add_refused_inside_a_segment_or_at_the_end() {
    let (mut l, _) = list(&[(10_000, 20_000)]);
    assert_eq!(l.add_at(TimeMs(15_000), D, S), Err(AddError::Overlaps));
    assert_eq!(l.add_at(D, D, S), Err(AddError::AtEnd));
    let mut empty = DraftList::default();
    assert_eq!(
        empty.add_at(TimeMs(0), TimeMs(600), S),
        Err(AddError::NoRoom)
    );
    assert_eq!(empty.add_at(TimeMs(0), TimeMs(0), S), Err(AddError::AtEnd));
    assert!(empty.segments().is_empty());
}

#[test]
fn drag_stops_at_the_neighbour() {
    let (mut l, _) = list(&[(20_000, 30_000)]);
    l.create_drag(TimeMs(10_000), TimeMs(25_000), D, S)
        .expect("created");
    assert_eq!(ranges(&l), [(10_000, 20_000), (20_000, 30_000)]);
}

#[test]
fn drag_backwards_stops_at_the_neighbour() {
    let (mut l, _) = list(&[(10_000, 20_000)]);
    l.create_drag(TimeMs(30_000), TimeMs(15_000), D, S)
        .expect("created");
    assert_eq!(ranges(&l), [(10_000, 20_000), (20_000, 30_000)]);
}

#[test]
fn drag_from_inside_a_segment_is_refused() {
    let (mut l, _) = list(&[(10_000, 20_000)]);
    assert_eq!(
        l.create_drag(TimeMs(15_000), TimeMs(30_000), D, S),
        Err(AddError::Overlaps)
    );
}

#[test]
fn drag_without_movement_creates_nothing() {
    let mut l = DraftList::default();
    assert_eq!(
        l.create_drag(TimeMs(10_400), TimeMs(10_400), D, S),
        Err(AddError::NoRoom)
    );
    assert!(l.segments().is_empty());
}

#[test]
fn drag_in_seconds_covers_whole_seconds_up_to_the_clip_end() {
    let mut l = DraftList::default();
    l.create_drag(TimeMs(50_400), TimeMs(60_000), D, S)
        .expect("created");
    assert_eq!(ranges(&l), [(50_000, 52_700)]);
}

#[test]
fn edge_drag_edits_in_place_and_never_overlaps() {
    let (mut l, ids) = list(&[(0, 5_000), (10_000, 15_000)]);
    l.drag_edge(ids[0], Edge::End, TimeMs(12_000), D, S);
    assert_eq!(ranges(&l), [(0, 10_000), (10_000, 15_000)]);
    l.drag_edge(ids[1], Edge::Start, TimeMs(3_000), D, S);
    assert_eq!(ranges(&l), [(0, 10_000), (10_000, 15_000)]);
}

#[test]
fn edge_drag_in_seconds_keeps_one_second() {
    let (mut l, ids) = list(&[(10_000, 20_000)]);
    l.drag_edge(ids[0], Edge::End, TimeMs(0), D, S);
    assert_eq!(ranges(&l), [(10_000, 11_000)]);
    l.drag_edge(ids[0], Edge::Start, TimeMs(40_000), D, S);
    assert_eq!(ranges(&l), [(10_000, 11_000)]);
}

#[test]
fn edge_drag_in_milliseconds_keeps_one_millisecond() {
    let (mut l, ids) = list(&[(10_000, 20_000)]);
    l.drag_edge(ids[0], Edge::Start, TimeMs(40_000), D, MS);
    assert_eq!(ranges(&l), [(19_999, 20_000)]);
}

#[test]
fn seconds_snaps_milliseconds_does_not() {
    let mut seconds = DraftList::default();
    seconds.add_at(TimeMs(10_400), D, S).expect("added");
    assert_eq!(ranges(&seconds), [(10_000, 15_000)]);
    let mut millis = DraftList::default();
    millis.add_at(TimeMs(10_400), D, MS).expect("added");
    assert_eq!(ranges(&millis), [(10_400, 15_400)]);
}

#[test]
fn snap_clamps_to_a_fractional_neighbour() {
    let (mut l, _) = list(&[(5_000, 9_600)]);
    l.add_at(TimeMs(9_800), D, S).expect("added");
    assert_eq!(ranges(&l), [(5_000, 9_600), (9_600, 14_600)]);
}

#[test]
fn take_position_rounds_and_clamps_to_duration() {
    let (mut l, ids) = list(&[(0, 20_000)]);
    assert_eq!(l.take_position(ids[0], Edge::End, D, D, S), Ok(()));
    assert_eq!(ranges(&l), [(0, 52_700)]);
    assert_eq!(
        l.take_position(ids[0], Edge::Start, TimeMs(10_900), D, S),
        Ok(())
    );
    assert_eq!(ranges(&l), [(10_000, 52_700)]);
    assert_eq!(
        l.take_position(ids[0], Edge::End, TimeMs(30_100), D, S),
        Ok(())
    );
    assert_eq!(ranges(&l), [(10_000, 31_000)]);
}

#[test]
fn take_position_rounding_clamps_to_fractional_neighbours() {
    let (mut l, ids) = list(&[(0, 9_600), (20_000, 25_000), (30_400, 40_000)]);
    assert_eq!(
        l.take_position(ids[1], Edge::Start, TimeMs(9_800), D, S),
        Ok(())
    );
    assert_eq!(
        l.take_position(ids[1], Edge::End, TimeMs(30_200), D, S),
        Ok(())
    );
    assert_eq!(l.segments()[1].segment().len_ms(), 20_800);
}

#[test]
fn take_position_inside_a_neighbour_is_refused() {
    let (mut l, ids) = list(&[(0, 9_600), (20_000, 25_000)]);
    assert_eq!(
        l.take_position(ids[1], Edge::Start, TimeMs(5_000), D, S),
        Err(EditError::Overlaps)
    );
    assert_eq!(ranges(&l), [(0, 9_600), (20_000, 25_000)]);
}

#[test]
fn take_position_in_seconds_refuses_under_one_second() {
    let (mut l, ids) = list(&[(5_000, 5_600)]);
    assert_eq!(
        l.take_position(ids[0], Edge::Start, TimeMs(5_100), D, S),
        Err(EditError::TooShort)
    );
}

#[test]
fn stored_fraction_is_valid() {
    let (mut l, ids) = list(&[(0, 5_000)]);
    assert_eq!(l.set_range(ids[0], TimeMs(5_200), TimeMs(5_600), D), Ok(()));
    assert_eq!(ranges(&l), [(5_200, 5_600)]);
}

#[test]
fn set_range_refuses_bad_ranges_and_changes_nothing() {
    let (mut l, ids) = list(&[(0, 5_000), (10_000, 15_000)]);
    let mut set = |start, end| l.set_range(ids[0], TimeMs(start), TimeMs(end), D);
    assert_eq!(set(3_000, 3_000), Err(EditError::NotIncreasing));
    assert_eq!(set(3_000, 52_701), Err(EditError::BeyondDuration));
    assert_eq!(set(3_000, 10_001), Err(EditError::Overlaps));
    assert_eq!(ranges(&l), [(0, 5_000), (10_000, 15_000)]);
}

#[test]
fn set_range_keeps_the_list_sorted() {
    let (mut l, ids) = list(&[(0, 5_000), (10_000, 15_000)]);
    assert_eq!(
        l.set_range(ids[0], TimeMs(20_000), TimeMs(25_000), D),
        Ok(())
    );
    assert_eq!(ranges(&l), [(10_000, 15_000), (20_000, 25_000)]);
    assert_eq!(l.segments()[1].id(), ids[0]);
}

#[test]
fn at_finds_the_segment_over_a_half_open_range() {
    let (l, ids) = list(&[(0, 5_000), (5_000, 8_000)]);
    assert_eq!(l.at(TimeMs(4_999)), Some(ids[0]));
    assert_eq!(l.at(TimeMs(5_000)), Some(ids[1]));
    assert_eq!(l.at(TimeMs(8_000)), None);
}

#[test]
fn restore_puts_a_removed_segment_back() {
    let (mut l, ids) = list(&[(0, 5_000), (10_000, 15_000)]);
    let removed = l.remove(ids[0]).expect("present");
    assert_eq!(l.remove(ids[0]), None);
    assert_eq!(l.restore(removed), Ok(()));
    assert_eq!(ranges(&l), [(0, 5_000), (10_000, 15_000)]);
    assert_eq!(l.restore(removed), Err(EditError::Overlaps));
}

#[test]
fn restore_refused_when_range_is_taken() {
    let (mut l, ids) = list(&[(0, 5_000)]);
    let removed = l.remove(ids[0]).expect("present");
    l.add_at(TimeMs(2_000), D, S).expect("added");
    assert_eq!(l.restore(removed), Err(EditError::Overlaps));
    assert_eq!(ranges(&l), [(2_000, 7_000)]);
}

#[test]
fn names_are_not_reused() {
    let mut l = DraftList::default();
    let first = l.add_at(TimeMs(0), D, S).expect("added");
    l.add_at(TimeMs(10_000), D, S).expect("added");
    l.remove(first);
    l.add_at(TimeMs(20_000), D, S).expect("added");
    let numbers: Vec<u64> = l.segments().iter().map(DraftSegment::number).collect();
    assert_eq!(numbers, [2, 3]);
}

#[test]
fn free_space_never_reaches_past_the_duration() {
    let short = TimeMs(3_000);
    let (mut added, _) = list(&[(10_000, 15_000)]);
    added.add_at(TimeMs(0), short, S).expect("added");
    assert_eq!(ranges(&added), [(0, 3_000), (10_000, 15_000)]);

    let (mut created, _) = list(&[(10_000, 15_000)]);
    created
        .create_drag(TimeMs(1_000), TimeMs(20_000), short, S)
        .expect("created");
    assert_eq!(ranges(&created), [(1_000, 3_000), (10_000, 15_000)]);

    let (mut dragged, ids) = list(&[(0, 1_000), (10_000, 15_000)]);
    dragged.drag_edge(ids[0], Edge::End, TimeMs(8_000), short, S);
    assert_eq!(ranges(&dragged), [(0, 3_000), (10_000, 15_000)]);
    dragged.drag_edge(ids[1], Edge::End, TimeMs(20_000), short, S);
    dragged.drag_edge(ids[1], Edge::Start, TimeMs(1_000), short, S);
    assert_eq!(ranges(&dragged), [(0, 3_000), (10_000, 15_000)]);
}

#[test]
fn add_refused_when_under_one_second_is_free_from_the_position() {
    let (mut l, _) = list(&[(11_500, 20_000)]);
    assert_eq!(l.add_at(TimeMs(10_900), D, S), Err(AddError::NoRoom));
    assert_eq!(ranges(&l), [(11_500, 20_000)]);
}

#[derive(Debug, Clone)]
enum Op {
    Add(u64),
    Create(u64, u64),
    Drag(usize, bool, u64),
    Remove(usize),
}

fn op() -> impl Strategy<Value = Op> {
    let time = 0u64..60_000;
    prop_oneof![
        time.clone().prop_map(Op::Add),
        (time.clone(), time.clone()).prop_map(|(a, b)| Op::Create(a, b)),
        (any::<usize>(), any::<bool>(), time).prop_map(|(i, e, t)| Op::Drag(i, e, t)),
        any::<usize>().prop_map(Op::Remove),
    ]
}

proptest! {
    #[test]
    fn segments_stay_sorted_inside_the_clip_and_apart(
        steps in prop::collection::vec((op(), any::<bool>()), 0..60),
        duration in 0u64..55_000,
    ) {
        let duration = TimeMs(duration);
        let mut l = DraftList::default();
        for (op, seconds) in steps {
            let unit = if seconds { S } else { MS };
            let pick = |i: usize| l.segments().get(i % l.segments().len().max(1)).map(DraftSegment::id);
            match op {
                Op::Add(at) => {
                    let _ = l.add_at(TimeMs(at), duration, unit);
                }
                Op::Create(a, b) => {
                    let _ = l.create_drag(TimeMs(a), TimeMs(b), duration, unit);
                }
                Op::Drag(i, start, to) => {
                    if let Some(id) = pick(i) {
                        let edge = if start { Edge::Start } else { Edge::End };
                        l.drag_edge(id, edge, TimeMs(to), duration, unit);
                    }
                }
                Op::Remove(i) => {
                    if let Some(id) = pick(i) {
                        l.remove(id);
                    }
                }
            }
            for s in l.segments() {
                prop_assert!(s.start() < s.end() && s.end() <= duration, "{s:?}");
            }
            for pair in l.segments().windows(2) {
                prop_assert!(pair[0].end() <= pair[1].start(), "{pair:?}");
            }
        }
    }
}
