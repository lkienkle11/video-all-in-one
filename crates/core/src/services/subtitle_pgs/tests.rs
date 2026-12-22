//! Tests for clipping PGS streams, on byte fixtures built here.

use super::clip_pgs;
use crate::domain::segment::Segment;
use crate::domain::time::TimeMs;

const PDS: u8 = 0x14;
const ODS: u8 = 0x15;
const PCS: u8 = 0x16;
const WDS: u8 = 0x17;
const END: u8 = 0x80;

fn seg(start_s: u64, end_s: u64) -> Segment {
    Segment::new(TimeMs(start_s * 1_000), TimeMs(end_s * 1_000))
}

fn packet(pts: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = b"PG".to_vec();
    out.extend_from_slice(&pts.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.push(kind);
    out.extend_from_slice(&u16::try_from(payload.len()).unwrap().to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// A 640x360 composition; `object` is the object id shown, if any.
fn pcs(state: u8, palette_update: u8, object: Option<u8>) -> Vec<u8> {
    let mut out = vec![2, 128, 1, 104, 0x10, 0, 0, state, palette_update, 0];
    out.push(u8::from(object.is_some()));
    if let Some(id) = object {
        out.extend_from_slice(&[0, id, 0, 0, 0, 220, 1, 24]);
    }
    out
}

const WINDOW: [u8; 10] = [1, 0, 0, 220, 1, 24, 0, 200, 0, 40];

/// An epoch start showing object `id`.
fn show(pts: u32, id: u8) -> Vec<u8> {
    [
        packet(pts, PCS, &pcs(0x80, 0, Some(id))),
        packet(pts, WDS, &WINDOW),
        packet(pts, PDS, &[0, 0, 1, 235, 128, 128, 255]),
        packet(pts, ODS, &[0, id, 0, 0xC0, 0, 0, 6, 0, 1, 0, 1, id, id]),
        packet(pts, END, &[]),
    ]
    .concat()
}

fn hide(pts: u32) -> Vec<u8> {
    [
        packet(pts, PCS, &pcs(0, 0, None)),
        packet(pts, WDS, &WINDOW),
        packet(pts, END, &[]),
    ]
    .concat()
}

/// A palette-only update of object `id`, which relies on the epoch before it.
fn fade(pts: u32, id: u8) -> Vec<u8> {
    [
        packet(pts, PCS, &pcs(0, 0x80, Some(id))),
        packet(pts, PDS, &[0, 1, 1, 100, 128, 128, 90]),
        packet(pts, END, &[]),
    ]
    .concat()
}

const fn at(seconds: u32) -> u32 {
    seconds * 90_000
}

/// B 8-13, C 15-18, D 28-34.
fn fixture() -> Vec<u8> {
    [
        show(at(8), 1),
        hide(at(13)),
        show(at(15), 2),
        hide(at(18)),
        show(at(28), 3),
        hide(at(34)),
    ]
    .concat()
}

struct Set {
    pts: u32,
    packets: Vec<(u8, Vec<u8>)>,
}

impl Set {
    fn state(&self) -> u8 {
        self.packets[0].1[7]
    }

    fn object(&self) -> Option<u8> {
        let pcs = &self.packets[0].1;
        (pcs[10] > 0).then(|| pcs[12])
    }

    fn kinds(&self) -> Vec<u8> {
        self.packets.iter().map(|(kind, _)| *kind).collect()
    }
}

fn parse(mut data: &[u8]) -> Vec<Set> {
    let mut sets = Vec::new();
    let mut packets = Vec::new();
    while !data.is_empty() {
        assert_eq!(&data[..2], b"PG");
        let pts = u32::from_be_bytes(data[2..6].try_into().unwrap());
        let kind = data[10];
        let len = usize::from(u16::from_be_bytes([data[11], data[12]]));
        packets.push((kind, data[13..13 + len].to_vec()));
        data = &data[13 + len..];
        if kind == END {
            sets.push(Set {
                pts,
                packets: std::mem::take(&mut packets),
            });
        }
    }
    assert!(packets.is_empty());
    sets
}

fn timeline(sets: &[Set]) -> Vec<(u32, Option<u8>)> {
    sets.iter().map(|s| (s.pts, s.object())).collect()
}

#[test]
fn clips_and_shifts_pgs() {
    let out = clip_pgs(&fixture(), &[seg(10, 30)]).unwrap();

    assert_eq!(
        timeline(&parse(&out)),
        [
            (0, None),
            (0, Some(1)),
            (at(3), None),
            (at(5), Some(2)),
            (at(8), None),
            (at(18), Some(3)),
            (at(20), None),
        ]
    );
}

#[test]
fn starts_with_an_empty_display_set() {
    let out = clip_pgs(&fixture(), &[seg(0, 10)]).unwrap();
    let sets = parse(&out);

    assert_eq!((sets[0].pts, sets[0].object()), (0, None));
    assert_eq!(sets[0].kinds(), [PCS, WDS, END]);
    // The video size is taken from the source.
    assert_eq!(sets[0].packets[0].1[..4], [2, 128, 1, 104]);
}

#[test]
fn clipped_start_resends_the_whole_epoch() {
    let input = [
        show(at(8), 1),
        fade(at(9), 1),
        fade(at(11), 1),
        hide(at(13)),
    ]
    .concat();

    let out = clip_pgs(&input, &[seg(10, 30)]).unwrap();
    let sets = parse(&out);

    assert_eq!(
        timeline(&sets),
        [(0, None), (0, Some(1)), (at(1), Some(1)), (at(3), None)]
    );
    assert_eq!(sets[1].state(), 0x80);
    assert_eq!(sets[1].kinds(), [PCS, WDS, PDS, ODS, END]);
    assert_eq!(sets[1].packets[0].1[8], 0, "not a palette-only update");
    // Palette entry 1 keeps the value of the update at 9 s.
    assert_eq!(sets[1].packets[2].1[2..], [1, 100, 128, 128, 90]);
    // The later update stays as it was.
    assert_eq!(sets[2].kinds(), [PCS, PDS, END]);
}

#[test]
fn fragmented_object_is_resent_complete() {
    let input = [
        packet(at(8), PCS, &pcs(0x80, 0, Some(1))),
        packet(at(8), ODS, &[0, 1, 0, 0x80, 0, 0, 6, 0, 1, 0, 1]),
        packet(at(8), ODS, &[0, 1, 0, 0x40, 9, 9]),
        packet(at(8), END, &[]),
        fade(at(9), 1),
    ]
    .concat();

    let out = clip_pgs(&input, &[seg(10, 20)]).unwrap();
    let sets = parse(&out);

    assert_eq!(sets[1].kinds(), [PCS, PDS, ODS, ODS, END]);
    // A picture that the source never clears ends with the segment.
    assert_eq!(timeline(&sets), [(0, None), (0, Some(1)), (at(10), None)]);
}

#[test]
fn cue_spanning_two_segments_appears_in_each() {
    let input = [show(at(5), 1), hide(at(25))].concat();

    let out = clip_pgs(&input, &[seg(0, 10), seg(20, 30)]).unwrap();

    assert_eq!(
        timeline(&parse(&out)),
        [
            (0, None),
            (at(5), Some(1)),
            (at(10), Some(1)),
            (at(15), None),
        ]
    );
}

#[test]
fn no_picture_in_range_leaves_only_the_empty_set() {
    let out = clip_pgs(&fixture(), &[seg(19, 27)]).unwrap();

    assert_eq!(timeline(&parse(&out)), [(0, None)]);
}

#[test]
fn empty_stream_stays_empty() {
    assert_eq!(clip_pgs(&[], &[seg(0, 10)]), Ok(Vec::new()));
}

#[test]
fn truncated_segment_is_an_error() {
    let input = fixture();

    assert!(clip_pgs(&input[..input.len() - 1], &[seg(10, 30)]).is_err());
    assert!(clip_pgs(&input[..20], &[seg(10, 30)]).is_err());
}

#[test]
fn malformed_streams_are_errors() {
    let segments = [seg(0, 10)];
    let end = packet(0, END, &[]);
    let bad: [Vec<u8>; 7] = [
        b"not a subtitle stream".to_vec(),
        // No END segment.
        packet(0, PCS, &pcs(0x80, 0, None)),
        // No composition.
        end.clone(),
        // Composition shorter than its object list.
        [packet(0, PCS, &pcs(0x80, 0, Some(1))[..15]), end.clone()].concat(),
        // Object and palette without a header.
        [packet(0, PCS, &pcs(0x80, 0, None)), packet(0, ODS, &[0])].concat(),
        [
            packet(0, PCS, &pcs(0x80, 0, None)),
            packet(0, PDS, &[0]),
            end,
        ]
        .concat(),
        // Time runs backwards.
        [show(at(8), 1), hide(at(7))].concat(),
    ];

    for input in bad {
        assert!(clip_pgs(&input, &segments).is_err(), "{input:?}");
    }
}

#[test]
fn damaged_input_never_panics() {
    let input = fixture();
    let segments = [seg(0, 10), seg(20, 30)];

    for len in 0..input.len() {
        let _ = clip_pgs(&input[..len], &segments);
    }
    for i in 0..input.len() {
        let mut damaged = input.clone();
        damaged[i] ^= 0xFF;
        let _ = clip_pgs(&damaged, &segments);
    }
}
