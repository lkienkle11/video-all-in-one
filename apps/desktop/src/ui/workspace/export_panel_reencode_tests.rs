#[path = "details/export_panel_reimport_tests.rs"]
mod reimport;

use super::*;
use crate::ui::{settings::SettingsView, workspace::preview::PreviewView};
use gpui_kit::{test::TestWindowExt, WindowOptions};
use std::time::Duration;
use vaio_core::{
    domain::{
        media::{MediaInfo, VideoStream},
        time::{TimeMs, TimeUnit},
    },
    draft::list::SegmentId,
    i18n::{tr, Language, Text},
    settings::Settings,
    update::UpdateState::Idle,
};
use vaio_media::verification::{SourceKeys, VerifyFailure};
use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};

struct PanelWrapper {
    panel: Entity<ExportPanel>,
}
impl Render for PanelWrapper {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .v_flex()
            .child(self.panel.clone())
            .child(ExportPanel::actions(self.panel.clone()))
    }
}

struct ReencodeHarness {
    dir: PathBuf,
    _rt: tokio::runtime::Runtime,
    handle: gpui_kit::AnyWindowHandle,
    state: Entity<AppState>,
    panel: Entity<ExportPanel>,
}
impl Drop for ReencodeHarness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn open_panel(cx: &mut gpui_kit::TestAppContext) -> ReencodeHarness {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    cx.update(gpui_kit::init);
    let dir = std::env::temp_dir().join(format!(
        "vaio-reencode-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let settings_store = SettingsStore::new(dir.join("settings"));
    settings_store
        .save(&Settings {
            language: Some(Language::Vietnamese),
            ..Default::default()
        })
        .unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let (handle, state, panel) = cx.update(|cx| {
        let state = cx.new(|_| AppState::new(rt.handle().clone(), None, rx));
        let set =
            cx.new(|cx| SettingsView::new(settings_store, Development, Idle, |_, _, _| {}, cx));
        let mut panel_slot = None;
        let (handle, _) = gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            let pv = cx.new(|cx| PreviewView::new(rt.handle().clone(), false, set.clone(), w, cx));
            let ed = cx.new(|cx| SegmentEditor::new(state.clone(), set.clone(), pv, w, cx));
            let panel = cx.new(|cx| ExportPanel::new(state.clone(), set, ed, w, cx));
            panel_slot = Some(panel.clone());
            cx.new(|_| PanelWrapper { panel })
        })
        .unwrap();
        (handle, state, panel_slot.unwrap())
    });
    ReencodeHarness {
        dir,
        _rt: rt,
        handle,
        state,
        panel,
    }
}

fn sample_info() -> MediaInfo {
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
    }
}

fn sample_keys() -> SourceKeys {
    SourceKeys {
        keys: vec![
            Duration::ZERO,
            Duration::from_millis(5_005),
            Duration::from_millis(30_000),
        ],
        start_time: Duration::ZERO,
        frame: Duration::from_millis(33),
    }
}

fn configure_source(
    cx: &mut gpui_kit::TestAppContext,
    h: &ReencodeHarness,
    name: &str,
    cut: CutMode,
    mode: ExportMode,
    ranges: &[(u64, u64)],
    key_result: Result<SourceKeys, VerifyFailure>,
) -> (PathBuf, Vec<SegmentId>) {
    let path = h.dir.join(name);
    let info = sample_info();
    let duration = info.duration;
    let mut ids = Vec::new();
    cx.update_window(h.handle, |_, w, cx| {
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info, cx);
            state.edit_draft(&path, cx, |draft| {
                draft.cut = cut;
                draft.mode = mode;
                draft.folder = h.dir.to_string_lossy().into_owned();
                for &(start, end) in ranges {
                    let id = draft
                        .times
                        .create_drag(TimeMs(start), TimeMs(end), duration, TimeUnit::Milliseconds)
                        .unwrap();
                    ids.push(id);
                }
            });
        });
        h.panel.update(cx, |panel, cx| {
            panel.keys.insert(path.clone(), key_result);
            panel.follow_source(w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    (path, ids)
}

#[gpui_kit::test]
async fn probe_error_keeps_export_enabled(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    configure_source(
        cx,
        &h,
        "clip.mp4",
        CutMode::Fast,
        ExportMode::Separate,
        &[(6_000, 21_000)],
        Err(VerifyFailure::KeyframeUnavailable),
    );
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        assert_ne!(w.find("export-button").disabled(), Some(true));
        assert_eq!(
            w.find("export-keyframe-error").label(),
            Some(tr(
                Language::Vietnamese,
                Text::ExportFailureKeyframeUnavailable
            ))
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn editing_a_cut_updates_the_preview(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    let (path, ids) = configure_source(
        cx,
        &h,
        "clip.mp4",
        CutMode::Fast,
        ExportMode::Merged,
        &[(5_005, 15_000)],
        Ok(sample_keys()),
    );
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("export-reencode-note").is_none());
    })
    .unwrap();

    cx.update_window(h.handle, |_, _, cx| {
        h.state.update(cx, |state, cx| {
            state.edit_draft(&path, cx, |draft| {
                draft
                    .times
                    .set_range(ids[0], TimeMs(6_000), TimeMs(15_000), TimeMs(45_000))
                    .unwrap();
            });
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("export-reencode-note").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn precise_shows_no_keyframe_messages(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    let (path, _) = configure_source(
        cx,
        &h,
        "clip.mkv",
        CutMode::Precise,
        ExportMode::Separate,
        &[(6_000, 21_000)],
        Err(VerifyFailure::KeyframeUnavailable),
    );
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.try_find("export-keyframe-error").is_none());
        assert_eq!(w.find("export-stem-extension").label(), Some(".mp4"));
    })
    .unwrap();

    cx.update_window(h.handle, |_, w, cx| {
        h.panel.update(cx, |panel, cx| {
            panel.keys.insert(path.clone(), Ok(sample_keys()));
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("export-reencode-note").is_none());
        assert_eq!(w.find("export-stem-extension").label(), Some(".mp4"));

        h.panel.update(cx, |panel, cx| {
            panel.cut = CutMode::Fast;
            panel.save_options(cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("export-reencode-note").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn reencode_shows_mp4_name_and_note(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    let cases = [
        (
            "mp4_merged_reencodes.mp4",
            ExportMode::Merged,
            vec![(0, 4_000), (6_000, 21_000)],
            ".mp4",
            true,
        ),
        (
            "mkv_sep_reencodes.mkv",
            ExportMode::Separate,
            vec![(6_000, 21_000)],
            ".mp4",
            true,
        ),
        (
            "mp4_merged_on_keys.mp4",
            ExportMode::Merged,
            vec![(0, 4_000), (5_005, 21_000)],
            ".mp4",
            false,
        ),
        (
            "mp4_sep_off_key.mp4",
            ExportMode::Separate,
            vec![(6_000, 21_000)],
            ".mp4",
            false,
        ),
        (
            "mkv_sep_on_key.mkv",
            ExportMode::Separate,
            vec![(0, 4_000)],
            ".mkv",
            false,
        ),
        (
            "clip.mkv",
            ExportMode::Merged,
            vec![(0, 4_000)],
            ".mp4",
            true,
        ),
    ];

    for (name, mode, ranges, expected_ext, expect_note) in cases {
        configure_source(
            cx,
            &h,
            name,
            CutMode::Fast,
            mode,
            &ranges,
            Ok(sample_keys()),
        );
        cx.update_window(h.handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                w.find("export-stem-extension").label(),
                Some(expected_ext),
                "case {name}"
            );
            if expect_note {
                assert_eq!(
                    w.find("export-reencode-note").label(),
                    Some("Đã mã hoá lại thành MP4 để đúng thời lượng."),
                    "case {name}"
                );
            } else {
                assert!(
                    w.try_find("export-reencode-note").is_none(),
                    "case {name} should have no note"
                );
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn touching_ranges_merge_before_predicting_reencode(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    configure_source(
        cx,
        &h,
        "touching.mkv",
        CutMode::Fast,
        ExportMode::Separate,
        &[(0, 6_000), (6_000, 12_000)],
        Ok(sample_keys()),
    );
    cx.update_window(h.handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("export-stem-extension").label(), Some(".mkv"));
        assert!(w.try_find("export-reencode-note").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn wav_preview_has_no_reencode_note(cx: &mut gpui_kit::TestAppContext) {
    let h = open_panel(cx);
    for (name, keys) in [
        ("wav_ok.mkv", Ok(sample_keys())),
        ("wav_err.mkv", Err(VerifyFailure::KeyframeUnavailable)),
    ] {
        let path = h.dir.join(name);
        let info = sample_info();
        let dur = info.duration;
        cx.update_window(h.handle, |_, w, cx| {
            h.state.update(cx, |state, cx| {
                state.add_source(path.clone(), info, cx);
                state.edit_draft(&path, cx, |d| {
                    d.cut = CutMode::Fast;
                    d.mode = ExportMode::Separate;
                    d.format = OutputFormat::Wav;
                    d.folder = h.dir.to_string_lossy().into_owned();
                    let _ = d.times.create_drag(
                        TimeMs(6_000),
                        TimeMs(21_000),
                        dur,
                        TimeUnit::Milliseconds,
                    );
                });
            });
            h.panel.update(cx, |panel, cx| {
                panel.keys.insert(path.clone(), keys);
                panel.follow_source(w, cx);
            });
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(h.handle, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("export-stem-extension").label(), Some(".wav"));
            assert!(w.try_find("export-reencode-note").is_none());
            assert!(w.try_find("export-keyframe-error").is_none());
        })
        .unwrap();
    }
}
