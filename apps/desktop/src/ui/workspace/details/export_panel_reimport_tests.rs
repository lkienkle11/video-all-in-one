use super::*;

#[cfg(unix)]
#[gpui_kit::test]
async fn reimporting_same_path_drops_keyframe_cache_and_ignores_inflight_probe(
    cx: &mut gpui_kit::TestAppContext,
) {
    use std::os::unix::fs::PermissionsExt;
    let h = open_panel(cx);
    let path = h.dir.join("reimport.mkv");
    std::fs::write(&path, b"v1").unwrap();

    // Part 1: cached keyframes are dropped when the same path is re-imported with updated MediaInfo.
    let info1 = sample_info();
    let mut info2 = sample_info();
    info2.duration = TimeMs(50_000);

    cx.update_window(h.handle, |_, w, cx| {
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info1.clone(), cx);
        });
        h.panel.update(cx, |panel, cx| {
            panel.keys.insert(path.clone(), Ok(sample_keys()));
            panel.follow_source(w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(h.handle, |_, _, cx| {
        assert!(h.panel.read(cx).keys.contains_key(&path));
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info2.clone(), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.handle, |_, _, cx| {
        assert!(
            !h.panel.read(cx).keys.contains_key(&path),
            "cached keyframes should be dropped on re-import"
        );
    })
    .unwrap();

    // Part 2: an in-flight probe started before re-import is ignored even if it completes.
    let started = h.dir.join("probe1.started");
    let fake_ffprobe = h.dir.join("fake-ffprobe");
    let script = format!(
        "#!/bin/sh\ncase \"$*\" in\n  *-show_frames*)\n    touch '{}'\n    sleep 0.2\n    printf 'key_frame=1|best_effort_timestamp_time=0.000000\\n'\n    ;;\n  *)\n    printf '{{\"format\":{{\"duration\":\"50.0\",\"start_time\":\"0.0\"}},\"streams\":[{{\"codec_type\":\"video\",\"codec_name\":\"h264\",\"width\":320,\"height\":240,\"r_frame_rate\":\"30/1\"}}]}}'\n    ;;\nesac\n",
        started.display()
    );
    std::fs::write(&fake_ffprobe, script).unwrap();
    std::fs::set_permissions(&fake_ffprobe, std::fs::Permissions::from_mode(0o755)).unwrap();

    cx.update_window(h.handle, |_, _, cx| {
        h.state.update(cx, |state, cx| {
            state.set_tools(vaio_media::ffmpeg::FfmpegPaths {
                ffmpeg: PathBuf::new(),
                ffprobe: fake_ffprobe.clone(),
            });
            let mut info3 = info2.clone();
            info3.duration = TimeMs(55_000);
            state.add_source(path.clone(), info3, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !started.exists() {
        assert!(std::time::Instant::now() < deadline, "probe1 did not start");
        std::thread::sleep(Duration::from_millis(10));
    }

    // Re-import while probe1 is in flight, with tools cleared so no probe2 runs.
    cx.update_window(h.handle, |_, _, cx| {
        h.state.update(cx, |state, cx| {
            state.set_tools(vaio_media::ffmpeg::FfmpegPaths {
                ffmpeg: PathBuf::new(),
                ffprobe: PathBuf::new(),
            });
            let mut info4 = info2.clone();
            info4.duration = TimeMs(60_000);
            state.add_source(path.clone(), info4, cx);
        });
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    cx.run_until_parked();
    cx.update_window(h.handle, |_, _, cx| {
        assert!(
            !h.panel.read(cx).keys.contains_key(&path),
            "stale in-flight probe result must be ignored after re-import"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn identical_reimport_drops_keyframe_cache_without_metadata_change(
    cx: &mut gpui_kit::TestAppContext,
) {
    let h = open_panel(cx);
    let path = h.dir.join("same.mkv");
    let other = h.dir.join("other.mkv");
    std::fs::write(&path, b"v1").unwrap();
    std::fs::write(&other, b"v1").unwrap();
    let info = sample_info();

    cx.update_window(h.handle, |_, w, cx| {
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info.clone(), cx);
        });
        h.panel.update(cx, |panel, cx| {
            panel.keys.insert(path.clone(), Ok(sample_keys()));
            panel.follow_source(w, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();

    // Importing a different source must not drop cached keyframes for untouched sources.
    cx.update_window(h.handle, |_, _, cx| {
        h.state.update(cx, |state, cx| {
            state.add_source(other.clone(), info.clone(), cx);
            state.select(path.clone(), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.handle, |_, _, cx| {
        assert!(
            h.panel.read(cx).keys.contains_key(&path),
            "unrelated import should keep cached keyframes for other sources"
        );
        // Re-importing the exact same path with identical MediaInfo and unchanged file on disk
        // must still drop cached keyframes.
        h.state.update(cx, |state, cx| {
            state.add_source(path.clone(), info.clone(), cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(h.handle, |_, _, cx| {
        assert!(
            !h.panel.read(cx).keys.contains_key(&path),
            "identical re-import must drop cached keyframes"
        );
    })
    .unwrap();
}
