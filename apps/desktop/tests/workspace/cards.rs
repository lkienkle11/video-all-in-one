//! The top bar, the video cards and the narrow strip.
use super::*;
use gpui_kit::{AnyWindowHandle, SharedString, Window};
use std::path::Path;
use vaio_core::domain::{
    media::MediaInfo,
    time::{TimeMs, TimeUnit},
};

struct Ui {
    window: AnyWindowHandle,
    view: Entity<WorkspaceView>,
    state: Entity<AppState>,
}

fn open_at(cx: &mut TestAppContext, width: f32, height: f32) -> Ui {
    cx.executor().allow_parking();
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let (window, view, state, _) =
        open_with_state(cx, Language::English, Some(tools), width, height);
    Ui {
        window,
        view,
        state,
    }
}

fn info(seconds: u64) -> MediaInfo {
    MediaInfo {
        duration: TimeMs(seconds * 1_000),
        container: "mov,mp4,m4a,3gp,3g2,mj2".to_owned(),
        file_size: None,
        bit_rate: None,
        video: None,
        audio: Vec::new(),
        subtitles: Vec::new(),
    }
}

/// Lists a source without reading any file: it has no video stream, so no frame exists for it.
fn list(cx: &mut TestAppContext, ui: &Ui, path: &Path) {
    cx.update(|cx| {
        ui.state.update(cx, |state, cx| {
            state.add_source(path.to_owned(), info(8), cx)
        })
    });
    cx.run_until_parked();
}

async fn add_video(cx: &mut TestAppContext, ui: &Ui, name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let path = directory(&format!(
        "cards-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ))
    .join(name);
    let fixture = path.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .args(["testsrc2=size=64x48:rate=10", "-t", "8", "-c:v", "libx264"])
                .arg(fixture)
                .status()
                .unwrap()
                .success());
        })
        .await
        .unwrap();
    cx.update_window(ui.window, |_, window, cx| {
        ui.view.update(cx, |view, cx| {
            view.add_source_path(path.clone(), window, cx)
        })
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
    path
}

fn id(prefix: &str, path: &Path) -> SharedString {
    format!("{prefix}:{}", path.display()).into()
}

fn frame<R>(
    cx: &mut TestAppContext,
    ui: &Ui,
    run: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R,
) -> R {
    let result = cx
        .update_window(ui.window, |_, window, cx| {
            window.render_frame(cx);
            run(window, cx)
        })
        .unwrap();
    cx.run_until_parked();
    result
}

/// Renders until `element` is there and no extraction is left.
fn wait_for_frame(cx: &mut TestAppContext, ui: &Ui, element: SharedString) {
    let thumbnails = cx.update(|cx| ui.view.read(cx).thumbnails().clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let shown = frame(cx, ui, |window, _| {
            window.try_find(element.clone()).is_some()
        });
        if shown && thumbnails.read_with(cx, |t, _| t.pending()) == 0 {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{element} was not shown"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn layout_uses_a_strip_below_1100px() {
    use vaio_desktop::ui::workspace::layout::layout_for;

    assert!(layout_for(60.0, 40.0).source_strip);
    assert!(layout_for(68.7, 40.0).source_strip);
    assert!(!layout_for(68.75, 40.0).source_strip);
    assert!(!layout_for(70.0, 40.0).source_strip);
}

#[gpui_kit::test]
fn top_bar_shows_the_app_name(cx: &mut TestAppContext) {
    let ui = open_at(cx, 960., 600.);
    frame(cx, &ui, |window, _| {
        let name = window.find("workspace-app-name");
        assert_eq!(name.label(), Some("Video All-in-One"));
        assert!(name.visible());
        let bar = window.find("workspace-toolbar").bounds();
        assert!(bar.contains(&name.bounds().center()));
        assert!(name.bounds().right() <= window.find("workspace-add").bounds().left());
    });
}

#[gpui_kit::test]
async fn card_shows_name_duration_cuts_and_remove_at_960x600(cx: &mut TestAppContext) {
    let ui = open_at(cx, 960., 600.);
    let path = add_video(cx, &ui, "a rather long holiday video name.mp4").await;
    let check = |cx: &mut TestAppContext, cuts: &str| {
        frame(cx, &ui, |window, _| {
            let strip = window.find("workspace-sources").bounds();
            // Below 1100 px the list is a strip across the top, not a column.
            assert!(strip.size.width > px(900.), "{strip:?}");
            assert!(strip.bottom() <= window.find("workspace-preview").bounds().top());
            for (prefix, label) in [
                ("source-name", "a rather long holiday video name.mp4"),
                ("source-duration", "00:00:08"),
                ("source-cuts", cuts),
            ] {
                let element = window.find(id(prefix, &path));
                assert_eq!(element.label(), Some(label), "{prefix}");
                assert!(element.visible(), "{prefix}");
                assert!(strip.contains(&element.bounds().center()), "{prefix}");
            }
            let remove = window.find(id("source-remove", &path));
            assert!(remove.visible());
            assert!(strip.contains(&remove.bounds().center()));
        });
    };
    check(cx, "No cuts yet");
    for (count, start, label) in [(1, 1_000, "1 cut"), (2, 4_000, "2 cuts")] {
        cx.update(|cx| {
            ui.state.update(cx, |state, cx| {
                state.edit_draft(&path, cx, |draft| {
                    draft
                        .times
                        .create_drag(
                            TimeMs(start),
                            TimeMs(start + 1_000),
                            TimeMs(8_000),
                            TimeUnit::Milliseconds,
                        )
                        .unwrap();
                    assert_eq!(draft.times.list().segments().len(), count);
                })
            })
        });
        cx.run_until_parked();
        check(cx, label);
    }
}

#[gpui_kit::test]
fn strip_scrolls_sideways_with_ten_videos(cx: &mut TestAppContext) {
    let ui = open_at(cx, 960., 600.);
    let paths: Vec<PathBuf> = (0..10)
        .map(|i| PathBuf::from(format!("/videos/clip-{i}.mp4")))
        .collect();
    for path in &paths {
        list(cx, &ui, path);
    }
    let (first, last) = (id("source", &paths[0]), id("source", &paths[9]));
    frame(cx, &ui, |window, cx| {
        let strip = window.find("workspace-sources").bounds();
        let a = window.find(first.clone()).bounds();
        let b = window.find(id("source", &paths[1])).bounds();
        assert_eq!(a.top(), b.top(), "cards must sit in one row");
        assert!(a.right() <= b.left());
        assert!(window.find(last.clone()).bounds().left() >= strip.right());
        window.scroll(
            "source-rows",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(-10_000.), px(0.))),
            cx,
        );
    });
    frame(cx, &ui, |window, _| {
        let strip = window.find("workspace-sources").bounds();
        let end = window.find(last.clone());
        assert!(end.visible());
        assert!(strip.contains(&end.bounds().center()));
        assert!(window.find(first.clone()).bounds().right() <= strip.left());
    });
}

#[gpui_kit::test]
async fn card_and_remove_dialog_show_a_real_frame(cx: &mut TestAppContext) {
    let ui = open_at(cx, 1200., 800.);
    let path = add_video(cx, &ui, "framed.mp4").await;
    wait_for_frame(cx, &ui, id("source-frame", &path));
    frame(cx, &ui, |window, cx| {
        assert!(window.find(id("source-frame", &path)).visible());
        assert!(window.try_find(id("source-placeholder", &path)).is_none());
        window.click(id("source-remove", &path), cx);
    });
    wait_for_frame(cx, &ui, "remove-frame".into());
    frame(cx, &ui, |window, _| {
        assert!(window.find("remove-frame").visible());
        assert!(window.try_find("remove-placeholder").is_none());
    });
}

#[gpui_kit::test]
fn audio_only_source_keeps_the_placeholder(cx: &mut TestAppContext) {
    let ui = open_at(cx, 1200., 800.);
    let path = PathBuf::from("/videos/sound-only.mp4");
    list(cx, &ui, &path);
    frame(cx, &ui, |window, cx| {
        assert!(window.find(id("source-placeholder", &path)).visible());
        assert!(window.try_find(id("source-frame", &path)).is_none());
        window.click(id("source-remove", &path), cx);
    });
    frame(cx, &ui, |window, _| {
        assert!(window.find("remove-placeholder").visible());
        assert!(window.try_find("remove-frame").is_none());
    });
}

#[gpui_kit::test]
async fn removing_a_video_forgets_its_thumbnails(cx: &mut TestAppContext) {
    let ui = open_at(cx, 1200., 800.);
    let path = add_video(cx, &ui, "forgotten.mp4").await;
    wait_for_frame(cx, &ui, id("source-frame", &path));
    let thumbnails = cx.update(|cx| ui.view.read(cx).thumbnails().clone());
    // One update: no result can be delivered between the request and the removal.
    cx.update_window(ui.window, |_, window, cx| {
        thumbnails.update(cx, |thumbnails, cx| {
            assert!(thumbnails.request(&path, TimeMs(7_000), 999, cx).is_none());
            assert_eq!(thumbnails.pending(), 1);
        });
        window.render_frame(cx);
        window.click(id("source-remove", &path), cx);
        window.render_frame(cx);
        window.click("remove-confirm", cx);
        assert_eq!(thumbnails.read(cx).pending(), 0);
    })
    .unwrap();
}
