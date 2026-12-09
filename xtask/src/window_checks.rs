//! `check-frames`: reads a screen recording of a start and fails when the splash and the main
//! window are on screen together. Debug builds paint a marker square in each window when
//! `VAIO_WINDOW_MARKERS=1` is set.

use anyhow::{bail, Context, Result};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

/// Which markers one frame shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Markers {
    splash: bool,
    main: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Counts {
    splash_only: usize,
    main_only: usize,
    both: usize,
    neither: usize,
    /// Frames with neither marker between the splash and the main window.
    gap: usize,
}

/// A marker is 24 x 24 px or more; this many pixels allows for a recording at half size.
const MIN_PIXELS: usize = 100;

/// The ranges are wide: a wide-gamut screen records `#00ff00` as about (117, 251, 76).
fn classify(frame: &[u8]) -> Markers {
    let (mut magenta, mut green) = (0, 0);
    for pixel in frame.as_chunks::<3>().0 {
        match *pixel {
            [r, g, b] if r >= 180 && g <= 90 && b >= 180 => magenta += 1,
            [r, g, b] if r <= 140 && g >= 200 && b <= 110 => green += 1,
            _ => {}
        }
    }
    Markers {
        splash: magenta >= MIN_PIXELS,
        main: green >= MIN_PIXELS,
    }
}

fn count(mut frames: impl Read, frame_len: usize) -> Result<Counts> {
    let mut counts = Counts::default();
    let mut frame = Vec::with_capacity(frame_len);
    // Empty frames since the splash, kept until the main window shows that they were a gap.
    let (mut splash_seen, mut main_seen, mut empty) = (false, false, 0);
    loop {
        frame.clear();
        (&mut frames)
            .take(frame_len as u64)
            .read_to_end(&mut frame)?;
        if frame.is_empty() {
            return Ok(counts);
        }
        if frame.len() != frame_len {
            bail!("the recording ends inside a frame; is --size right?");
        }
        let markers = classify(&frame);
        match (markers.splash, markers.main) {
            (true, true) => counts.both += 1,
            (true, false) => counts.splash_only += 1,
            (false, true) => counts.main_only += 1,
            (false, false) => counts.neither += 1,
        }
        if markers.main && !main_seen {
            main_seen = true;
            counts.gap = empty;
        }
        splash_seen |= markers.splash;
        empty = if markers.splash || markers.main || !splash_seen {
            0
        } else {
            empty + 1
        };
    }
}

fn judge(counts: &Counts) -> Result<()> {
    if counts.both > 0 {
        bail!("{} frames show the splash and the main window", counts.both);
    }
    if counts.splash_only + counts.main_only == 0 {
        bail!("no frame shows a marker: nothing was recorded or markers are off");
    }
    Ok(())
}

fn parse_size(size: &str) -> Result<(usize, usize)> {
    let parsed = size
        .split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)));
    match parsed {
        Some((width, height)) if width > 0 && height > 0 => Ok((width, height)),
        _ => bail!("--size must be <width>x<height>, got {size}"),
    }
}

pub fn run(video: &Path, size: &str) -> Result<()> {
    let (width, height) = parse_size(size)?;
    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(video)
        // Renumbering the frames keeps every recorded frame without `-vsync`, which FFmpeg 8
        // dropped and whose successor FFmpeg 4.4 lacks. Nearest neighbour keeps the colours.
        .args([
            "-vf",
            &format!("settb=1/30,setpts=N,fps=30,scale={width}:{height}:flags=neighbor"),
        ])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdout(Stdio::piped())
        .spawn()
        .context("running ffmpeg")?;
    let frames = ffmpeg.stdout.take().context("ffmpeg has no output")?;
    let counted = count(frames, width * height * 3);
    let status = ffmpeg.wait().context("waiting for ffmpeg")?;
    if !status.success() {
        bail!("ffmpeg could not read {}: {status}", video.display());
    }
    let counts = counted?;
    println!(
        "splash-only={} main-only={} both={} neither={} gap={}",
        counts.splash_only, counts.main_only, counts.both, counts.neither, counts.gap
    );
    judge(&counts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACKGROUND: [u8; 3] = [30, 41, 45];
    const MAGENTA: [u8; 3] = [255, 0, 255];
    const GREEN: [u8; 3] = [0, 255, 0];

    /// A 100 x 100 frame with `pixels` pixels of each colour on a dark background.
    fn frame(colours: &[([u8; 3], usize)]) -> Vec<u8> {
        let mut pixels = vec![BACKGROUND; 10_000];
        let mut next = 0;
        for &(colour, count) in colours {
            pixels[next..next + count].fill(colour);
            next += count;
        }
        pixels.concat()
    }

    fn seen(splash: bool, main: bool) -> Markers {
        Markers { splash, main }
    }

    #[test]
    fn a_frame_is_classified_by_the_markers_it_holds() {
        let both = frame(&[(MAGENTA, 576), (GREEN, 576)]);
        assert_eq!(classify(&both), seen(true, true));
        assert_eq!(classify(&frame(&[(MAGENTA, 576)])), seen(true, false));
        assert_eq!(classify(&frame(&[(GREEN, 576)])), seen(false, true));
        assert_eq!(classify(&frame(&[])), seen(false, false));
    }

    /// A wide-gamut screen and a video codec both move the recorded colour.
    #[test]
    fn recorded_colours_still_count() {
        assert_eq!(
            classify(&frame(&[([234, 51, 247], 576)])),
            seen(true, false)
        );
        assert_eq!(
            classify(&frame(&[([117, 251, 76], 576)])),
            seen(false, true)
        );
    }

    #[test]
    fn a_few_stray_pixels_and_the_theme_colours_are_not_a_marker() {
        let stray = frame(&[(MAGENTA, 20), (GREEN, 20)]);
        assert_eq!(classify(&stray), seen(false, false));
        // Teal and success green of the app themes.
        let theme = frame(&[([45, 212, 191], 2_000), ([22, 163, 74], 2_000)]);
        assert_eq!(classify(&theme), seen(false, false));
    }

    #[test]
    fn frames_are_counted_with_the_gap_between_the_windows() {
        let recording = [
            frame(&[]),
            frame(&[(MAGENTA, 576)]),
            frame(&[]),
            frame(&[(GREEN, 576)]),
            frame(&[(GREEN, 576)]),
            frame(&[(MAGENTA, 576), (GREEN, 576)]),
        ]
        .concat();
        let counts = count(recording.as_slice(), 30_000).unwrap();
        let expected = Counts {
            splash_only: 1,
            main_only: 2,
            both: 1,
            neither: 2,
            gap: 1,
        };
        assert_eq!(counts, expected);
    }

    #[test]
    fn a_cut_off_frame_means_the_size_is_wrong() {
        let recording = vec![0; 45_000];
        assert!(count(recording.as_slice(), 30_000).is_err());
    }

    #[test]
    fn both_windows_in_one_frame_fail_the_check() {
        let counts = Counts {
            splash_only: 30,
            main_only: 30,
            both: 1,
            ..Default::default()
        };
        assert!(judge(&counts).is_err());
    }

    #[test]
    fn a_recording_without_any_marker_fails_the_check() {
        let counts = Counts {
            neither: 180,
            ..Default::default()
        };
        assert!(judge(&counts).is_err());
    }

    #[test]
    fn one_window_at_a_time_passes_the_check() {
        let only_splash = Counts {
            splash_only: 30,
            ..Default::default()
        };
        assert!(judge(&only_splash).is_ok());
        let handover = Counts {
            splash_only: 30,
            main_only: 30,
            gap: 1,
            neither: 1,
            ..Default::default()
        };
        assert!(judge(&handover).is_ok());
    }

    #[test]
    fn the_size_is_width_by_height() {
        assert_eq!(parse_size("1600x900").unwrap(), (1600, 900));
        for wrong in ["1600", "0x900", "1600x", "ax9"] {
            assert!(parse_size(wrong).is_err(), "{wrong}");
        }
    }
}
