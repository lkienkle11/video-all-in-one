//! Headless-capable libmpv implementation of the preview player port.
mod metadata;
mod render_bridge;
mod render_thread;

use libmpv2::Mpv;
use render_thread::Renderer;
use std::{
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use vaio_core::{
    domain::{audio_report::AudioReport, media::MediaInfo, time::TimeMs},
    ports::player::{Frame, PlayerError, VideoPlayer},
};

const SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const MIN_TOLERANCE_MS: u64 = 40;
const MAX_TOLERANCE_MS: u64 = 250;
const MIN_FPS: f64 = 0.1;
const MAX_FPS: f64 = 1000.;
/// A frame shown after a seek that stays settled this long is the frame the clip can show there.
const STABLE_AFTER_SEEK: Duration = Duration::from_millis(200);

/// Plays local video into a fixed RGBA surface; resizing is a later step.
///
/// Commands are synchronous and can wait up to five seconds for decoding.
/// Call them on a control worker, not a UI or async runtime worker. Native
/// rendering has its own thread, joined before this player is destroyed.
pub struct MpvPlayer {
    renderer: Renderer,
    mpv: Arc<Mpv>,
    width: u32,
    height: u32,
    audio: bool,
    info: Option<MediaInfo>,
    sought_to_end: bool,
}

impl MpvPlayer {
    /// Creates a player with real audio and a fixed output size.
    /// Returns a backend error for invalid dimensions or native initialization failure.
    pub fn new(width: u32, height: u32) -> Result<Self, PlayerError> {
        Self::create(width, height, true, None)
    }

    /// Configures audio before loading: `new(width, height)?.with_audio(false)?`
    /// selects mpv's null audio output without opening an audio device.
    /// Recreates the native context with the same dimensions; rejects a loaded player.
    pub fn with_audio(self, enabled: bool) -> Result<Self, PlayerError> {
        if self.info.is_some() {
            return Err(backend("audio must be configured before loading"));
        }
        Self::create(self.width, self.height, enabled, None)
    }

    /// Writes mpv's log to `path`; set before loading, like `with_audio`.
    /// Recreates the native context with the same audio setting and dimensions.
    pub fn with_log_file(self, path: &Path) -> Result<Self, PlayerError> {
        if self.info.is_some() {
            return Err(backend("log file must be configured before loading"));
        }
        Self::create(self.width, self.height, self.audio, Some(path))
    }

    fn create(
        width: u32,
        height: u32,
        audio: bool,
        log_file: Option<&Path>,
    ) -> Result<Self, PlayerError> {
        render_bridge::validate_size(width, height)?;
        let mpv = Arc::new(
            Mpv::with_initializer(|init| {
                init.set_option("config", "no")?;
                init.set_option("terminal", "no")?;
                init.set_option("hwdec", "auto-safe")?;
                init.set_option("vo", "libmpv")?;
                init.set_option("keep-open", "yes")?;
                init.set_option("pause", "yes")?;
                if !audio {
                    init.set_option("ao", "null")?;
                }
                #[cfg(debug_assertions)]
                if let Some(device) = std::env::var("VAIO_AUDIO_DEVICE")
                    .ok()
                    .filter(|device| audio && !device.is_empty())
                {
                    init.set_option("audio-device", device.as_str())?;
                }
                if let Some(path) = log_file {
                    if let Some(text) = path.to_str() {
                        init.set_option("log-file", text)?;
                        init.set_option("msg-level", "all=v")?;
                    }
                }
                Ok(())
            })
            .map_err(backend)?,
        );
        let renderer = Renderer::start(mpv.clone(), width, height)?;
        Ok(Self {
            renderer,
            mpv,
            width,
            height,
            audio,
            info: None,
            sought_to_end: false,
        })
    }

    /// Selects mpv's audio output driver (`""` is the system default) and opens the sound again,
    /// because mpv turns the audio track off when an output fails.
    pub fn set_audio_output(&mut self, driver: &str) -> Result<(), PlayerError> {
        self.mpv.set_property("ao", driver).map_err(backend)?;
        self.mpv.set_property("aid", "no").map_err(backend)?;
        self.mpv.set_property("aid", "auto").map_err(backend)
    }

    /// Whether mpv currently mutes the sound; `false` when mpv cannot tell.
    pub fn is_muted(&self) -> bool {
        self.mpv.get_property::<bool>("mute").unwrap_or(false)
    }

    /// One frame of the loaded clip, never below the 40 ms a 25 fps clip needs.
    fn frame_ms(&self, duration: TimeMs) -> u64 {
        frame_tolerance_ms(self.mpv.get_property::<f64>("container-fps").ok(), duration)
    }

    fn wait_for_frame(
        &self,
        started: Instant,
        target: Option<TimeMs>,
        tolerance: u64,
        allow_settle: bool,
    ) -> Result<(), PlayerError> {
        let deadline = started + SETTLE_TIMEOUT;
        let mut settle = Settle::new(allow_settle);
        loop {
            // A paused seek may render before seeking clears, with no further
            // notification. Retain that frame while polling the flag and time.
            if let Some(frame) = self.renderer.latest()? {
                let position = self
                    .mpv
                    .get_property::<f64>("playback-time")
                    .ok()
                    .and_then(TimeMs::from_secs_f64);
                let settled = !self.mpv.get_property::<bool>("seeking").map_err(backend)?;
                let fresh = frame.at >= started && settled;
                if fresh
                    && position.is_some_and(|position| {
                        target.is_none_or(|target| position.0.abs_diff(target.0) <= tolerance)
                    })
                {
                    return Ok(());
                }
                if target.is_some() && settle.observe(Instant::now(), frame.at, position, fresh) {
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                return Err(backend("no settled post-command frame within 5 seconds"));
            }
            thread::sleep(Duration::from_millis(1));
        }
    }
}

impl VideoPlayer for MpvPlayer {
    fn load(&mut self, path: &Path) -> Result<MediaInfo, PlayerError> {
        self.info = None;
        self.sought_to_end = false;
        self.mpv.command("stop", &[]).map_err(backend)?;
        self.renderer.clear()?;
        let path = path
            .canonicalize()
            .map_err(|error| PlayerError::Unsupported(error.to_string()))?;
        let path = path
            .to_str()
            .ok_or_else(|| PlayerError::Unsupported("path is not UTF-8".into()))?;
        self.mpv.set_property("pause", true).map_err(backend)?;
        let started = Instant::now();
        self.mpv
            .command("loadfile", &[path, "replace"])
            .map_err(|error| PlayerError::Unsupported(error.to_string()))?;
        self.wait_for_frame(started, None, MIN_TOLERANCE_MS, false)
            .map_err(|error| PlayerError::Unsupported(format!("{path}: {error:?}")))?;
        let info = metadata::read(&self.mpv)?;
        self.info = Some(info.clone());
        Ok(info)
    }

    fn play(&mut self) {
        if self.info.is_some() {
            self.sought_to_end = false;
            if let Err(error) = self.mpv.set_property("pause", false) {
                self.renderer.record_error(backend(error));
            }
        }
    }

    fn pause(&mut self) {
        if let Err(error) = self.mpv.set_property("pause", true) {
            self.renderer.record_error(backend(error));
        }
    }

    fn set_muted(&mut self, muted: bool) {
        if let Err(error) = self.mpv.set_property("mute", muted) {
            self.renderer.record_error(backend(error));
        }
    }

    fn seek(&mut self, to: TimeMs) -> Result<(), PlayerError> {
        let duration = self.info.as_ref().ok_or(PlayerError::NotLoaded)?.duration;
        if to > duration {
            return Err(PlayerError::OutOfRange {
                requested: to,
                duration,
            });
        }
        // One frame is the finest the clip can show: accept a position within it, and land a
        // seek to the very end on the last frame, which starts a frame before the duration.
        // A seek to 0 may also land before the first video frame when video starts after audio.
        let frame = self.frame_ms(duration);
        let settle_without_match = is_end_seek(to, duration, frame) || to == TimeMs(0);
        let end_target = TimeMs(duration.0.saturating_sub((frame / 2).min(duration.0 / 4)));
        let seeking_to_end = duration.0 > 0 && to >= end_target;
        let to = to.min(end_target);
        // Freeze the target until its pixels and playback time agree, then
        // restore the caller's playback state even when the seek fails.
        let paused = self.mpv.get_property::<bool>("pause").map_err(backend)?;
        self.mpv.set_property("pause", true).map_err(backend)?;
        let started = Instant::now();
        let result = self
            .mpv
            .command(
                "seek",
                &[&format!("{:.6}", to.as_secs_f64()), "absolute+exact"],
            )
            .map_err(backend)
            .and_then(|()| {
                self.sought_to_end = false;
                self.wait_for_frame(started, Some(to), frame, settle_without_match)
            });
        let restored = self.mpv.set_property("pause", paused).map_err(backend);
        result.and(restored)?;
        self.sought_to_end = paused && seeking_to_end;
        Ok(())
    }

    fn position(&self) -> TimeMs {
        if self.info.is_none() {
            return TimeMs(0);
        }
        self.mpv
            .get_property::<f64>("playback-time")
            .ok()
            .and_then(TimeMs::from_secs_f64)
            .unwrap_or(TimeMs(0))
    }

    fn at_end(&self) -> bool {
        if self.info.is_none() {
            return false;
        }
        // `eof-reached` fires when the demuxer/decoder ends, while audio output can still be
        // draining; with `keep-open=yes`, mpv sets `pause` once playback actually finishes.
        let paused = self.mpv.get_property::<bool>("pause").unwrap_or(false);
        paused
            && (self.sought_to_end
                || self
                    .mpv
                    .get_property::<bool>("eof-reached")
                    .unwrap_or(false))
    }

    fn current_frame(&self) -> Option<Frame> {
        self.info.as_ref()?;
        let rendered = self.renderer.latest().ok()??;
        Frame::new(self.width, self.height, rendered.rgba, self.position())
    }

    fn silence_audio(&mut self) {
        // Sound is optional here: a refused switch must not fail the preview.
        if let Err(error) = self.set_audio_output("null") {
            eprintln!("Preview silent audio output failed: {error:?}");
        }
    }

    fn retry_audio(&mut self) {
        if let Err(error) = self.set_audio_output("") {
            eprintln!("Preview audio retry failed: {error:?}");
        }
    }

    fn audio_report(&self) -> Option<AudioReport> {
        self.info.as_ref()?;
        let text = |name: &str| self.mpv.get_property::<String>(name).ok();
        let number = |name: &str| u32::try_from(self.mpv.get_property::<i64>(name).ok()?).ok();
        let rate = number("audio-params/samplerate");
        let channels = number("audio-params/channel-count");
        let params = (rate.is_some() || channels.is_some()).then(|| {
            format!(
                "{} Hz {}",
                rate.unwrap_or_default(),
                channels.unwrap_or_default()
            )
        });
        Some(AudioReport {
            codec: text("audio-codec-name"),
            params,
            output: text("current-ao"),
            device: text("audio-device"),
        })
    }
}

/// One frame of the clip in milliseconds: never below the 40 ms a 25 fps clip needs, and never
/// above 250 ms or a fifth of the clip. A missing, zero, NaN or absurd rate gives 40 ms.
fn frame_tolerance_ms(fps: Option<f64>, duration: TimeMs) -> u64 {
    let frame = match fps {
        Some(fps) if fps.is_finite() && (MIN_FPS..=MAX_FPS).contains(&fps) => {
            ((1000. / fps).ceil() as u64).max(MIN_TOLERANCE_MS)
        }
        _ => MIN_TOLERANCE_MS,
    };
    frame
        .min(MAX_TOLERANCE_MS)
        .min(duration.0 / 5)
        .max(MIN_TOLERANCE_MS)
}

/// A target at or beyond `duration - 2 * tolerance` may lie past the last decodable frame
/// (audio longer than video), so only such a seek may settle on the frame that stays.
fn is_end_seek(target: TimeMs, duration: TimeMs, tolerance: u64) -> bool {
    target.0.saturating_add(2 * tolerance) >= duration.0
}

/// Decides when a boundary seek (to 0 before a delayed first video frame, or at/near the end
/// when audio outlasts video) has settled: a fresh frame with a known position that has stayed
/// unchanged for `STABLE_AFTER_SEEK`. Any other seek relies on the tolerance check alone.
struct Settle {
    allow_settle: bool,
    seen: Option<(Instant, TimeMs)>,
    since: Option<Instant>,
}

impl Settle {
    fn new(allow_settle: bool) -> Self {
        Self {
            allow_settle,
            seen: None,
            since: None,
        }
    }

    fn observe(
        &mut self,
        now: Instant,
        frame_at: Instant,
        position: Option<TimeMs>,
        fresh: bool,
    ) -> bool {
        let Some(position) = position.filter(|_| self.allow_settle && fresh) else {
            self.seen = None;
            self.since = None;
            return false;
        };
        if self.seen != Some((frame_at, position)) {
            self.seen = Some((frame_at, position));
            self.since = Some(now);
            return false;
        }
        self.since
            .is_some_and(|since| now.duration_since(since) >= STABLE_AFTER_SEEK)
    }
}

fn backend(error: impl std::fmt::Display) -> PlayerError {
    PlayerError::Backend(error.to_string())
}

#[cfg(test)]
mod tests;
