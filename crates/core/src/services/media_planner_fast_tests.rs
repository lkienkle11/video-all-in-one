//! Fast export timing, re-encode decisions and job-scoped output paths.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::domain::export::{CutMode, ExportMode, H264Encoder, OutputFormat, PlanError};
use crate::domain::job::JobId;
use crate::domain::time::TimeMs;
use crate::services::media_planner::{plan_export, reencode_flags, ExportRequest};
use crate::services::media_planner_fixtures::{full_info, never, plan, seg};

#[test]
fn time_is_written_with_three_fraction_digits() {
    let mut info = full_info();
    info.duration = TimeMs(4_000_000);
    let zero = plan(
        &info,
        "/videos/in.mp4",
        &[seg(0, 90_500)],
        CutMode::Fast,
        ExportMode::Separate,
    )
    .unwrap();
    assert_eq!(
        zero.steps[0].args[8..12].to_vec(),
        ["-ss", "0.000", "-to", "90.500"]
            .map(OsString::from)
            .to_vec()
    );

    let late = plan(
        &info,
        "/videos/in.mp4",
        &[seg(3_723_004, 3_999_999)],
        CutMode::Fast,
        ExportMode::Separate,
    )
    .unwrap();
    assert_eq!(late.steps[0].args[8], OsString::from("-ss"));
    assert_eq!(late.steps[0].args[9], OsString::from("3723.004"));
    assert_eq!(late.steps[0].args[11], OsString::from("3999.999"));
}

#[test]
fn reencode_flags_follow_container_and_export_mode() {
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Separate, &[true, false]),
        vec![false, false]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.MOV"), ExportMode::Separate, &[false]),
        vec![false]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mkv"), ExportMode::Separate, &[true, false]),
        vec![false, true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Merged, &[true, false]),
        vec![true, true]
    );
    assert_eq!(
        reencode_flags(Path::new("/a.mp4"), ExportMode::Merged, &[true, true]),
        vec![false, false]
    );
}

#[test]
fn reencode_plan_drops_avoid_negative_ts_for_mp4_separate_and_reencodes_flagged_pieces() {
    let info = full_info();

    let sep_mp4 = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mp4"),
            segments: &[seg(6_000, 21_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[false],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert!(
        !sep_mp4.steps[0]
            .args
            .contains(&OsString::from("-avoid_negative_ts")),
        "Fast+Separate mp4 must omit -avoid_negative_ts: {:?}",
        sep_mp4.steps[0].args
    );

    let sep_mov = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.MOV"),
            segments: &[seg(6_000, 21_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert!(
        !sep_mov.steps[0]
            .args
            .contains(&OsString::from("-avoid_negative_ts")),
        "Fast+Separate MOV must omit -avoid_negative_ts: {:?}",
        sep_mov.steps[0].args
    );

    let merged_copy = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mp4"),
            segments: &[seg(0, 5_000), seg(10_000, 15_000)],
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[false, false],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert!(merged_copy.steps[0]
        .args
        .contains(&OsString::from("-avoid_negative_ts")));
    assert!(merged_copy.steps[1]
        .args
        .contains(&OsString::from("-avoid_negative_ts")));

    let merged_reencode = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mkv"),
            segments: &[seg(6_000, 21_000), seg(30_000, 40_000)],
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[false, true],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert_eq!(
        merged_reencode.outputs,
        vec![PathBuf::from("/out/clip.mp4")]
    );
    assert!(merged_reencode.steps[0]
        .args
        .contains(&OsString::from("-c:v")));
    assert!(merged_reencode.steps[1]
        .args
        .contains(&OsString::from("-c:v")));
    assert_eq!(
        merged_reencode.steps[0].final_output,
        PathBuf::from("/out/clip.piece-01.partial.mp4")
    );
    assert_eq!(
        merged_reencode.steps[1].final_output,
        PathBuf::from("/out/clip.piece-02.partial.mp4")
    );

    let sep_mkv_mixed = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mkv"),
            segments: &[seg(0, 5_000), seg(6_000, 21_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[false, true],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert_eq!(
        sep_mkv_mixed.outputs,
        vec![
            PathBuf::from("/out/clip-01.mkv"),
            PathBuf::from("/out/clip-02.mp4"),
        ]
    );
    assert!(sep_mkv_mixed.steps[0]
        .args
        .contains(&OsString::from("copy")));
    assert!(sep_mkv_mixed.steps[1]
        .args
        .contains(&OsString::from("-c:v")));
}

#[test]
fn job_id_tags_temp_and_concat_paths() {
    let info = full_info();
    let sep = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mp4"),
            segments: &[seg(0, 1_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip.piece-01",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: Some(JobId(42)),
        },
        &never,
    )
    .unwrap();
    assert_eq!(
        sep.outputs,
        vec![PathBuf::from("/out/clip.piece-01-01.mp4")]
    );
    assert_eq!(
        sep.steps[0].temp_output,
        PathBuf::from("/out/clip.piece-01-01.vaio-job42.partial.mp4")
    );

    let stale = |p: &Path| p == Path::new("/out/clip.vaio-job42.piece-01.partial.mp4");
    let merged = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mp4"),
            segments: &[seg(0, 1_000), seg(2_000, 3_000)],
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: Some(JobId(42)),
        },
        &stale,
    )
    .unwrap();
    assert_eq!(merged.outputs, vec![PathBuf::from("/out/clip (2).mp4")]);
    assert_eq!(
        merged.steps[0].temp_output,
        PathBuf::from("/out/clip (2).vaio-job42.piece-01.partial.mp4")
    );
    assert_eq!(
        merged.steps[2].temp_output,
        PathBuf::from("/out/clip (2).vaio-job42.partial.mp4")
    );
    assert_eq!(
        merged.support_files[0].path,
        PathBuf::from("/out/clip (2).vaio-job42.concat.txt")
    );
    assert_eq!(
        merged.support_files[0].contents,
        "file '/out/clip (2).vaio-job42.piece-01.partial.mp4'\nfile '/out/clip (2).vaio-job42.piece-02.partial.mp4'\n"
    );
}

#[test]
fn wav_plan_uses_pcm_s16le_silence_fallback_and_wav_paths() {
    let info = full_info();
    let wav_sep = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mkv"),
            segments: &[seg(1_000, 3_500)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Wav,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert_eq!(wav_sep.outputs, vec![PathBuf::from("/out/clip-01.wav")]);
    let args = &wav_sep.steps[0].args;
    assert!(args
        .windows(5)
        .any(|w| w == ["-map", "0:a:0", "-vn", "-c:a", "pcm_s16le"]));

    let mut no_audio = full_info();
    no_audio.audio.clear();
    let silent = plan_export(
        &ExportRequest {
            info: &no_audio,
            source: Path::new("/videos/in.mp4"),
            segments: &[seg(1_000, 3_500)],
            cut: CutMode::Precise,
            export: ExportMode::Separate,
            format: OutputFormat::Wav,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert_eq!(silent.outputs, vec![PathBuf::from("/out/clip-01.wav")]);

    let no_ext = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/noext"),
            segments: &[seg(0, 1_000)],
            cut: CutMode::Fast,
            export: ExportMode::Separate,
            format: OutputFormat::Source,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: None,
        },
        &never,
    )
    .unwrap();
    assert_eq!(no_ext.outputs, vec![PathBuf::from("/out/clip-01.mkv")]);

    let same = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/out/clip.wav"),
            segments: &[seg(0, 1_000)],
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Wav,
            out_dir: Path::new("/out"),
            stem: "clip",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: None,
        },
        &never,
    );
    assert_eq!(same, Err(PlanError::OutputEqualsSource));

    let collision = plan_export(
        &ExportRequest {
            info: &info,
            source: Path::new("/videos/in.mkv"),
            segments: &[seg(0, 1_000), seg(2_000, 3_000)],
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Wav,
            out_dir: Path::new("/out"),
            stem: "name",
            precise_encoder: H264Encoder::X264,
            reencode: &[],
            job_id: Some(JobId(7)),
        },
        &|p: &Path| p == Path::new("/out/name.wav"),
    )
    .unwrap();
    assert_eq!(collision.outputs, vec![PathBuf::from("/out/name (2).wav")]);
    assert_eq!(collision.steps.len(), 3);
    assert!(!collision.steps[2]
        .args
        .contains(&OsString::from("-movflags")));
    let wav_plans = [&wav_sep, &silent, &collision];
    for step in wav_plans.iter().flat_map(|plan| &plan.steps) {
        assert!(!step.args.windows(2).any(|w| w == ["-f", "lavfi"]));
        assert!(step.args.windows(2).any(|w| w == ["-rf64", "auto"]));
    }
    let args = &silent.steps[0].args;
    assert!(args
        .windows(2)
        .any(|w| w == ["-filter_complex", "anullsrc=r=48000:cl=stereo[a]"]));
    assert!(args.windows(2).any(|w| w == ["-t", "2.500"]));
    assert!(args.windows(2).any(|w| w == ["-map", "[a]"]));
    assert!(!no_ext.steps[0].args.iter().any(|arg| arg == "-rf64"));
}
