//! Real exports: merges keep the requested length, and odd picture sizes encode.

use super::{execute_with_failed_step, tests::Fixture, SubtitleSource};
use crate::ffprobe::parse_ffprobe_json;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode, H264Encoder, OutputFormat},
        segment::Segment,
        time::TimeMs,
    },
    services::media_planner::{plan_export, ExportRequest},
};

fn ffmpeg(f: &Fixture, args: &[&str], out: &Path) {
    let status = Command::new(&f.tools.ffmpeg)
        .args(["-v", "error", "-nostdin"])
        .args(args)
        .arg(out)
        .status()
        .unwrap();
    assert!(status.success());
}

async fn merge(f: &Fixture, source: &Path, segments: &[Segment], reencode: bool) -> PathBuf {
    let json = Command::new(&f.tools.ffprobe)
        .args(crate::ffprobe::ffprobe_args(source).unwrap())
        .output()
        .unwrap();
    let info = parse_ffprobe_json(std::str::from_utf8(&json.stdout).unwrap()).unwrap();
    let flags = vec![true; segments.len()];
    let plan = plan_export(
        &ExportRequest {
            info: &info,
            source,
            segments,
            cut: CutMode::Fast,
            export: ExportMode::Merged,
            format: OutputFormat::Source,
            out_dir: &f.dir,
            stem: "joined",
            precise_encoder: H264Encoder::X264,
            reencode: if reencode { &flags } else { &[] },
            job_id: None,
        },
        &Path::exists,
    )
    .unwrap();
    // As the runner does: the source's subtitles are added to the joined file.
    let subtitles = SubtitleSource {
        source,
        info: &info,
        segments,
    };
    let cancel = CancellationToken::new();
    let outputs = execute_with_failed_step(&plan, Some(subtitles), &f.tools, |_| {}, cancel).await;
    outputs.unwrap().remove(0)
}

/// Seconds of decoded audio, at 48 kHz mono.
fn audio_seconds(f: &Fixture, path: &Path) -> f64 {
    let pcm = Command::new(&f.tools.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args([
            "-map", "0:a:0", "-f", "s16le", "-ac", "1", "-ar", "48000", "-",
        ])
        .output()
        .unwrap();
    pcm.stdout.len() as f64 / 2.0 / 48_000.0
}

fn video_frames(f: &Fixture, path: &Path) -> u64 {
    let out = Command::new(&f.tools.ffprobe)
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

/// Twenty segments of 2 s that start and end between 29.97 fps frames.
fn twenty() -> Vec<Segment> {
    (0..20)
        .map(|i| Segment::new(TimeMs(i * 3_000 + 10), TimeMs(i * 3_000 + 2_010)))
        .collect()
}

#[tokio::test]
async fn twenty_merged_video_segments_keep_the_requested_length() {
    for ext in ["mp4", "mov", "mkv"] {
        let f = Fixture::new();
        let source = f.dir.join(format!("ntsc.{ext}"));
        let video = "testsrc2=size=160x120:rate=30000/1001:duration=61";
        let audio = "sine=frequency=440:sample_rate=48000:duration=61";
        let args = ["-f", "lavfi", "-i", video, "-f", "lavfi", "-i", audio];
        let codecs = ["-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac"];
        ffmpeg(&f, &[args.as_slice(), codecs.as_slice()].concat(), &source);
        let output = merge(&f, &source, &twenty(), true).await;
        assert_eq!(output.extension().unwrap(), ext);
        // 40 s is 1198.8 frames.
        assert_eq!(video_frames(&f, &output), 1_199, "{ext}");
        let sound = audio_seconds(&f, &output);
        assert!((sound - 40.0).abs() <= 0.034, "{ext}: {sound}");
    }
}

#[tokio::test]
async fn twenty_merged_audio_only_segments_keep_the_requested_length() {
    for ext in ["m4a", "mp3", "mp4"] {
        let f = Fixture::new();
        let source = f.dir.join(format!("tone.{ext}"));
        let tone = "sine=frequency=440:sample_rate=44100:duration=61";
        ffmpeg(&f, &["-f", "lavfi", "-i", tone], &source);
        let output = merge(&f, &source, &twenty(), false).await;
        assert_eq!(output.extension().unwrap(), ext);
        let sound = audio_seconds(&f, &output);
        assert!((sound - 40.0).abs() <= 0.06, "{ext}: {sound}");
    }
}

#[tokio::test]
async fn odd_sized_sources_are_encoded_at_the_next_even_size_down() {
    let f = Fixture::new();
    let source = f.dir.join("odd.mp4");
    // `testsrc2` rounds odd sizes down itself, so the older `testsrc` draws this one.
    let video = "testsrc=size=321x241:rate=25:duration=4";
    let codecs = ["-vf", "format=rgb24,format=yuv444p", "-c:v", "libx264"];
    let args = ["-f", "lavfi", "-i", video];
    ffmpeg(&f, &[args.as_slice(), codecs.as_slice()].concat(), &source);
    let segments = [Segment::new(TimeMs(500), TimeMs(2_500))];
    let output = merge(&f, &source, &segments, true).await;
    let size = Command::new(&f.tools.ffprobe)
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=width,height", "-of", "csv=p=0"])
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&size.stdout).trim(), "320,240");
}

#[tokio::test]
async fn merged_audio_tracks_keep_their_titles_and_languages() {
    for (ext, with_subtitles) in [("mp4", false), ("mp4", true), ("mov", true), ("mkv", true)] {
        let f = Fixture::new();
        let source = f.dir.join(format!("titled.{ext}"));
        let cues = f.dir.join("cues.srt");
        std::fs::write(&cues, "1\n00:00:00,500 --> 00:00:01,500\nhi\n").unwrap();
        let video = "testsrc2=size=64x64:rate=25:duration=4";
        let mut args = vec![
            "-f",
            "lavfi",
            "-i",
            video,
            "-f",
            "lavfi",
            "-i",
            "sine=duration=4",
        ];
        if with_subtitles {
            args.extend(["-i", cues.to_str().unwrap()]);
        }
        args.extend(["-map", "0:v", "-map", "1:a", "-map", "1:a", "-c:a", "aac"]);
        if with_subtitles {
            let codec = if ext == "mkv" { "srt" } else { "mov_text" };
            args.extend(["-map", "2:s", "-c:s", codec]);
        }
        args.extend([
            "-metadata:s:a:0",
            "title=Main",
            "-metadata:s:a:0",
            "language=eng",
        ]);
        args.extend(["-metadata:s:a:1", "title=Commentary = 2"]);
        args.extend(["-metadata:s:a:1", "language=jpn", "-c:v", "libx264"]);
        ffmpeg(&f, &args, &source);
        let segments = [
            Segment::new(TimeMs(0), TimeMs(1_000)),
            Segment::new(TimeMs(2_000), TimeMs(3_000)),
        ];
        let output = merge(&f, &source, &segments, true).await;
        let out = Command::new(&f.tools.ffprobe)
            .args(crate::ffprobe::ffprobe_args(&output).unwrap())
            .output()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let tracks: Vec<_> = json["streams"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|stream| stream["codec_type"] == "audio")
            .map(|stream| {
                let tags = &stream["tags"];
                // mp4 and mov report the title as `name`.
                let title = tags["title"].as_str().or(tags["name"].as_str());
                (title.unwrap_or(""), tags["language"].as_str().unwrap_or(""))
            })
            .collect();
        let expected = [("Main", "eng"), ("Commentary = 2", "jpn")];
        assert_eq!(tracks, expected, "{ext}, subtitles {with_subtitles}");
    }
}
