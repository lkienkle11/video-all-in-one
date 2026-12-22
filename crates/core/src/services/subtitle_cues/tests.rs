//! Tests for clipping and shifting subtitle cues.

use super::{clip_cues, CueFormat};
use crate::domain::segment::Segment;
use crate::domain::time::TimeMs;

fn seg(start_s: u64, end_s: u64) -> Segment {
    Segment::new(TimeMs(start_s * 1_000), TimeMs(end_s * 1_000))
}

#[test]
fn clips_and_shifts_srt() {
    let input = "1\n00:00:02,000 --> 00:00:05,000\nA\n\n\
                 2\n00:00:08,000 --> 00:00:13,000\nB\n\n\
                 3\n00:00:15,000 --> 00:00:18,000\nC\n\n\
                 4\n00:00:28,000 --> 00:00:34,000\nD\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(10, 30)]).unwrap();

    assert_eq!(
        out.trim_end(),
        "1\n00:00:00,000 --> 00:00:03,000\nB\n\n\
         2\n00:00:05,000 --> 00:00:08,000\nC\n\n\
         3\n00:00:18,000 --> 00:00:20,000\nD"
    );
}

#[test]
fn keeps_ass_header_and_styles() {
    let header = "[Script Info]\nTitle: t\nScriptType: v4.00+\n\n\
                  [V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n\
                  [Events]\n\
                  Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";
    let input =
        format!("{header}Dialogue: 0,0:00:12.50,0:00:15.25,Default,,0,0,0,,Hello, world, again\n");

    let out = clip_cues(&input, CueFormat::Ass, &[seg(10, 30)]).unwrap();

    let expected =
        format!("{header}Dialogue: 0,0:00:02.50,0:00:05.25,Default,,0,0,0,,Hello, world, again\n");
    assert_eq!(out.trim_end(), expected.trim_end());
}

#[test]
fn cue_spanning_two_segments_appears_in_each() {
    let input = "1\n00:00:05,000 --> 00:00:25,000\nlong\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(0, 10), seg(20, 30)]).unwrap();

    assert_eq!(
        out.trim_end(),
        "1\n00:00:05,000 --> 00:00:10,000\nlong\n\n\
         2\n00:00:10,000 --> 00:00:15,000\nlong"
    );
}

#[test]
fn no_cue_in_range_gives_empty_output() {
    let input = "1\n00:00:02,000 --> 00:00:05,000\nA\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(10, 30)]).unwrap();

    assert_eq!(out, "");
}

#[test]
fn broken_timestamp_is_an_error() {
    let input = "1\n00:00:xx,000 --> 00:00:05,000\nA\n";

    assert!(clip_cues(input, CueFormat::Srt, &[seg(0, 10)]).is_err());
}

const ASS_HEADER: &str = "[Script Info]\nTitle: t\nScriptType: v4.00+\n\n\
                          [V4+ Styles]\nFormat: Name, Fontname, Fontsize\nStyle: Default,Arial,20\n\n\
                          [Events]\n\
                          Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n";

#[test]
fn handles_crlf_and_bom_in_srt_and_ass() {
    let srt = "\u{feff}1\r\n00:00:12,000 --> 00:00:15,000\r\nLine 1\r\nLine 2\r\n\r\n\
               2\r\n00:00:16,000 --> 00:00:18,000\r\nLine 3\r\n";
    let srt_out = clip_cues(srt, CueFormat::Srt, &[seg(10, 20)]).unwrap();
    assert_eq!(
        srt_out.trim_end(),
        "1\n00:00:02,000 --> 00:00:05,000\nLine 1\nLine 2\n\n\
         2\n00:00:06,000 --> 00:00:08,000\nLine 3"
    );

    let ass = format!(
        "\u{feff}{}Dialogue: 0,0:00:12.50,0:00:15.25,Default,,0,0,0,,Hi\r\n",
        ASS_HEADER.replace('\n', "\r\n")
    );
    let ass_out = clip_cues(&ass, CueFormat::Ass, &[seg(10, 20)]).unwrap();
    let expected = format!("{ASS_HEADER}Dialogue: 0,0:00:02.50,0:00:05.25,Default,,0,0,0,,Hi\n");
    assert_eq!(ass_out.trim_end(), expected.trim_end());
}

#[test]
fn ass_parses_and_formats_h_mm_ss_cc() {
    let input =
        format!("{ASS_HEADER}Dialogue: 0,1:02:03.45,1:02:05.05,Default,,0,0,0,,Hour mark\n");
    // Segment starts at 1:00:00.00 (3600s), ends at 1:05:00.00 (3900s).
    let out = clip_cues(&input, CueFormat::Ass, &[seg(3_600, 3_900)]).unwrap();
    let expected =
        format!("{ASS_HEADER}Dialogue: 0,0:02:03.45,0:02:05.05,Default,,0,0,0,,Hour mark\n");
    assert_eq!(out.trim_end(), expected.trim_end());

    // Shift crossing an hour boundary stays in H:MM:SS.cc.
    let long = format!("{ASS_HEADER}Dialogue: 0,2:05:06.07,2:05:08.99,Default,,0,0,0,,Later\n");
    let long_out = clip_cues(&long, CueFormat::Ass, &[seg(3_600, 10_000)]).unwrap();
    let long_expected =
        format!("{ASS_HEADER}Dialogue: 0,1:05:06.07,1:05:08.99,Default,,0,0,0,,Later\n");
    assert_eq!(long_out.trim_end(), long_expected.trim_end());
}

#[test]
fn ass_dialogue_lines_without_overlap_are_removed() {
    let input = format!(
        "{ASS_HEADER}\
         Dialogue: 0,0:00:02.00,0:00:05.00,Default,,0,0,0,,Before\n\
         Dialogue: 0,0:00:10.00,0:00:12.00,Default,,0,0,0,,Inside\n\
         Dialogue: 0,0:00:20.00,0:00:25.00,Default,,0,0,0,,After\n"
    );
    let out = clip_cues(&input, CueFormat::Ass, &[seg(10, 20)]).unwrap();
    let expected =
        format!("{ASS_HEADER}Dialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,Inside\n");
    assert_eq!(out.trim_end(), expected.trim_end());
}

#[test]
fn ass_commas_inside_text_survive() {
    let input = format!(
        "{ASS_HEADER}\
         Dialogue: 0,0:00:10.00,0:00:12.00,Default,,0,0,0,,one, two, three, ,four\n\
         Dialogue: 0,0:00:13.00,0:00:14.00,Default,,0,0,0,,{{\\pos(100,200)}}hi, there\n"
    );
    let out = clip_cues(&input, CueFormat::Ass, &[seg(10, 20)]).unwrap();
    let expected = format!(
        "{ASS_HEADER}\
         Dialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,one, two, three, ,four\n\
         Dialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,{{\\pos(100,200)}}hi, there\n"
    );
    assert_eq!(out.trim_end(), expected.trim_end());
}

#[test]
fn ass_output_is_ordered_by_output_time() {
    let input = format!(
        "{ASS_HEADER}\
         Dialogue: 0,0:00:05.00,0:00:25.00,Default,,0,0,0,,spanning\n\
         Dialogue: 0,0:00:08.00,0:00:09.00,Default,,0,0,0,,short\n\
         Dialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,early\n"
    );
    let out = clip_cues(&input, CueFormat::Ass, &[seg(0, 10), seg(20, 30)]).unwrap();
    let expected = format!(
        "{ASS_HEADER}\
         Dialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,early\n\
         Dialogue: 0,0:00:05.00,0:00:10.00,Default,,0,0,0,,spanning\n\
         Dialogue: 0,0:00:08.00,0:00:09.00,Default,,0,0,0,,short\n\
         Dialogue: 0,0:00:10.00,0:00:15.00,Default,,0,0,0,,spanning\n"
    );
    assert_eq!(out.trim_end(), expected.trim_end());
}

#[test]
fn measured_lengths_place_later_segments() {
    let input = "1\n00:00:28,000 --> 00:00:29,000\nD\n";
    let segments = [seg(0, 10), seg(20, 30)];

    let out =
        super::clip_cues_measured(input, CueFormat::Srt, &segments, &[10_021, 10_000]).unwrap();

    assert!(out.contains("00:00:18,021 --> 00:00:19,021"), "{out}");
}

#[test]
fn blank_line_inside_an_srt_cue_stays_in_that_cue() {
    let input = "1\n00:00:01,000 --> 00:00:02,000\nfirst\n\nsecond\n\n\
                 2\n00:00:03,000 --> 00:00:04,000\nB\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(0, 10)]).unwrap();

    assert_eq!(
        out,
        "1\n00:00:01,000 --> 00:00:02,000\nfirst\n\nsecond\n\n\
         2\n00:00:03,000 --> 00:00:04,000\nB\n"
    );
}

#[test]
fn a_number_or_arrow_after_a_blank_line_is_still_cue_text() {
    let input = "1\n00:00:01,000 --> 00:00:02,000\nthe year\n\n2024\n\nleft --> right\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(0, 10)]).unwrap();

    assert_eq!(out, input);
}

#[test]
fn a_timing_line_without_an_index_still_starts_the_next_cue() {
    let input = "00:00:01,000 --> 00:00:02,000\nA\n\nmore\n\n\
                 00:00:03,000 --> 00:00:04,000\nB\n";

    let out = clip_cues(input, CueFormat::Srt, &[seg(0, 10)]).unwrap();

    assert_eq!(
        out,
        "1\n00:00:01,000 --> 00:00:02,000\nA\n\nmore\n\n\
         2\n00:00:03,000 --> 00:00:04,000\nB\n"
    );
}
