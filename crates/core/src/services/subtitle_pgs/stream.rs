//! Reads and writes the packets of a PGS stream.

use crate::services::subtitle_cues::CueError;

pub(super) const PALETTE: u8 = 0x14;
pub(super) const OBJECT: u8 = 0x15;
pub(super) const COMPOSITION: u8 = 0x16;
pub(super) const WINDOWS: u8 = 0x17;
const END: u8 = 0x80;

/// Composition state of a set that needs nothing sent before it.
pub(super) const EPOCH_START: u8 = 0x80;
/// Offset of the composition state in a composition payload.
pub(super) const STATE: usize = 7;
/// Offset of the composition number in a composition payload.
const NUMBER: usize = 5;
/// Offset of the object count, the last byte of the fixed composition fields.
pub(super) const OBJECT_COUNT: usize = 10;

pub(super) struct Packet<'a> {
    pub kind: u8,
    pub payload: &'a [u8],
}

/// The packets up to an END packet, which is not stored. The first one is the composition.
pub(super) struct DisplaySet<'a> {
    /// Presentation time in 90 kHz units.
    pub pts: u64,
    pub packets: Vec<Packet<'a>>,
}

impl<'a> DisplaySet<'a> {
    pub fn composition(&self) -> &'a [u8] {
        self.packets[0].payload
    }

    pub fn shows_picture(&self) -> bool {
        self.composition()[OBJECT_COUNT] > 0
    }
}

/// Splits `data` into display sets, checking everything the clipper later indexes.
pub(super) fn parse(mut data: &[u8]) -> Result<Vec<DisplaySet<'_>>, CueError> {
    let mut sets: Vec<DisplaySet<'_>> = Vec::new();
    let mut packets: Vec<Packet<'_>> = Vec::new();
    let mut set_pts = 0;

    while !data.is_empty() {
        let (header, rest) = data.split_first_chunk::<13>().ok_or(CueError::Malformed)?;
        let [b'P', b'G', p0, p1, p2, p3, _, _, _, _, kind, l0, l1] = *header else {
            return Err(CueError::Malformed);
        };
        let len = usize::from(u16::from_be_bytes([l0, l1]));
        let (payload, rest) = rest.split_at_checked(len).ok_or(CueError::Malformed)?;
        data = rest;

        if packets.is_empty() {
            if kind != COMPOSITION || !is_complete_composition(payload) {
                return Err(CueError::Malformed);
            }
            set_pts = u64::from(u32::from_be_bytes([p0, p1, p2, p3]));
            if sets.last().is_some_and(|last| last.pts > set_pts) {
                return Err(CueError::Malformed);
            }
        }
        // A palette starts with its id and version, an object also with its sequence flag.
        let min_len = match kind {
            PALETTE => 2,
            OBJECT => 4,
            _ => 0,
        };
        if payload.len() < min_len {
            return Err(CueError::Malformed);
        }

        if kind == END {
            sets.push(DisplaySet {
                pts: set_pts,
                packets: std::mem::take(&mut packets),
            });
        } else {
            packets.push(Packet { kind, payload });
        }
    }

    if packets.is_empty() {
        Ok(sets)
    } else {
        Err(CueError::Malformed)
    }
}

fn is_complete_composition(payload: &[u8]) -> bool {
    let Some(&count) = payload.get(OBJECT_COUNT) else {
        return false;
    };
    let mut at = OBJECT_COUNT + 1;
    for _ in 0..count {
        // The fourth byte of an object flags a cropping rectangle of 8 more bytes.
        let Some(&flags) = payload.get(at + 3) else {
            return false;
        };
        at += if flags & 0x80 == 0 { 8 } else { 16 };
    }
    payload.len() >= at
}

/// Appends one display set at `pts`, numbering its composition with `number`.
pub(super) fn write_set(
    out: &mut Vec<u8>,
    pts: u64,
    number: u16,
    packets: &[Packet<'_>],
) -> Result<(), CueError> {
    let pts = u32::try_from(pts)
        .map_err(|_| CueError::BadTimestamp)?
        .to_be_bytes();
    for packet in packets {
        let start = out.len();
        write_packet(out, pts, packet.kind, packet.payload)?;
        if packet.kind == COMPOSITION {
            let at = start + 13 + NUMBER;
            out[at..at + 2].copy_from_slice(&number.to_be_bytes());
        }
    }
    write_packet(out, pts, END, &[])
}

fn write_packet(out: &mut Vec<u8>, pts: [u8; 4], kind: u8, payload: &[u8]) -> Result<(), CueError> {
    let len = u16::try_from(payload.len()).map_err(|_| CueError::Malformed)?;
    out.extend_from_slice(b"PG");
    out.extend_from_slice(&pts);
    out.extend_from_slice(&[0; 4]);
    out.push(kind);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    Ok(())
}
