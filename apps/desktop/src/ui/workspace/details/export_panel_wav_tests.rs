use super::*;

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
