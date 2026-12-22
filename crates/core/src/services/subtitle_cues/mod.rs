//! Clips subtitle cues to the kept segments of an export.

use std::fmt;
use std::fmt::Write as _;

use crate::domain::segment::Segment;

/// The subtitle file format of the text given to [`clip_cues`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueFormat {
    /// SubRip.
    Srt,
    /// Advanced SubStation Alpha.
    Ass,
}

/// Why subtitle text cannot be clipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueError {
    /// A cue has a start or end time that cannot be read.
    BadTimestamp,
    /// A binary subtitle stream is cut short or does not follow its format.
    Malformed,
    /// Subtitle text is not UTF-8, so it cannot be rewritten without damaging it.
    NotUtf8,
}

impl fmt::Display for CueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::BadTimestamp => "a subtitle cue has an unreadable time",
            Self::Malformed => "a subtitle stream is damaged",
            Self::NotUtf8 => "a subtitle track is not valid UTF-8 text",
        })
    }
}

impl std::error::Error for CueError {}

/// Cues of `text` that overlap `segments`, clipped and shifted so the output starts at 0
/// and each segment follows the previous one.
///
/// `segments` must already be normalized, sorted and non-overlapping. A leading UTF-8
/// byte-order mark is stripped and line endings are normalized to `\n`.
pub fn clip_cues(text: &str, format: CueFormat, segments: &[Segment]) -> Result<String, CueError> {
    clip_cues_measured(text, format, segments, &[])
}

/// [`clip_cues`] for segments joined into one file: `measured[i]` is the real length in
/// milliseconds of the output of segment `i`, which places the segments after it. A missing
/// length falls back to the requested one.
pub fn clip_cues_measured(
    text: &str,
    format: CueFormat,
    segments: &[Segment],
    measured: &[u64],
) -> Result<String, CueError> {
    let windows: Vec<_> = kept_windows(segments, measured).collect();
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match format {
        CueFormat::Srt => clip_srt(text, &windows),
        CueFormat::Ass => clip_ass(text, &windows),
    }
}

/// Start, end and output offset in milliseconds.
pub(super) type Window = (u64, u64, u64);

/// The start, end and output offset in milliseconds of each segment: the output starts
/// at 0 and each segment follows the previous one.
pub(super) fn kept_windows<'a>(
    segments: &'a [Segment],
    measured: &'a [u64],
) -> impl Iterator<Item = Window> + 'a {
    segments.iter().enumerate().scan(0u64, |offset, (i, seg)| {
        let window = (seg.start().0, seg.end().0, *offset);
        let length = measured.get(i).copied().unwrap_or_else(|| seg.len_ms());
        *offset = offset.saturating_add(length);
        Some(window)
    })
}

fn clip_to_segments(start: u64, end: u64, windows: &[Window], mut emit: impl FnMut(u64, u64)) {
    for &(seg_start, seg_end, out_offset) in windows {
        let clip_start = start.max(seg_start);
        let clip_end = end.min(seg_end);
        if clip_start < clip_end {
            let out_start = out_offset.saturating_add(clip_start - seg_start);
            let out_end = out_offset.saturating_add(clip_end - seg_start);
            emit(out_start, out_end);
        }
    }
}

fn clip_srt(text: &str, windows: &[Window]) -> Result<String, CueError> {
    let lines: Vec<&str> = text.lines().collect();
    let mut clipped: Vec<(u64, u64, String)> = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let start = i;
        while i < lines.len() && lines[i].trim().is_empty() {
            i += 1;
        }
        if i == start {
            block.push(lines[i]);
            i += 1;
        } else if !block.is_empty() {
            if i == lines.len() || starts_new_srt_cue(&lines[i..]) {
                push_srt_block(&block, windows, &mut clipped)?;
                block.clear();
            } else {
                block.extend_from_slice(&lines[start..i]);
            }
        }
    }
    if !block.is_empty() {
        push_srt_block(&block, windows, &mut clipped)?;
    }

    if clipped.is_empty() {
        return Ok(String::new());
    }

    clipped.sort_by_key(|(start, end, _)| (*start, *end));

    let mut out = String::new();
    for (i, (start, end, body)) in clipped.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "{}\n{} --> {}",
            i + 1,
            format_srt_timestamp(*start),
            format_srt_timestamp(*end)
        );
        if !body.is_empty() {
            out.push_str(body);
            out.push('\n');
        }
    }
    Ok(out)
}

fn starts_new_srt_cue(lines: &[&str]) -> bool {
    let timing = |s: &str| {
        s.split_once("-->")
            .is_some_and(|(l, _)| l.trim().starts_with(|c: char| c.is_ascii_digit()))
    };
    let first = lines.first().map_or("", |s| s.trim());
    timing(first)
        || (!first.is_empty()
            && first.bytes().all(|b| b.is_ascii_digit())
            && lines.get(1).is_some_and(|l| timing(l)))
}

fn push_srt_block(
    block: &[&str],
    windows: &[Window],
    clipped: &mut Vec<(u64, u64, String)>,
) -> Result<(), CueError> {
    let (timing, body_lines) = if block[0].contains("-->") {
        (block[0], &block[1..])
    } else if block.len() >= 2 {
        (block[1], &block[2..])
    } else {
        return Err(CueError::BadTimestamp);
    };

    let (start_text, end_text) = timing.split_once("-->").ok_or(CueError::BadTimestamp)?;
    let start = parse_srt_timestamp(start_text)?;
    let end = parse_srt_timestamp(end_text)?;
    let body = body_lines.join("\n");

    clip_to_segments(start, end, windows, |out_start, out_end| {
        clipped.push((out_start, out_end, body.clone()));
    });
    Ok(())
}

fn parse_srt_timestamp(text: &str) -> Result<u64, CueError> {
    let text = text.trim();
    let mut parts = text.split(':');
    let hours_text = parts.next().ok_or(CueError::BadTimestamp)?;
    let minutes_text = parts.next().ok_or(CueError::BadTimestamp)?;
    let sec_ms_text = parts.next().ok_or(CueError::BadTimestamp)?;
    if parts.next().is_some() {
        return Err(CueError::BadTimestamp);
    }

    let (seconds_text, millis_text) = sec_ms_text.split_once(',').ok_or(CueError::BadTimestamp)?;
    let hours = parse_digits(hours_text, 1, None)?;
    let minutes = parse_digits(minutes_text, 2, Some(2))?;
    let seconds = parse_digits(seconds_text, 2, Some(2))?;
    let millis = parse_digits(millis_text, 3, Some(3))?;
    if minutes >= 60 || seconds >= 60 {
        return Err(CueError::BadTimestamp);
    }

    combine_ms(hours, minutes, seconds, millis)
}

fn format_srt_timestamp(ms: u64) -> String {
    let millis = ms % 1_000;
    let total_seconds = ms / 1_000;
    let seconds = total_seconds % 60;
    let total_minutes = total_seconds / 60;
    let minutes = total_minutes % 60;
    let hours = total_minutes / 60;
    format!("{hours:02}:{minutes:02}:{seconds:02},{millis:03}")
}

#[derive(Clone, Copy)]
struct AssEventsFormat {
    start_idx: usize,
    end_idx: usize,
    field_count: usize,
}

impl Default for AssEventsFormat {
    fn default() -> Self {
        Self {
            start_idx: 1,
            end_idx: 2,
            field_count: 10,
        }
    }
}

fn parse_ass_events_format(payload: &str) -> Option<AssEventsFormat> {
    let fields: Vec<&str> = payload.split(',').map(str::trim).collect();
    let start_idx = fields
        .iter()
        .position(|f| f.eq_ignore_ascii_case("start"))?;
    let end_idx = fields.iter().position(|f| f.eq_ignore_ascii_case("end"))?;
    let field_count = fields.len();
    if field_count <= start_idx.max(end_idx) {
        return None;
    }
    Some(AssEventsFormat {
        start_idx,
        end_idx,
        field_count,
    })
}

fn clip_ass(text: &str, windows: &[Window]) -> Result<String, CueError> {
    let mut kept_lines: Vec<String> = Vec::new();
    let mut dialogues: Vec<(u64, u64, String)> = Vec::new();
    let mut in_events = false;
    let mut events_format = AssEventsFormat::default();
    let mut insert_at: Option<usize> = None;
    let mut events_end: Option<usize> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_events && events_end.is_none() {
                events_end = Some(kept_lines.len());
            }
            in_events = trimmed.eq_ignore_ascii_case("[Events]");
            kept_lines.push(line.to_owned());
            continue;
        }

        if in_events {
            if let Some((kind, rest)) = line.split_once(':') {
                if kind.eq_ignore_ascii_case("format") {
                    if let Some(parsed) = parse_ass_events_format(rest) {
                        events_format = parsed;
                    }
                    kept_lines.push(line.to_owned());
                    continue;
                }
                if kind.eq_ignore_ascii_case("dialogue") {
                    if insert_at.is_none() {
                        insert_at = Some(kept_lines.len());
                    }
                    push_ass_dialogue(line, kind, rest, events_format, windows, &mut dialogues)?;
                    continue;
                }
            }
        }

        kept_lines.push(line.to_owned());
    }

    if !dialogues.is_empty() {
        dialogues.sort_by_key(|(start, end, _)| (*start, *end));
        let pos = insert_at.or(events_end).unwrap_or(kept_lines.len());
        kept_lines.splice(pos..pos, dialogues.into_iter().map(|(_, _, line)| line));
    }

    if kept_lines.is_empty() {
        return Ok(String::new());
    }
    let mut out = kept_lines.join("\n");
    out.push('\n');
    Ok(out)
}

fn push_ass_dialogue(
    line: &str,
    kind: &str,
    rest: &str,
    format: AssEventsFormat,
    windows: &[Window],
    dialogues: &mut Vec<(u64, u64, String)>,
) -> Result<(), CueError> {
    let ws_len = rest.len() - rest.trim_start_matches(' ').len();
    let prefix = &line[..kind.len() + 1 + ws_len];
    let payload = &rest[ws_len..];

    let fields: Vec<&str> = payload.splitn(format.field_count, ',').collect();
    if fields.len() <= format.start_idx.max(format.end_idx) {
        return Err(CueError::BadTimestamp);
    }

    let start = parse_ass_timestamp(fields[format.start_idx])?;
    let end = parse_ass_timestamp(fields[format.end_idx])?;

    clip_to_segments(start, end, windows, |out_start, out_end| {
        let mut rebuilt = String::with_capacity(line.len());
        rebuilt.push_str(prefix);
        for (i, field) in fields.iter().enumerate() {
            if i > 0 {
                rebuilt.push(',');
            }
            if i == format.start_idx {
                rebuilt.push_str(&format_ass_timestamp(out_start));
            } else if i == format.end_idx {
                rebuilt.push_str(&format_ass_timestamp(out_end));
            } else {
                rebuilt.push_str(field);
            }
        }
        dialogues.push((out_start, out_end, rebuilt));
    });
    Ok(())
}

fn parse_ass_timestamp(text: &str) -> Result<u64, CueError> {
    let text = text.trim();
    let mut parts = text.split(':');
    let hours_text = parts.next().ok_or(CueError::BadTimestamp)?;
    let minutes_text = parts.next().ok_or(CueError::BadTimestamp)?;
    let sec_cs_text = parts.next().ok_or(CueError::BadTimestamp)?;
    if parts.next().is_some() {
        return Err(CueError::BadTimestamp);
    }

    let (seconds_text, centis_text) = sec_cs_text.split_once('.').ok_or(CueError::BadTimestamp)?;
    let hours = parse_digits(hours_text, 1, None)?;
    let minutes = parse_digits(minutes_text, 2, Some(2))?;
    let seconds = parse_digits(seconds_text, 2, Some(2))?;
    let centis = parse_digits(centis_text, 2, Some(2))?;
    if minutes >= 60 || seconds >= 60 {
        return Err(CueError::BadTimestamp);
    }

    combine_ms(hours, minutes, seconds, centis * 10)
}

fn format_ass_timestamp(ms: u64) -> String {
    let total_cs = ms / 10;
    let centis = total_cs % 100;
    let total_seconds = total_cs / 100;
    let seconds = total_seconds % 60;
    let total_minutes = total_seconds / 60;
    let minutes = total_minutes % 60;
    let hours = total_minutes / 60;
    format!("{hours}:{minutes:02}:{seconds:02}.{centis:02}")
}

fn parse_digits(text: &str, min_len: usize, max_len: Option<usize>) -> Result<u64, CueError> {
    if text.len() < min_len || max_len.is_some_and(|max| text.len() > max) {
        return Err(CueError::BadTimestamp);
    }
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CueError::BadTimestamp);
    }
    text.parse::<u64>().map_err(|_| CueError::BadTimestamp)
}

fn combine_ms(hours: u64, minutes: u64, seconds: u64, millis: u64) -> Result<u64, CueError> {
    hours
        .checked_mul(3_600)
        .and_then(|s| s.checked_add(minutes * 60))
        .and_then(|s| s.checked_add(seconds))
        .and_then(|s| s.checked_mul(1_000))
        .and_then(|ms| ms.checked_add(millis))
        .ok_or(CueError::BadTimestamp)
}

#[cfg(test)]
mod tests;
