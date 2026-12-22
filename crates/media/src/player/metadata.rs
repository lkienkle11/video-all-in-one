//! Translates native track properties into the core's media description.
use super::backend;
use libmpv2::Mpv;
use vaio_core::{
    domain::{
        media::{AudioStream, MediaInfo, VideoStream},
        time::TimeMs,
    },
    ports::player::PlayerError,
};

pub(super) fn read(mpv: &Mpv) -> Result<MediaInfo, PlayerError> {
    let duration = TimeMs::from_secs_f64(mpv.get_property("duration").map_err(backend)?)
        .ok_or_else(|| backend("invalid media duration"))?;
    let mut info = MediaInfo {
        duration,
        container: mpv.get_property("file-format").map_err(backend)?,
        file_size: None,
        bit_rate: None,
        video: None,
        audio: Vec::new(),
        subtitles: Vec::new(),
    };
    let count: i64 = mpv.get_property("track-list/count").map_err(backend)?;
    for index in 0..count {
        let prefix = format!("track-list/{index}");
        let kind: String = mpv
            .get_property(&format!("{prefix}/type"))
            .map_err(backend)?;
        match kind.as_str() {
            "video" if info.video.is_none() => {
                info.video = Some(VideoStream {
                    codec: mpv
                        .get_property(&format!("{prefix}/codec"))
                        .map_err(backend)?,
                    width: picture_size(mpv, &format!("{prefix}/demux-w"), "video-params/w")?,
                    height: picture_size(mpv, &format!("{prefix}/demux-h"), "video-params/h")?,
                    frame_rate: None,
                });
            }
            "audio" => info.audio.push(AudioStream {
                codec: mpv
                    .get_property(&format!("{prefix}/codec"))
                    .map_err(backend)?,
                channels: dimension(mpv, &format!("{prefix}/demux-channel-count"))?,
                sample_rate: None,
                title: None,
                language: None,
            }),
            _ => (),
        }
    }
    Ok(info)
}

fn dimension(mpv: &Mpv, name: &str) -> Result<u32, PlayerError> {
    u32::try_from(mpv.get_property::<i64>(name).map_err(backend)?).map_err(backend)
}

/// The picture size from the demuxer, or from the decoded picture when the demuxer gives none
/// (MPEG-4 part 2 in MP4 does not). The first frame has been decoded when this runs.
fn picture_size(mpv: &Mpv, from_demuxer: &str, from_decoder: &str) -> Result<u32, PlayerError> {
    dimension(mpv, from_demuxer).or_else(|_| dimension(mpv, from_decoder))
}
