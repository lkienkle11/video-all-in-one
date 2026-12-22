//! Removing a video from the list.
use super::*;
use gpui_kit::{AnyWindowHandle, SharedString, Window};
use std::path::Path;
use vaio_core::domain::time::{TimeMs, TimeUnit};

struct Ui {
    window: AnyWindowHandle,
    view: Entity<WorkspaceView>,
    state: Entity<AppState>,
    paths: Vec<PathBuf>,
}

/// Opens the workspace and adds one 8 second video per name; the last one ends up selected.
async fn open_with_videos(cx: &mut TestAppContext, language: Language, names: &[&str]) -> Ui {
    cx.executor().allow_parking();
    let tools = FfmpegPaths {
        ffmpeg: "ffmpeg".into(),
        ffprobe: "ffprobe".into(),
    };
    let (window, view, state, _) = open_with_state(cx, language, Some(tools), 1200., 800.);
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = directory(&format!(
        "remove-{}",
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let paths: Vec<PathBuf> = names.iter().map(|name| dir.join(name)).collect();
    let fixtures = paths.clone();
    runtime()
        .spawn_blocking(move || {
            assert!(std::process::Command::new("ffmpeg")
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .args(["testsrc2=size=64x48:rate=10", "-t", "8", "-c:v", "libx264"])
                .arg(&fixtures[0])
                .status()
                .unwrap()
                .success());
            for copy in &fixtures[1..] {
                std::fs::copy(&fixtures[0], copy).unwrap();
            }
        })
        .await
        .unwrap();
    let ui = Ui {
        window,
        view,
        state,
        paths,
    };
    for path in ui.paths.clone() {
        add(cx, &ui, path).await;
    }
    ui
}

async fn add(cx: &mut TestAppContext, ui: &Ui, path: PathBuf) {
    cx.update_window(ui.window, |_, window, cx| {
        ui.view
            .update(cx, |view, cx| view.add_source_path(path, window, cx))
    })
    .unwrap()
    .await
    .unwrap();
    cx.run_until_parked();
}

fn card(path: &Path) -> SharedString {
    format!("source:{}", path.display()).into()
}

fn cross(path: &Path) -> SharedString {
    format!("source-remove:{}", path.display()).into()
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

fn click(cx: &mut TestAppContext, ui: &Ui, id: impl Into<SharedString>) {
    let id = id.into();
    frame(cx, ui, |window, cx| window.click(id, cx));
}

fn shown(window: &Window, text: &str) -> bool {
    window
        .elements()
        .iter()
        .any(|element| element.label() == Some(text))
}

fn listed(cx: &mut TestAppContext, ui: &Ui) -> Vec<PathBuf> {
    cx.update(|cx| {
        ui.state
            .read(cx)
            .sources()
            .iter()
            .map(|source| source.path().to_owned())
            .collect()
    })
}

fn selected(cx: &mut TestAppContext, ui: &Ui) -> Option<PathBuf> {
    cx.update(|cx| ui.state.read(cx).selected().map(|s| s.path().to_owned()))
}

fn add_cut(cx: &mut TestAppContext, ui: &Ui, path: &Path, start_ms: u64, end_ms: u64) {
    cx.update(|cx| {
        ui.state.update(cx, |state, cx| {
            state.edit_draft(path, cx, |draft| {
                draft
                    .times
                    .create_drag(
                        TimeMs(start_ms),
                        TimeMs(end_ms),
                        TimeMs(8_000),
                        TimeUnit::Milliseconds,
                    )
                    .unwrap();
            })
        })
    });
    cx.run_until_parked();
}

fn wait_until_playable(cx: &mut TestAppContext, ui: &Ui) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !frame(cx, ui, |window, _| {
        window.find("preview-play").disabled() != Some(true)
            && window.try_find("preview-status").is_none()
    }) {
        assert!(std::time::Instant::now() < deadline, "preview did not load");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[gpui_kit::test]
async fn remove_drops_source_and_draft_and_selects_next(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4", "c.mp4", "d.mp4"]).await;
    let [a, b, c, d] = [0, 1, 2, 3].map(|i| ui.paths[i].clone());
    add_cut(cx, &ui, &b, 1_000, 2_000);
    click(cx, &ui, card(&b));
    frame(cx, &ui, |window, _| {
        assert_eq!(
            window.find(cross(&b)).label(),
            Some("Remove b.mp4 from the list…")
        );
    });

    // The selected video: the one after it is selected and focused.
    click(cx, &ui, cross(&b));
    click(cx, &ui, "remove-confirm");
    assert_eq!(listed(cx, &ui), [a.clone(), c.clone(), d.clone()]);
    assert_eq!(selected(cx, &ui), Some(c.clone()));
    cx.update(|cx| assert!(ui.state.read(cx).draft(&b).is_none()));
    frame(cx, &ui, |window, _| {
        assert!(window.try_find("remove-confirm").is_none());
        assert!(window.try_find(card(&b)).is_none());
        assert_eq!(window.find(card(&c)).focused(), Some(true));
        assert!(shown(window, "Removed “b.mp4” from the list."));
    });
    assert!(b.exists(), "the file on disk must be kept");

    // Not the selected video: the selection stays.
    click(cx, &ui, cross(&a));
    click(cx, &ui, "remove-confirm");
    assert_eq!(selected(cx, &ui), Some(c.clone()));

    // The selected video is the last one in the list: the previous one is selected.
    click(cx, &ui, card(&d));
    click(cx, &ui, cross(&d));
    click(cx, &ui, "remove-confirm");
    assert_eq!(listed(cx, &ui), std::slice::from_ref(&c));
    assert_eq!(selected(cx, &ui), Some(c));
}

#[gpui_kit::test]
async fn removing_the_last_shows_the_empty_state(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["only.mp4"]).await;
    let only = ui.paths[0].clone();
    click(cx, &ui, cross(&only));
    click(cx, &ui, "remove-confirm");
    assert!(listed(cx, &ui).is_empty());
    assert_eq!(selected(cx, &ui), None);
    frame(cx, &ui, |window, _| {
        assert!(window.try_find(card(&only)).is_none());
        assert!(window.find("sources-empty").visible());
        assert!(window.find("preview-empty").visible());
        assert!(window.try_find("preview-play").is_none());
    });
}

#[gpui_kit::test]
async fn keep_and_escape_change_nothing(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4"]).await;
    let a = ui.paths[0].clone();
    add_cut(cx, &ui, &a, 1_000, 2_000);
    for escape in [false, true] {
        click(cx, &ui, cross(&a));
        frame(cx, &ui, |window, cx| {
            assert_eq!(window.find("remove-keep").focused(), Some(true));
            assert_eq!(window.find("remove-keep").label(), Some("Keep"));
            assert_eq!(window.find("remove-confirm").label(), Some("Remove video"));
            if escape {
                window.press("escape", cx);
            } else {
                window.click("remove-keep", cx);
            }
        });
        frame(cx, &ui, |window, _| {
            assert!(window.try_find("remove-confirm").is_none());
            assert_eq!(window.find(cross(&a)).focused(), Some(true));
        });
        assert_eq!(listed(cx, &ui), ui.paths);
        assert_eq!(selected(cx, &ui), Some(ui.paths[1].clone()));
        cx.update(|cx| assert!(ui.state.read(cx).draft(&a).is_some()));
    }
}

#[gpui_kit::test]
async fn dialog_lists_cuts_and_hides_the_row_without_cuts(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4"]).await;
    let (a, b) = (ui.paths[0].clone(), ui.paths[1].clone());
    add_cut(cx, &ui, &a, 1_000, 2_000);
    add_cut(cx, &ui, &a, 3_000, 5_000);
    click(cx, &ui, cross(&a));
    frame(cx, &ui, |window, _| {
        assert_eq!(
            window.find("remove-title").label(),
            Some("Remove from the list?")
        );
        assert_eq!(window.find("remove-name").label(), Some("a.mp4"));
        assert_eq!(
            window.find("remove-duration").label(),
            Some("Length 00:00:08")
        );
        let cuts = window.find("remove-cuts");
        let cuts = cuts.label().unwrap();
        for part in [
            "Lose 2 cuts",
            "00:00:01",
            "00:00:02",
            "00:00:03",
            "00:00:05",
        ] {
            assert!(cuts.contains(part), "{part} missing from {cuts}");
        }
        assert_eq!(
            window.find("remove-file-kept").label(),
            Some("The file on your computer is kept")
        );
        assert!(window.try_find("remove-export-running").is_none());
    });
    click(cx, &ui, "remove-keep");
    click(cx, &ui, cross(&b));
    frame(cx, &ui, |window, _| {
        assert!(window.try_find("remove-cuts").is_none());
        assert!(window.find("remove-file-kept").visible());
    });
}

#[gpui_kit::test]
async fn running_export_is_mentioned_and_keeps_running(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4"]).await;
    let (a, b) = (ui.paths[0].clone(), ui.paths[1].clone());
    cx.update(|cx| {
        ui.state.update(cx, |state, cx| {
            state.apply_stored_job(&stored_job(
                1,
                JobState::Running,
                a.to_str().unwrap(),
                None,
                None,
            ));
            cx.notify();
        })
    });
    cx.run_until_parked();
    click(cx, &ui, cross(&b));
    frame(cx, &ui, |window, _| {
        assert!(window.try_find("remove-export-running").is_none());
    });
    click(cx, &ui, "remove-keep");
    click(cx, &ui, cross(&a));
    frame(cx, &ui, |window, _| {
        assert_eq!(
            window.find("remove-export-running").label(),
            Some("The running export continues")
        );
    });
    click(cx, &ui, "remove-confirm");
    assert_eq!(listed(cx, &ui), [b]);
    cx.update(|cx| {
        let state = ui.state.read(cx);
        assert_eq!(state.jobs().len(), 1);
        assert_eq!(state.running_job_ids(), [JobId(1)]);
    });
}

#[gpui_kit::test]
async fn removing_the_playing_video_stops_the_preview(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4"]).await;
    let (a, b) = (ui.paths[0].clone(), ui.paths[1].clone());
    for (playing, next) in [(b, Some(a.clone())), (a, None)] {
        wait_until_playable(cx, &ui);
        click(cx, &ui, "preview-play");
        frame(cx, &ui, |window, _| {
            assert_eq!(window.find("preview-play").label(), Some("Pause"));
        });
        click(cx, &ui, cross(&playing));
        click(cx, &ui, "remove-confirm");
        assert_eq!(selected(cx, &ui), next);
        if next.is_some() {
            wait_until_playable(cx, &ui);
            frame(cx, &ui, |window, _| {
                assert_eq!(window.find("preview-play").label(), Some("Play"));
            });
        } else {
            frame(cx, &ui, |window, _| {
                assert!(window.find("preview-empty").visible());
                assert!(window.try_find("preview-play").is_none());
            });
        }
    }
}

#[gpui_kit::test]
async fn late_probe_does_not_bring_the_card_back(cx: &mut TestAppContext) {
    let ui = open_with_videos(cx, Language::English, &["a.mp4", "b.mp4"]).await;
    let (a, b) = (ui.paths[0].clone(), ui.paths[1].clone());
    // A second probe of `b` is still in flight: nothing runs it until the task is awaited.
    let probe = cx
        .update_window(ui.window, |_, window, cx| {
            ui.view
                .update(cx, |view, cx| view.add_source_path(b.clone(), window, cx))
        })
        .unwrap();
    cx.update_window(ui.window, |_, window, cx| {
        window.render_frame(cx);
        window.click(cross(&b), cx);
        window.render_frame(cx);
        window.click("remove-confirm", cx);
    })
    .unwrap();
    let _ = probe.await;
    cx.run_until_parked();
    assert_eq!(listed(cx, &ui), std::slice::from_ref(&a));
    assert_eq!(selected(cx, &ui), Some(a.clone()));
    frame(cx, &ui, |window, _| {
        assert!(window.try_find(card(&b)).is_none());
    });
    // Adding it again on purpose still works.
    add(cx, &ui, b.clone()).await;
    assert_eq!(listed(cx, &ui), [a, b]);
}
