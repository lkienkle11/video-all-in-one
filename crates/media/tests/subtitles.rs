//! Embedded subtitles stay aligned with the picture after a cut.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use tokio_util::sync::CancellationToken;
use vaio_core::{
    domain::{
        export::{CutMode, ExportMode},
        job::{FailureKind, Job, JobId, JobKind, JobState},
        media::MediaInfo,
    },
    ports::{export_runner::ExportRunner, JobStore, StoreError, StoredJob},
};
use vaio_media::{
    export_runner::{ExportJobPayload, FfmpegExportRunner},
    ffmpeg::FfmpegPaths,
    ffprobe::{ffprobe_args, parse_ffprobe_json},
};

struct Stored(StoredJob);
impl JobStore for Stored {
    fn get(&self, _: JobId) -> Result<StoredJob, StoreError> {
        Ok(self.0.clone())
    }
    fn insert(&self, _: JobKind, _: &str) -> Result<JobId, StoreError> {
        unreachable!()
    }
    fn list(&self) -> Result<Vec<StoredJob>, StoreError> {
        unreachable!()
    }
    fn transition_with_failure_kind(
        &self,
        _: JobId,
        _: JobState,
        _: Option<&str>,
        _: Option<FailureKind>,
    ) -> Result<(), StoreError> {
        unreachable!()
    }
    fn recover_interrupted(&self) -> Result<Vec<JobId>, StoreError> {
        unreachable!()
    }
    fn claim_next(&self) -> Result<Option<StoredJob>, StoreError> {
        unreachable!()
    }
    fn list_by_state(&self, _: JobState) -> Result<Vec<StoredJob>, StoreError> {
        unreachable!()
    }
}

/// Source cues in seconds.
const CUES: [(u64, u64); 4] = [(2, 5), (8, 13), (15, 18), (28, 34)];

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "vaio-subs-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ffmpeg(args: &[&str], paths: &[&Path]) -> Vec<u8> {
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-nostdin", "-y"]);
    let mut paths = paths.iter();
    for arg in args {
        match *arg {
            "{}" => command.arg(paths.next().unwrap()),
            text => command.arg(text),
        };
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// A PGS stream that shows one small picture during each source cue.
fn pgs() -> Vec<u8> {
    fn packet(out: &mut Vec<u8>, seconds: u64, kind: u8, payload: &[u8]) {
        out.extend(b"PG");
        out.extend((seconds as u32 * 90_000).to_be_bytes());
        out.extend([0; 4]);
        out.push(kind);
        out.extend((payload.len() as u16).to_be_bytes());
        out.extend(payload);
    }
    let mut out = Vec::new();
    // Without an empty set at time 0 FFmpeg moves the first picture there.
    packet(
        &mut out,
        0,
        0x16,
        &[1, 64, 0, 240, 0x10, 0, 100, 0x80, 0, 0, 0],
    );
    packet(&mut out, 0, 0x80, &[]);
    for (number, &(start, end)) in CUES.iter().enumerate() {
        let n = number as u8 * 2;
        let window = [1, 0, 0, 0, 0, 0, 0, 16, 0, 16];
        let mut show = vec![1, 64, 0, 240, 0x10, 0, n, 0x80, 0, 0, 1];
        show.extend([0, 0, 0, 0, 0, 0, 0, 0]);
        packet(&mut out, start, 0x16, &show);
        packet(&mut out, start, 0x17, &window);
        packet(&mut out, start, 0x14, &[0, 0, 1, 235, 128, 128, 255]);
        let mut object = vec![0, 0, 0, 0xc0, 0, 0, 0, 0, 16, 0, 16];
        for _ in 0..16 {
            object.extend([0, 0x90, 1, 0, 0]);
        }
        let length = (object.len() - 7) as u32;
        object[4..7].copy_from_slice(&length.to_be_bytes()[1..]);
        packet(&mut out, start, 0x15, &object);
        packet(&mut out, start, 0x80, &[]);
        let clear = [1, 64, 0, 240, 0x10, 0, n + 1, 0, 0, 0, 0];
        packet(&mut out, end, 0x16, &clear);
        packet(&mut out, end, 0x17, &window);
        packet(&mut out, end, 0x80, &[]);
    }
    out
}

/// A 40 s video with a keyframe every 5 s, two audio tracks and two text subtitle
/// streams; mkv also gets a PGS stream and an attached font.
fn source(dir: &Path, ext: &str) -> PathBuf {
    let srt = dir.join("in.srt");
    let ass = dir.join("in.ass");
    let time = |s: u64| format!("00:00:{s:02},000");
    let text: String = CUES
        .iter()
        .enumerate()
        .map(|(i, &(a, b))| format!("{}\n{} --> {}\ncue {i}\n\n", i + 1, time(a), time(b)))
        .collect();
    fs::write(&srt, text).unwrap();
    ffmpeg(&["-i", "{}", "{}"], &[&srt, &ass]);
    let sup = dir.join("in.sup");
    fs::write(&sup, pgs()).unwrap();
    let font = dir.join("font.ttf");
    fs::write(&font, b"font").unwrap();
    let out = dir.join(format!("source.{ext}"));
    let mkv = ext == "mkv";
    let mut args = vec![
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=320x240:rate=30",
        "-f",
        "lavfi",
        "-i",
        "sine",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=800",
        "-i",
        "{}",
        "-i",
        "{}",
    ];
    let mut paths: Vec<&Path> = vec![&srt, &ass];
    if mkv {
        args.extend(["-i", "{}"]);
        paths.push(&sup);
    }
    args.extend([
        "-map", "0", "-map", "1", "-map", "2", "-map", "3", "-map", "4",
    ]);
    if mkv {
        args.extend(["-map", "5", "-attach", "{}"]);
        args.extend(["-metadata:s:t", "mimetype=application/x-truetype-font"]);
        // Windows FFmpeg would otherwise store the whole path as the name.
        args.extend(["-metadata:s:t", "filename=font.ttf"]);
        args.extend(["-c:s:0", "srt", "-c:s:1", "ass", "-c:s:2", "copy"]);
        paths.push(&font);
    } else {
        args.extend(["-c:s", "mov_text"]);
    }
    args.extend([
        "-t",
        "40",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-g",
        "150",
        "-sc_threshold",
        "0",
        "-c:a",
        "aac",
        "-metadata:s:s:0",
        "language=eng",
        "-metadata:s:s:0",
        "title=English",
        "-metadata:s:s:1",
        "language=vie",
        "-metadata:s:s:1",
        "title=Vietsub",
        "{}",
    ]);
    paths.push(&out);
    ffmpeg(&args, &paths);
    for file in [srt, ass, sup, font] {
        fs::remove_file(file).unwrap();
    }
    out
}

fn probe(path: &Path) -> MediaInfo {
    let output = Command::new("ffprobe")
        .args(ffprobe_args(path).unwrap())
        .output()
        .unwrap();
    parse_ffprobe_json(std::str::from_utf8(&output.stdout).unwrap()).unwrap()
}

/// Start and end in milliseconds of every cue of a text subtitle stream.
fn cues(path: &Path, stream: usize) -> Vec<(u64, u64)> {
    let map = format!("0:s:{stream}");
    let out = ffmpeg(&["-i", "{}", "-map", &map, "-f", "srt", "-"], &[path]);
    let ms = |t: &str| {
        t.trim()
            .split([':', ','])
            .map(|n| n.parse::<u64>().unwrap())
            .zip([3_600_000, 60_000, 1_000, 1])
            .map(|(n, scale)| n * scale)
            .sum::<u64>()
    };
    String::from_utf8(out)
        .unwrap()
        .lines()
        .filter_map(|line| line.split_once(" --> "))
        .map(|(a, b)| (ms(a), ms(b)))
        .collect()
}

fn packet_times(path: &Path, stream: &str) -> Vec<f64> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", stream])
        .args(["-show_entries", "packet=pts_time", "-of", "csv=p=0"])
        .arg(path)
        .output()
        .unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| l.trim().trim_end_matches(',').parse().ok())
        .collect()
}

async fn export(
    payload: &ExportJobPayload,
    ffmpeg: PathBuf,
) -> Result<Vec<PathBuf>, vaio_core::ports::export_runner::RunFailure> {
    let job = Job::new(JobId(23), JobKind::Cut);
    let store = Arc::new(Stored(StoredJob {
        job: job.clone(),
        payload: payload.to_json().unwrap(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }));
    let tools = FfmpegPaths {
        ffmpeg,
        ffprobe: "ffprobe".into(),
    };
    FfmpegExportRunner::new(store, tools)
        .run(&job, &mut |_| {}, CancellationToken::new())
        .await
}

fn payload(dir: &Path, source: &Path, export: ExportMode, stem: &str) -> ExportJobPayload {
    ExportJobPayload {
        source: source.to_path_buf(),
        segments: match export {
            ExportMode::Separate => vec![(10_000, 30_000)],
            ExportMode::Merged => vec![(0, 10_000), (20_000, 30_000)],
        },
        cut: CutMode::Fast,
        export,
        format: None,
        out_dir: dir.to_path_buf(),
        stem: stem.into(),
        force_reencode: false,
    }
}

async fn follows_the_cut(ext: &str) {
    let dir = Dir::new();
    let source = source(&dir.0, ext);
    let cases = [
        ("copy", ExportMode::Separate, false),
        ("encode", ExportMode::Separate, true),
        ("merged", ExportMode::Merged, false),
    ];
    for (stem, mode, force) in cases {
        let mut job = payload(&dir.0, &source, mode, stem);
        job.force_reencode = force;
        let outputs = export(&job, "ffmpeg".into()).await.unwrap();
        let output = &outputs[0];
        let expected: &[(u64, u64)] = match mode {
            ExportMode::Separate => &[(0, 3_000), (5_000, 8_000), (18_000, 20_000)],
            ExportMode::Merged => &[(2_000, 5_000), (8_000, 10_000), (18_000, 20_000)],
        };
        for stream in 0..2 {
            let found = cues(output, stream);
            assert_eq!(found.len(), expected.len(), "{ext} {stem}: {found:?}");
            for (&(a, b), &(x, y)) in found.iter().zip(expected) {
                assert!(
                    a.abs_diff(x) <= 100 && b.abs_diff(y) <= 100,
                    "{ext} {stem} stream {stream}: {found:?}"
                );
            }
        }
        let info = probe(output);
        assert!(info.duration.0.abs_diff(20_000) <= 100, "{ext} {stem}");
        assert_eq!(info.audio.len(), 2, "{ext} {stem}");
        let labels: Vec<_> = info
            .subtitles
            .iter()
            .take(2)
            .map(|s| (s.language.as_deref(), s.title.as_deref()))
            .collect();
        assert_eq!(
            labels,
            [
                (Some("eng"), Some("English")),
                (Some("vie"), Some("Vietsub"))
            ],
            "{ext} {stem}"
        );
        if ext == "mkv" {
            assert_eq!(info.subtitles.len(), 3);
            assert_eq!(info.subtitles[1].codec, "ass");
            assert!(info.subtitles[2].is_pgs());
            let times = packet_times(output, "s:2");
            let shown: &[f64] = match mode {
                ExportMode::Separate => &[0.0, 3.0, 5.0, 8.0, 18.0],
                ExportMode::Merged => &[2.0, 5.0, 8.0, 10.0, 18.0],
            };
            for want in shown {
                assert!(
                    times.iter().any(|t| (t - want).abs() <= 0.1),
                    "{stem}: {times:?}"
                );
            }
            let attached = Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", "t"])
                .args(["-show_entries", "stream_tags=filename", "-of", "csv=p=0"])
                .arg(output)
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&attached.stdout).trim(),
                "font.ttf",
                "{stem}"
            );
        }
    }
    let mut expected = vec![
        format!("copy-01.{ext}"),
        format!("encode-01.{ext}"),
        format!("merged.{ext}"),
        format!("source.{ext}"),
    ];
    expected.sort();
    assert_eq!(dir.files(), expected, "temporary files were left behind");
}

#[tokio::test]
async fn subtitles_follow_the_cut_mp4() {
    follows_the_cut("mp4").await;
}

#[tokio::test]
async fn subtitles_follow_the_cut_mov() {
    follows_the_cut("mov").await;
}

#[tokio::test]
async fn subtitles_follow_the_cut_mkv() {
    follows_the_cut("mkv").await;
}

#[cfg(unix)]
#[tokio::test]
async fn unreadable_subtitle_fails_the_job() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new();
    let tools = Dir::new();
    let source = source(&dir.0, "mkv");
    let wrapper = tools.0.join("ffmpeg");
    fs::write(
        &wrapper,
        "#!/bin/sh\ncase \"$*\" in *\"-map 0:s:1\"*) echo 'Invalid data found' >&2; exit 1 ;; esac\nexec ffmpeg \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
    for (stem, mode) in [("a", ExportMode::Separate), ("b", ExportMode::Merged)] {
        let job = payload(&dir.0, &source, mode, stem);
        let failure = export(&job, wrapper.clone()).await.unwrap_err();
        assert!(failure.detail().contains("Invalid data"), "{failure}");
        assert_eq!(dir.files(), ["source.mkv"], "{stem}");
    }
}

#[tokio::test]
async fn subtitles_that_are_not_utf8_fail_the_job() {
    // FFmpeg copies the mkv stream byte for byte and converts the mp4 one.
    for ext in ["mkv", "mp4"] {
        let dir = Dir::new();
        let source = source(&dir.0, ext);
        let mut bytes = fs::read(&source).unwrap();
        let mut patched = 0;
        for at in 0..bytes.len() - 5 {
            if &bytes[at..at + 5] == b"cue 1" {
                bytes[at + 2] = 0xe9; // "é" in Latin-1
                patched += 1;
            }
        }
        assert!(patched > 0);
        fs::write(&source, bytes).unwrap();
        for (stem, mode) in [("a", ExportMode::Separate), ("b", ExportMode::Merged)] {
            let job = payload(&dir.0, &source, mode, stem);
            let failure = export(&job, "ffmpeg".into())
                .await
                .expect_err("damaged subtitles were exported");
            assert!(
                failure.detail().contains("not valid UTF-8 text"),
                "{ext} {stem}: {failure}"
            );
            assert_eq!(dir.files(), [format!("source.{ext}")], "{ext} {stem}");
        }
    }
}
