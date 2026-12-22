use super::*;

#[test]
fn middle_ellipsis_keeps_short_paths_unchanged() {
    assert_eq!(middle_ellipsis("", 32), "");
    assert_eq!(middle_ellipsis("/a/b/c", 32), "/a/b/c");
}

#[test]
fn middle_ellipsis_preserves_the_last_vietnamese_component() {
    let path = "/Users/người-dùng/Video/dự-án-cắt-video-rất-dài/thư-mục-đích";
    let shortened = middle_ellipsis(path, 28);
    assert!(shortened.chars().count() <= 28);
    assert!(shortened.contains('…'));
    assert!(shortened.ends_with("/thư-mục-đích"));
}

#[test]
fn middle_ellipsis_handles_windows_separators_and_tiny_limits() {
    let win = r"C:\Users\someone\Videos\nested\output";
    let shortened = middle_ellipsis(win, 18);
    assert!(shortened.chars().count() <= 18);
    assert!(shortened.ends_with(r"\output"));
    assert_eq!(middle_ellipsis(win, 0), "");
    assert_eq!(middle_ellipsis(win, 1), "…");
}

#[cfg(unix)]
#[test]
fn middle_ellipsis_treats_backslash_as_part_of_unix_folder_name() {
    let path = r"/Users/someone/Videos/very-long-archive-directory/my\output";
    let shortened = middle_ellipsis(path, 22);
    assert!(shortened.chars().count() <= 22);
    assert!(
        shortened.ends_with(r"/my\output"),
        "backslash is part of the folder name on Unix, got {shortened:?}"
    );
}

#[test]
fn output_extension_matches_cut_mode_and_source() {
    use vaio_core::domain::export::OutputFormat;

    assert_eq!(
        output_extension(None, CutMode::Fast, OutputFormat::Source, false),
        None
    );
    assert_eq!(
        output_extension(None, CutMode::Fast, OutputFormat::Wav, false),
        None
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.MKV")),
            CutMode::Fast,
            OutputFormat::Source,
            false
        ),
        Some(".mkv".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.WEBM")),
            CutMode::Fast,
            OutputFormat::Source,
            true
        ),
        Some(".mp4".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.MKV")),
            CutMode::Precise,
            OutputFormat::Mp4,
            false
        ),
        Some(".mp4".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.MKV")),
            CutMode::Fast,
            OutputFormat::Mp4,
            false
        ),
        Some(".mp4".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/noext")),
            CutMode::Fast,
            OutputFormat::Source,
            false
        ),
        Some(".mkv".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.MKV")),
            CutMode::Fast,
            OutputFormat::Wav,
            false
        ),
        Some(".wav".to_owned())
    );
    assert_eq!(
        output_extension(
            Some(Path::new("/tmp/clip.MKV")),
            CutMode::Precise,
            OutputFormat::Wav,
            true
        ),
        Some(".wav".to_owned())
    );
}

#[test]
fn middle_ellipsis_trims_trailing_separator_without_cutting_folder_name() {
    let unix = "/Users/someone/Videos/very-long-archive/output/";
    assert_eq!(middle_ellipsis(unix, 8), "…/output");
    #[cfg(windows)]
    {
        let win = r"C:\Users\someone\very-long-archive\output\";
        assert_eq!(middle_ellipsis(win, 8), r"…\output");
    }
}

#[gpui_kit::test]
async fn picked_folder_clears_stale_folder_error(cx: &mut gpui_kit::TestAppContext) {
    use crate::ui::{settings::SettingsView, workspace::preview::PreviewView};
    use vaio_core::update::UpdateState::Idle;
    use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};
    cx.executor().allow_parking();
    cx.update(gpui_kit::init);
    let dir = std::env::temp_dir().join(format!("vaio-pick-test-{}", std::process::id()));
    let file = dir.join("not-a-folder");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&file, "x").unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (_, rx) = tokio::sync::mpsc::unbounded_channel();
    let (handle, panel) = cx.update(|cx| {
        let state = cx.new(|_| AppState::new(rt.handle().clone(), None, rx));
        let set = cx.new(|cx| {
            SettingsView::new(
                SettingsStore::new(&dir),
                Development,
                Idle,
                |_, _, _| {},
                cx,
            )
        });
        gpui_kit::open_window(gpui_kit::WindowOptions::default(), cx, |w, cx| {
            let pv = cx.new(|cx| PreviewView::new(rt.handle().clone(), false, set.clone(), w, cx));
            let ed = cx.new(|cx| SegmentEditor::new(state.clone(), set.clone(), pv, w, cx));
            cx.new(|cx| ExportPanel::new(state, set, ed, w, cx))
        })
        .unwrap()
    });
    cx.update_window(handle, |_, w, cx| {
        panel.update(cx, |p, cx| {
            p.folder.update(cx, |i, cx| {
                i.set_value(file.to_string_lossy().into_owned(), w, cx)
            });
            p.check_folder(false, w, cx);
        })
    })
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while panel.read_with(cx, |p, _| p.folder_note).is_none() {
        assert!(std::time::Instant::now() < deadline);
        rt.spawn(async { tokio::time::sleep(Duration::from_millis(10)).await })
            .await
            .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(handle, |_, w, cx| {
        panel.update(cx, |p, cx| p.apply_picked_folder(dir.clone(), w, cx))
    })
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while std::time::Instant::now() < deadline
        && panel.read_with(cx, |p, _| p.folder_note).is_some()
    {
        rt.spawn(async { tokio::time::sleep(Duration::from_millis(10)).await })
            .await
            .unwrap();
        cx.run_until_parked();
    }
    panel.read_with(cx, |p, _| assert_eq!(p.folder_note, None));
}
