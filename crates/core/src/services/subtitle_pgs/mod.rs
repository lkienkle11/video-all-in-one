//! Clips a PGS (`.sup`) subtitle stream to the kept segments of an export.
//!
//! A display set stays on screen until the next one. It may only update what earlier sets
//! of its epoch defined, so the first picture of each segment is sent again as a whole epoch.

mod stream;

use std::collections::BTreeMap;

use crate::domain::segment::Segment;
use crate::services::subtitle_cues::{kept_windows, CueError};
use stream::{DisplaySet, Packet};

/// PGS time units in one millisecond (the clock runs at 90 kHz).
const TICKS_PER_MS: u64 = 90;

/// The display sets of `data` that are visible during `segments`, clipped and shifted so
/// the output starts at 0 and each segment follows the previous one.
///
/// `segments` must already be normalized, sorted and non-overlapping. The output starts
/// with an empty display set at time 0, without which FFmpeg moves the first picture to 0.
/// An empty input gives an empty output.
pub fn clip_pgs(data: &[u8], segments: &[Segment]) -> Result<Vec<u8>, CueError> {
    clip_pgs_measured(data, segments, &[])
}

/// [`clip_pgs`] for segments joined into one file; `measured` as in
/// [`clip_cues_measured`](crate::services::subtitle_cues::clip_cues_measured).
pub fn clip_pgs_measured(
    data: &[u8],
    segments: &[Segment],
    measured: &[u64],
) -> Result<Vec<u8>, CueError> {
    let sets = stream::parse(data)?;
    let Some(first) = sets.first() else {
        return Ok(Vec::new());
    };

    let mut blank = first.composition()[..=stream::OBJECT_COUNT].to_vec();
    blank[stream::STATE..].copy_from_slice(&[stream::EPOCH_START, 0, 0, 0]);
    let first_windows = sets
        .iter()
        .flat_map(|set| &set.packets)
        .find(|packet| packet.kind == stream::WINDOWS)
        .map(|packet| packet.payload);

    let mut output = Output::default();
    output.blank(0, &blank, first_windows)?;

    let mut epoch = Epoch::default();
    let mut pending = sets.iter().peekable();
    for (start_ms, end_ms, offset_ms) in kept_windows(segments, measured) {
        let start = ticks(start_ms)?;
        let end = ticks(end_ms)?;
        let offset = ticks(offset_ms)?;

        while let Some(set) = pending.next_if(|set| set.pts <= start) {
            epoch.apply(set);
        }
        let mut on_screen = epoch.shows_picture();
        if on_screen {
            output.whole_epoch(offset, &epoch)?;
        }

        while let Some(set) = pending.next_if(|set| set.pts < end) {
            epoch.apply(set);
            let at = offset.saturating_add(set.pts - start);
            if on_screen {
                output.set(at, &set.packets)?;
            } else if set.shows_picture() {
                output.whole_epoch(at, &epoch)?;
            }
            on_screen = set.shows_picture();
        }

        if on_screen {
            output.clear_later(offset.saturating_add(end - start), &epoch);
        }
    }
    output.finish()
}

fn ticks(ms: u64) -> Result<u64, CueError> {
    ms.checked_mul(TICKS_PER_MS).ok_or(CueError::BadTimestamp)
}

/// What a decoder holds at one point of the source stream.
#[derive(Default)]
struct Epoch<'a> {
    composition: Option<&'a [u8]>,
    windows: Option<&'a [u8]>,
    /// Palette id to version and entries; updates replace single entries.
    palettes: BTreeMap<u8, (u8, BTreeMap<u8, &'a [u8]>)>,
    /// Object id to the fragments that define it.
    objects: BTreeMap<[u8; 2], Vec<&'a [u8]>>,
}

impl<'a> Epoch<'a> {
    fn apply(&mut self, set: &DisplaySet<'a>) {
        let composition = set.composition();
        if composition[stream::STATE] == stream::EPOCH_START {
            *self = Self::default();
        }
        self.composition = Some(composition);

        for &Packet { kind, payload } in &set.packets {
            match kind {
                stream::WINDOWS => self.windows = Some(payload),
                stream::PALETTE => {
                    let palette = self.palettes.entry(payload[0]).or_default();
                    palette.0 = payload[1];
                    for entry in payload[2..].as_chunks::<5>().0 {
                        palette.1.insert(entry[0], entry.as_slice());
                    }
                }
                stream::OBJECT => {
                    let fragments = self.objects.entry([payload[0], payload[1]]).or_default();
                    // The first fragment of an object replaces an earlier definition.
                    if payload[3] & 0x80 != 0 {
                        fragments.clear();
                    }
                    fragments.push(payload);
                }
                _ => {}
            }
        }
    }

    fn shows_picture(&self) -> bool {
        self.composition
            .is_some_and(|composition| composition[stream::OBJECT_COUNT] > 0)
    }
}

/// The clipped stream being built.
#[derive(Default)]
struct Output {
    data: Vec<u8>,
    number: u16,
    /// A clearing set at the end of a segment, dropped if a new epoch replaces the
    /// picture at that same time.
    clear: Option<(u64, Vec<u8>, Option<Vec<u8>>)>,
}

impl Output {
    fn set(&mut self, pts: u64, packets: &[Packet<'_>]) -> Result<(), CueError> {
        self.flush_clear(pts)?;
        self.write(pts, packets)
    }

    fn write(&mut self, pts: u64, packets: &[Packet<'_>]) -> Result<(), CueError> {
        stream::write_set(&mut self.data, pts, self.number, packets)?;
        self.number = self.number.wrapping_add(1);
        Ok(())
    }

    /// Writes a set that removes everything from the screen.
    fn blank(
        &mut self,
        pts: u64,
        composition: &[u8],
        windows: Option<&[u8]>,
    ) -> Result<(), CueError> {
        let mut packets = vec![Packet {
            kind: stream::COMPOSITION,
            payload: composition,
        }];
        if let Some(payload) = windows {
            packets.push(Packet {
                kind: stream::WINDOWS,
                payload,
            });
        }
        self.write(pts, &packets)
    }

    /// Writes the current picture of `epoch` as a set that depends on nothing before it.
    fn whole_epoch(&mut self, pts: u64, epoch: &Epoch<'_>) -> Result<(), CueError> {
        let Some(source) = epoch.composition else {
            return Ok(());
        };
        let mut composition = source.to_vec();
        composition[stream::STATE] = stream::EPOCH_START;
        // Not a palette-only update.
        composition[stream::STATE + 1] = 0;

        let palettes: Vec<(u8, Vec<u8>)> = epoch
            .palettes
            .iter()
            .map(|(&id, (version, entries))| {
                let mut payload = vec![id, *version];
                entries
                    .values()
                    .for_each(|entry| payload.extend_from_slice(entry));
                (id, payload)
            })
            .collect();

        let mut packets = vec![Packet {
            kind: stream::COMPOSITION,
            payload: &composition,
        }];
        packets.extend(epoch.windows.map(|payload| Packet {
            kind: stream::WINDOWS,
            payload,
        }));
        packets.extend(palettes.iter().map(|(_, payload)| Packet {
            kind: stream::PALETTE,
            payload,
        }));
        packets.extend(epoch.objects.values().flatten().map(|&payload| Packet {
            kind: stream::OBJECT,
            payload,
        }));

        if self.clear.as_ref().is_some_and(|(at, _, _)| *at >= pts) {
            self.clear = None;
        }
        self.set(pts, &packets)
    }

    fn clear_later(&mut self, pts: u64, epoch: &Epoch<'_>) {
        if let Some(source) = epoch.composition {
            let mut composition = source[..=stream::OBJECT_COUNT].to_vec();
            composition[stream::STATE..].fill(0);
            self.clear = Some((pts, composition, epoch.windows.map(<[u8]>::to_vec)));
        }
    }

    fn flush_clear(&mut self, now: u64) -> Result<(), CueError> {
        match self.clear.take_if(|(at, _, _)| *at <= now) {
            Some((at, composition, windows)) => self.blank(at, &composition, windows.as_deref()),
            None => Ok(()),
        }
    }

    fn finish(mut self) -> Result<Vec<u8>, CueError> {
        self.flush_clear(u64::MAX)?;
        Ok(self.data)
    }
}

#[cfg(test)]
mod tests;
