use super::*;
use crate::ui::{settings::SettingsView, workspace::preview::PreviewView};
use gpui_kit::{test::TestWindowExt, WindowOptions};
use vaio_core::{
    domain::{
        media::{MediaInfo, VideoStream},
        time::TimeMs,
    },
    i18n::Language,
    settings::Settings,
    update::UpdateState::Idle,
};
use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};

struct PanelWrapper(Entity<ExportPanel>);
impl Render for PanelWrapper {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().v_flex().child(self.0.clone())
    }
}

struct Harness {
    dir: PathBuf,
    #[cfg(unix)]
    rt: tokio::runtime::Runtime,
    handle: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    #[cfg(unix)]
    settings: Entity<SettingsView>,
    panel: Entity<ExportPanel>,
}
impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn open_harness(cx: &mut gpui_kit::TestAppContext) -> Harness {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    cx.update(gpui_kit::init);
    let dir = std::env::temp_dir().join(format!(
        "vaio-keyframes-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let store = SettingsStore::new(dir.join("settings"));
    store
        .save(&Settings {
            language: Some(Language::English),
            ..Default::default()
        })
        .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let (handle, state, settings, panel) = cx.update(|cx| {
        let state = cx.new(|_| AppState::new(rt.handle().clone(), None, rx));
        let settings = cx.new(|cx| SettingsView::new(store, Development, Idle, |_, _, _| {}, cx));
        let mut slot = None;
        let (handle, _) = gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            let pv =
                cx.new(|cx| PreviewView::new(rt.handle().clone(), false, settings.clone(), w, cx));
            let ed = cx.new(|cx| SegmentEditor::new(state.clone(), settings.clone(), pv, w, cx));
            let panel = cx.new(|cx| ExportPanel::new(state.clone(), settings.clone(), ed, w, cx));
            slot = Some(panel.clone());
            cx.new(|_| PanelWrapper(panel))
        })
        .unwrap();
        (handle, state, settings, slot.unwrap())
    });
    #[cfg(not(unix))]
    let _ = settings;
    Harness {
        dir,
        #[cfg(unix)]
        rt,
        handle,
        state,
        #[cfg(unix)]
        settings,
        panel,
    }
}

fn info() -> MediaInfo {
    MediaInfo {
        duration: TimeMs(45_000),
        container: "mov,mp4,m4a,3gp,3g2,mj2".to_string(),
        file_size: None,
        bit_rate: None,
        video: Some(VideoStream {
            codec: "h264".to_string(),
            width: 320,
            height: 240,
            frame_rate: None,
        }),
        audio: vec![],
        subtitles: Vec::new(),
    }
}

#[gpui_kit::test]
async fn mp4_and_mov_separate_show_keyframe_error_while_merged_and_mkv_hide_it(
    cx: &mut gpui_kit::TestAppContext,
) {
    let h = open_harness(cx);
    for (name, mode, expect_error) in [
        ("sep.mp4", ExportMode::Separate, true),
        ("sep.mov", ExportMode::Separate, true),
        ("sep_upper.MOV", ExportMode::Separate, true),
        ("merged.mp4", ExportMode::Merged, false),
        ("sep.mkv", ExportMode::Separate, false),
    ] {
        let path = h.dir.join(name);
        cx.update_window(h.handle, |_, w, cx| {
            h.state.update(cx, |state, cx| {
                state.add_source(path.clone(), info(), cx);
                state.edit_draft(&path, cx, |draft| {
                    draft.cut = CutMode::Fast;
                    draft.mode = mode;
                    draft.folder = h.dir.to_string_lossy().into_owned();
                });
            });
            h.panel.update(cx, |panel, cx| {
                panel
                    .keys
                    .insert(path.clone(), Err(VerifyFailure::KeyframeUnavailable));
                panel.follow_source(w, cx);
            });
            w.render_frame(cx);
            assert_eq!(
                w.try_find("export-keyframe-error").is_some(),
                expect_error,
                "case {name} {mode:?}"
            );
        })
        .unwrap();
    }
}

#[cfg(unix)]
#[gpui_kit::test]
async fn changing_ffprobe_path_drops_cached_errors_and_probes_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt;
    use vaio_core::i18n::{tr, Text};
    cx.executor().allow_parking();
    let h = open_harness(cx);
    let (bad_dir, good_dir) = (h.dir.join("bad-tools"), h.dir.join("good-tools"));
    std::fs::create_dir_all(&bad_dir).unwrap();
    std::fs::create_dir_all(&good_dir).unwrap();
    let (bad_probe, good_probe) = (bad_dir.join("ffprobe"), good_dir.join("ffprobe"));
    std::fs::write(&bad_probe, "#!/bin/sh\nexit 1\n").unwrap();
    let good_script = "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*) printf 'key_frame=1|best_effort_timestamp_time=0.000000\\n' ;;\n  *) printf '{\"format\":{\"duration\":\"45.0\",\"start_time\":\"0.0\"},\"streams\":[{\"codec_type\":\"video\",\"codec_name\":\"h264\",\"width\":320,\"height\":240,\"r_frame_rate\":\"30/1\"}]}' ;;\nesac\n";
    std::fs::write(&good_probe, good_script).unwrap();
    std::fs::set_permissions(&bad_probe, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(&good_probe, std::fs::Permissions::from_mode(0o755)).unwrap();

    let (source, other) = (h.dir.join("clip.mp4"), h.dir.join("other.mp4"));
    std::fs::write(&source, b"v").unwrap();
    let ok_keys = SourceKeys {
        keys: vec![Duration::ZERO],
        start_time: Duration::ZERO,
        frame: Duration::from_millis(33),
    };
    cx.update_window(h.handle, |_, w, cx| {
        h.state.update(cx, |state, cx| {
            state.set_tools(vaio_media::ffmpeg::FfmpegPaths {
                ffmpeg: PathBuf::new(),
                ffprobe: bad_probe.clone(),
            });
            state.add_source(source.clone(), info(), cx);
        });
        h.panel.update(cx, |panel, cx| {
            panel.keys.insert(other.clone(), Ok(ok_keys));
            panel.follow_source(w, cx);
        });
    })
    .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        cx.run_until_parked();
        let shown = cx
            .update_window(h.handle, |_, w, cx| {
                w.render_frame(cx);
                w.try_find("export-keyframe-error")
                    .map(|e| e.label().map(str::to_owned))
            })
            .unwrap();
        if let Some(label) = shown {
            assert_eq!(
                label.as_deref(),
                Some(tr(
                    Language::English,
                    Text::ExportFailureKeyframeUnavailable
                ))
            );
            break;
        }
        assert!(std::time::Instant::now() < deadline, "probe error missing");
        h.rt.spawn(async { tokio::time::sleep(Duration::from_millis(10)).await })
            .await
            .unwrap();
    }

    // Select a working FFmpeg folder (matches missing_tools.rs: set_tools + set_tool_dir).
    cx.update_window(h.handle, |_, _, cx| {
        h.state.read(cx).set_tools(vaio_media::ffmpeg::FfmpegPaths {
            ffmpeg: good_dir.join("ffmpeg"),
            ffprobe: good_probe.clone(),
        });
        h.settings
            .update(cx, |view, cx| view.set_tool_dir(good_dir.clone(), cx));
    })
    .unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        cx.run_until_parked();
        let (cleared, cached_ok) = cx
            .update_window(h.handle, |_, w, cx| {
                w.render_frame(cx);
                let panel = h.panel.read(cx);
                let err_gone = w.try_find("export-keyframe-error").is_none();
                let src_ok = matches!(panel.keys.get(&source), Some(Ok(_)));
                let other_ok = matches!(panel.keys.get(&other), Some(Ok(_)));
                (err_gone && src_ok, other_ok)
            })
            .unwrap();
        assert!(cached_ok, "unrelated Ok cache entry should be preserved");
        if cleared {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "error did not clear");
        h.rt.spawn(async { tokio::time::sleep(Duration::from_millis(10)).await })
            .await
            .unwrap();
    }
}
