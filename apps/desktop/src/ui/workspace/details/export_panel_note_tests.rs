//! The one-line notes under the file name: a source saved as MP4, and dropped subtitles.

use super::*;
use vaio_core::domain::media::SubtitleStream;

const MP4_NOTE: &str = "Video này sẽ được lưu thành MP4.";
const SUBTITLE_NOTE: &str = "Phụ đề dạng ảnh sẽ không được giữ lại.";

fn show_source(
    cx: &mut gpui_kit::TestAppContext,
    h: &ReencodeHarness,
    name: &str,
    subtitle: Option<&str>,
    format: OutputFormat,
) {
    let path = h.dir.join(name);
    let mut info = sample_info();
    info.subtitles = subtitle
        .map(|codec| SubtitleStream {
            codec: codec.to_string(),
            language: None,
            title: None,
            disposition: Vec::new(),
        })
        .into_iter()
        .collect();
    cx.update_window(h.handle, |_, w, cx| {
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info, cx);
            state.edit_draft(&path, cx, |draft| {
                draft.format = format;
                draft.folder = h.dir.to_string_lossy().into_owned();
            });
            state.select(path.clone(), cx);
        });
        h.panel.update(cx, |panel, cx| panel.follow_source(w, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn note(
    cx: &mut gpui_kit::TestAppContext,
    h: &ReencodeHarness,
    id: &'static str,
) -> Option<String> {
    let mut label = None;
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        label = w
            .try_find(id)
            .map(|node| node.label().unwrap_or_default().to_string());
    })
    .unwrap();
    label
}

#[gpui_kit::test]
async fn webm_source_shows_mp4_note(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    for (name, format, extension, expected) in [
        ("a.webm", OutputFormat::Source, ".mp4", Some(MP4_NOTE)),
        ("b.avi", OutputFormat::Source, ".mp4", Some(MP4_NOTE)),
        ("c.mp4", OutputFormat::Source, ".mp4", None),
        ("d.mov", OutputFormat::Source, ".mov", None),
        ("e.mkv", OutputFormat::Source, ".mkv", None),
        ("f.webm", OutputFormat::Mp4, ".mp4", None),
        ("g.webm", OutputFormat::Wav, ".wav", None),
    ] {
        show_source(cx, &h, name, None, format);
        assert_eq!(
            note(cx, &h, "export-stem-extension").as_deref(),
            Some(extension),
            "{name}"
        );
        assert_eq!(
            note(cx, &h, "export-mp4-note").as_deref(),
            expected,
            "{name}"
        );
        assert_eq!(note(cx, &h, "export-reencode-note"), None, "{name}");
    }
}

#[gpui_kit::test]
async fn image_subtitles_into_mp4_show_a_note(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    for (name, codec, format, shown) in [
        ("a.mp4", "hdmv_pgs_subtitle", OutputFormat::Source, true),
        ("b.mkv", "hdmv_pgs_subtitle", OutputFormat::Mp4, true),
        ("c.mkv", "hdmv_pgs_subtitle", OutputFormat::Source, false),
        ("d.mkv", "dvd_subtitle", OutputFormat::Source, true),
        ("e.mp4", "mov_text", OutputFormat::Source, false),
        ("f.mkv", "hdmv_pgs_subtitle", OutputFormat::Wav, false),
    ] {
        show_source(cx, &h, name, Some(codec), format);
        assert_eq!(
            note(cx, &h, "export-subtitle-note").as_deref(),
            shown.then_some(SUBTITLE_NOTE),
            "{name}"
        );
    }
}
