//! Exact cut lengths: the copy rule, kept containers and names equal to the source.

use std::path::{Path, PathBuf};

use crate::domain::export::{CutMode, ExportMode, H264Encoder, OutputFormat, SupportFile};
use crate::services::media_planner::{plan_export, reencode_flags, ExportRequest};
use crate::services::media_planner_fixtures::{full_info, never, plan, seg};

#[test]
fn separate_mp4_reencodes_segments_off_a_keyframe() {
    let flags = reencode_flags(Path::new("/v/a.mp4"), ExportMode::Separate, &[false, true]);
    assert_eq!(flags, vec![true, false]);
}

#[test]
fn source_format_keeps_mp4_mov_mkv_when_reencoding() {
    for ext in ["mp4", "mov", "mkv"] {
        let src = PathBuf::from(format!("/v/a.{ext}"));
        assert_eq!(
            OutputFormat::Source.extension(&src, CutMode::Fast, true),
            ext
        );
    }
    assert_eq!(
        OutputFormat::Source.extension(Path::new("/v/a.webm"), CutMode::Fast, true),
        "mp4"
    );
}

#[test]
fn output_named_like_the_source_takes_a_number() {
    let planned = plan(
        &full_info(),
        "/out/clip-01.mp4",
        &[seg(0, 1_000)],
        CutMode::Fast,
        ExportMode::Separate,
    )
    .unwrap();
    assert_eq!(planned.outputs, vec![PathBuf::from("/out/clip-01 (2).mp4")]);
}

#[test]
fn faststart_is_set_only_for_mp4_and_mov_and_merges_encode_audio_once() {
    let info = full_info();
    for (ext, faststart) in [("mp4", true), ("mov", true), ("mkv", false)] {
        let source = format!("/videos/in.{ext}");
        let planned = plan_export(
            &ExportRequest {
                info: &info,
                source: Path::new(&source),
                segments: &[seg(0, 1_000), seg(2_000, 3_000)],
                cut: CutMode::Fast,
                export: ExportMode::Merged,
                format: OutputFormat::Source,
                out_dir: Path::new("/out"),
                stem: "clip",
                precise_encoder: H264Encoder::X264,
                reencode: &[true, true],
                job_id: None,
            },
            &never,
        )
        .unwrap();
        for step in &planned.steps {
            assert_eq!(
                step.args.iter().any(|arg| arg == "+faststart"),
                faststart,
                "{ext}: {:?}",
                step.args
            );
        }
        let has =
            |step: usize, pair: [&str; 2]| planned.steps[step].args.windows(2).any(|w| w == pair);
        assert!(has(0, ["-c:a", "pcm_s16le"]), "{ext}");
        assert!(has(2, ["-c:a", "aac"]), "{ext}");
        assert!(has(2, ["-c:v", "copy"]), "{ext}");
    }
}

#[test]
fn reencode_flags_follow_container_and_export_mode() {
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Separate, &[true, false]),
        vec![false, true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.MOV"), ExportMode::Separate, &[false]),
        vec![true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mkv"), ExportMode::Separate, &[true, false]),
        vec![true, true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Merged, &[true, false]),
        vec![true, true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Merged, &[true, true]),
        vec![true, true]
    );
}

#[test]
fn segment_steps_leave_subtitles_out() {
    let planned = plan(
        &full_info(),
        "/in/a.mp4",
        &[seg(0, 1_000)],
        CutMode::Fast,
        ExportMode::Separate,
    )
    .unwrap();
    let args = planned.steps[0].args.join(std::ffi::OsStr::new(" "));
    assert!(args.to_string_lossy().contains("-map 0 -map -0:s -c copy"));
}

#[test]
fn concat_keeps_every_audio_track() {
    let planned = plan(
        &full_info(),
        "/in/a.mp4",
        &[seg(0, 1_000), seg(2_000, 3_000)],
        CutMode::Fast,
        ExportMode::Merged,
    )
    .unwrap();
    let args = planned.steps[2].args.join(std::ffi::OsStr::new(" "));
    assert!(args.to_string_lossy().contains("-map 0:v? -map 0:a?"));
}

#[test]
fn concat_list_escapes_single_quotes() {
    let info = full_info();
    let segments = [seg(0, 1_000)];
    let request = ExportRequest {
        info: &info,
        source: Path::new("/videos/in.mp4"),
        segments: &segments,
        cut: CutMode::Fast,
        export: ExportMode::Merged,
        format: OutputFormat::Source,
        out_dir: Path::new("/out"),
        stem: "it's",
        precise_encoder: H264Encoder::X264,
        reencode: &[],
        job_id: None,
    };
    let plan = plan_export(&request, &never).unwrap();

    assert_eq!(
        plan.support_files,
        vec![SupportFile {
            path: PathBuf::from("/out/it's.concat.txt"),
            contents: "file '/out/it'\\''s.piece-01.partial.mp4'\n".to_string(),
        }]
    );
}

#[test]
fn every_encoder_gets_an_even_picture_from_an_odd_source() {
    let mut info = full_info();
    if let Some(video) = &mut info.video {
        video.height = 1_081;
    }
    for encoder in [
        H264Encoder::X264,
        H264Encoder::OpenH264,
        H264Encoder::MediaFoundation,
        H264Encoder::VideoToolbox,
    ] {
        let planned = plan_export(
            &ExportRequest {
                info: &info,
                source: Path::new("/videos/in.mkv"),
                segments: &[seg(0, 1_000)],
                cut: CutMode::Precise,
                export: ExportMode::Separate,
                format: OutputFormat::Mp4,
                out_dir: Path::new("/out"),
                stem: "clip",
                precise_encoder: encoder,
                reencode: &[],
                job_id: None,
            },
            &never,
        )
        .unwrap();
        let args = &planned.steps[0].args;
        let crop = "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0";
        assert!(
            args.windows(2).any(|w| w[0] == "-vf" && w[1] == crop),
            "{args:?}"
        );
    }
}
