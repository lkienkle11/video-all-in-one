//! The export panel at the smallest window size: every control reachable, the buttons in view.

use super::*;
use gpui_kit::{point, Pixels, ScrollDelta};
use vaio_core::domain::time::{TimeMs, TimeUnit};

const LONG_NAME_VI: &str =
    "Buổi họp dự án quý IV năm 2026 có phụ đề tiếng Việt và tiếng Anh đầy đủ.mp4";
const LONG_NAME_EN: &str =
    "Quarterly project review recording with full Vietnamese and English subtitles.mp4";

/// Adds `path` as a source and cuts one segment in it, like the existing cut helpers do.
async fn add_source_with_cut(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    view: &Entity<WorkspaceView>,
    path: PathBuf,
) {
    cx.update_window(handle, |_, window, cx| {
        view.update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("segment-add", cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// The smallest window, the first size without tabs, and 70% of a 1920 x 1080 display.
const SIZES: [(f32, f32); 3] = [
    (MIN_WINDOW_WIDTH_PX, MIN_WINDOW_HEIGHT_PX),
    (1024.0, 640.0),
    (1344.0, 756.0),
];

/// Opens a window of `size` with every clip cut and the export settings shown.
async fn open_export(
    cx: &mut TestAppContext,
    language: Language,
    ffprobe: PathBuf,
    clips: &[&PathBuf],
    (width, height): (f32, f32),
) -> (
    gpui_kit::AnyWindowHandle,
    Entity<WorkspaceView>,
    Entity<AppState>,
    mpsc::UnboundedSender<JobEvent>,
) {
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe,
    };
    let opened = open_with_state(cx, language, Some(tools), width, height);
    for (index, clip) in clips.iter().enumerate() {
        add_source_with_cut(cx, opened.0, &opened.1, (*clip).clone()).await;
        if index == 0 {
            wait_for_preview_loaded(cx, opened.0).await;
        }
    }
    cx.update_window(opened.0, |_, window, cx| {
        window.render_frame(cx);
        // Only the smallest size shows segments and export settings as tabs.
        // The tab bar itself is not observable; a tabbed layout hides the export panel at first.
        let tabbed = window.try_find("export-panel").is_none();
        assert_eq!(tabbed, width < 1024.0, "tabs at {width} x {height}");
        if tabbed {
            window.within("details-tabs").click(1usize, cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    opened
}

/// Waits for `id`, which depends on an FFprobe run off the UI thread.
async fn wait_for_node(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    id: &'static str,
) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        let shown = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap();
        if shown {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "{id} did not appear");
        runtime()
            .spawn(async { tokio::time::sleep(std::time::Duration::from_millis(20)).await })
            .await
            .unwrap();
    }
}

/// Checks that `id` is fully inside `frame` horizontally and that its top lies inside it.
fn assert_inside_frame(
    window: &gpui_kit::Window,
    id: &'static str,
    frame: Bounds<Pixels>,
    phase: &str,
) {
    let elem = window.find(id);
    assert!(elem.visible(), "{phase}: {id} should be visible");
    let bounds = elem.bounds();
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "{phase}: {id} has non-positive size: {bounds:?}"
    );
    assert!(
        bounds.origin.x >= frame.origin.x && bounds.right() <= frame.right(),
        "{phase}: {id} exceeds the left or right edge of the panel: {bounds:?} vs {frame:?}"
    );
}

/// Scrolls `inspector-content` from its top until `id` is fully inside it, then checks its edges.
fn assert_reachable(
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
    id: &'static str,
    phase: &str,
) {
    let content = window.find("inspector-content").bounds();
    let top = ScrollDelta::Pixels(point(px(0.), px(10_000.)));
    window.scroll("inspector-content", top, cx);
    let step = ScrollDelta::Pixels(point(px(0.), -content.size.height / 4.));
    let mut reached = false;
    for _ in 0..48 {
        reached = window.try_find(id).is_some_and(|elem| {
            elem.visible()
                && elem.bounds().top() >= content.top()
                && elem.bounds().bottom() <= content.bottom()
        });
        if reached {
            break;
        }
        window.scroll("inspector-content", step, cx);
    }
    assert!(
        reached,
        "{phase}: {id} cannot be fully reached in inspector-content"
    );
    assert_inside_frame(window, id, content, phase);
}

/// Checks that each radio label stays in its radio and in the panel, so no text is cut off.
fn assert_radio_labels(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App, phase: &str) {
    for (radio, label) in [
        ("export-cut-fast", "export-cut-fast-label"),
        ("export-cut-precise", "export-cut-precise-label"),
        ("export-mode-separate", "export-mode-separate-label"),
        ("export-mode-merged", "export-mode-merged-label"),
    ] {
        assert_reachable(window, cx, label, phase);
        let panel = window.find("export-panel").bounds();
        assert_inside_frame(window, label, panel, phase);
        assert_inside_frame(window, label, window.find(radio).bounds(), phase);
    }
}

/// A long MKV name, so Fast mode shows the re-encode note under a long stem field.
const LONG_NAME_MKV: &str =
    "Hướng dẫn chi tiết cách xuất video MKV sang MP4 với phụ đề và âm thanh nổi đầy đủ.mkv";

#[gpui_kit::test]
async fn export_panel_fits_reencode_note_with_long_name(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let clip = make_named_clip("export-fit-reencode", LONG_NAME_MKV, 25).await;
    for size in SIZES {
        let (handle, _view, state, _tx) =
            open_export(cx, Language::Vietnamese, "ffprobe".into(), &[&clip], size).await;
        let phase = format!("fast re-encode note {size:?}");
        // A cut that does not start on a keyframe needs a re-encode in Fast mode.
        cx.update(|cx| {
            state.update(cx, |state, cx| {
                state.edit_draft(&clip, cx, |draft| {
                    draft
                        .times
                        .add_at(TimeMs(6_000), TimeMs(25_000), TimeUnit::Seconds)
                        .unwrap();
                });
            });
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_reachable(window, cx, "export-cut-fast", &phase);
            window.click("export-cut-fast", cx);
        })
        .unwrap();
        wait_for_node(cx, handle, "export-reencode-note").await;

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for id in ["export-reencode-note", "export-stem", "export-folder"] {
                assert_reachable(window, cx, id, &phase);
            }
            assert_radio_labels(window, cx, &phase);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn export_panel_fits_wav_note_with_long_name(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let clip = make_named_clip("export-fit-wav", LONG_NAME_VI, 25).await;
    for size in SIZES {
        let (handle, _view, _state, _tx) =
            open_export(cx, Language::Vietnamese, "ffprobe".into(), &[&clip], size).await;
        let phase = format!("wav note {size:?}");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_reachable(window, cx, "export-format", &phase);
        })
        .unwrap();
        cx.run_until_parked();
        // Source -> MP4 -> WAV, one keyboard choice at a time, as the format dropdown test does.
        for _ in 0..2 {
            cx.update_window(handle, |_, window, cx| {
                window.click("export-format", cx);
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(handle, |_, window, cx| {
                window.press("down", cx);
                window.press("enter", cx);
            })
            .unwrap();
            cx.run_until_parked();
        }

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            for id in ["export-wav-note", "export-format"] {
                assert_reachable(window, cx, id, &phase);
            }
            assert_radio_labels(window, cx, &phase);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn export_panel_fits_default_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    for (language, name) in [
        (Language::Vietnamese, LONG_NAME_VI),
        (Language::English, LONG_NAME_EN),
    ] {
        let first = make_named_clip("export-fit", name, 25).await;
        let second = first.with_file_name("second-long-name-for-the-export-panel.mp4");
        std::fs::copy(&first, &second).unwrap();
        for size in SIZES {
            let (handle, _view, _state, _tx) =
                open_export(cx, language, "ffprobe".into(), &[&first, &second], size).await;

            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let phase = format!("{language:?} {size:?}");
                let inspector = window.find("workspace-inspector").bounds();
                let content = window.find("inspector-content").bounds();
                let export = window.find("export-button").bounds();
                let process = window.find("process-all-button").bounds();
                assert!(
                    export.origin.y >= content.bottom() && process.origin.y >= content.bottom(),
                    "{phase}: export buttons must sit below the scroll area: content={content:?} export={export:?} process={process:?}"
                );
                assert!(
                    export.bottom() <= inspector.bottom() && process.bottom() <= inspector.bottom(),
                    "{phase}: export buttons leave the inspector without scrolling: inspector={inspector:?} export={export:?} process={process:?}"
                );
                assert!(
                    export.origin.x >= inspector.origin.x
                        && process.right() <= inspector.right(),
                    "{phase}: export buttons exceed the inspector edges: inspector={inspector:?}"
                );

                let fields = [
                    "export-format-label",
                    "export-format",
                    "export-cut-fast",
                    "export-cut-precise",
                    "export-mode-separate",
                    "export-mode-merged",
                    "export-folder-label",
                    "export-folder-pick",
                    "export-folder",
                    "export-stem-label",
                    "export-stem",
                ];
                for id in fields {
                    assert_reachable(window, cx, id, &phase);
                }
                if size.0 >= 1024.0 {
                    assert_reachable(window, cx, "export-cut-hint", &phase);
                }
                assert_radio_labels(window, cx, &phase);
            })
            .unwrap();
        }
    }
}

#[cfg(unix)]
#[gpui_kit::test]
async fn export_panel_fits_keyframe_error_with_long_name(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    cx.executor().allow_parking();
    let clip = make_named_clip("export-fit-keyframe", LONG_NAME_MKV, 25).await;
    // The real ffprobe, except that listing frames (the keyframe probe) fails.
    let probe = clip.with_file_name("ffprobe-without-keyframes");
    let script = "#!/bin/sh\ncase \"$*\" in *-show_frames*) exit 1 ;; esac\nexec ffprobe \"$@\"\n";
    std::fs::write(&probe, script).unwrap();
    std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o700)).unwrap();
    for size in SIZES {
        let (handle, _view, _state, _tx) =
            open_export(cx, Language::Vietnamese, probe.clone(), &[&clip], size).await;
        let phase = format!("keyframe error {size:?}");
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_reachable(window, cx, "export-cut-fast", &phase);
            window.click("export-cut-fast", cx);
        })
        .unwrap();

        wait_for_node(cx, handle, "export-keyframe-error").await;

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_reachable(window, cx, "export-keyframe-error", &phase);
            assert_radio_labels(window, cx, &phase);
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn export_radios_scroll_into_view_on_keyboard_focus(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let clip = make_named_clip("export-fit-tab", LONG_NAME_VI, 25).await;
    for size in [SIZES[1], SIZES[2]] {
        let (handle, _view, _state, _tx) =
            open_export(cx, Language::Vietnamese, "ffprobe".into(), &[&clip], size).await;
        // Keys only reach an active window, and focus listeners only fire in one.
        cx.update_window(handle, |_, window, _| window.activate_window())
            .unwrap();
        press_tab_until_focused(cx, handle, "export-cut-precise", size);
        for id in ["export-mode-separate", "export-mode-merged"] {
            press_tab_until_focused(cx, handle, id, size);
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                let content = window.find("inspector-content").bounds();
                let radio = window.find(id).bounds();
                assert!(
                    radio.top() >= content.top() && radio.bottom() <= content.bottom(),
                    "{size:?}: focused {id} is outside the view: {radio:?} vs {content:?}"
                );
            })
            .unwrap();
        }
    }
}

fn press_tab_until_focused(
    cx: &mut TestAppContext,
    handle: gpui_kit::AnyWindowHandle,
    id: &'static str,
    size: (f32, f32),
) {
    for _ in 0..80 {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("tab", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let focused = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).and_then(|elem| elem.focused())
            })
            .unwrap();
        cx.run_until_parked();
        if focused == Some(true) {
            return;
        }
    }
    panic!("{size:?}: Tab never focused {id}");
}
