#[gpui_kit::test]
fn playing_to_the_end_stops_keeps_image_and_toggle_restarts(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("vaio-prev-end-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("clip.mp4");
    let made = std::process::Command::new("ffmpeg")
        .args("-v error -y -f lavfi -i testsrc2=size=64x48:rate=10 -t 2".split_whitespace())
        .args([
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-preset",
            "ultrafast",
        ])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(made.success());
    let svg = cx.update(|cx| cx.svg_renderer());
    let (commands, receiver) = mpsc::channel();
    let (sender, mut snapshots) = watch::channel(Snapshot::default());
    let worker = thread::spawn(move || playback(&clip, false, false, receiver, &sender, svg));

    let loaded = quiet(&mut snapshots, |s| s.loaded);
    assert!(loaded.image.is_some() && !loaded.playing);

    // Play to the end: worker must report playing == false and keep the image.
    commands.send(Command::Toggle).unwrap();
    let ended = quiet(&mut snapshots, |s| !s.playing && s.position.0 >= 1_500);
    assert!(!ended.playing);
    assert!(ended.image.is_some());

    // Toggle at the end must seek to 0 and play again.
    commands.send(Command::Toggle).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let restarted = loop {
        let s = snapshots.borrow_and_update().clone();
        if s.playing && s.position.0 < 1_000 {
            break s;
        }
        assert!(
            Instant::now() < deadline,
            "did not restart from 0; last=({}, {:?})",
            s.playing,
            s.position
        );
        thread::sleep(Duration::from_millis(20));
    };
    assert!(restarted.playing);

    drop(snapshots);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !worker.is_finished() {
        assert!(Instant::now() < deadline, "the worker did not stop");
        thread::sleep(Duration::from_millis(20));
    }
    worker.join().unwrap().unwrap();
    drop(commands);
    std::fs::remove_dir_all(dir).unwrap();
}

#[gpui_kit::test]
fn audio_error_shows_a_retry_button_that_asks_the_worker_again(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, _, id2| {
        let (commands, rx) = mpsc::channel();
        p.update(cx, |p, _| p.commands = Some(commands));
        w.render_frame(cx);
        assert!(w.try_find("preview-audio-error").is_none());
        let mut snapshot = test_snap(0, id2, true, None);
        snapshot.audio_error = true;
        p.update(cx, |p, cx| p.apply_snapshot(snapshot, w, cx));
        w.render_frame(cx);
        let language = p.read(cx).settings.read(cx).language();
        assert_eq!(
            w.find("preview-audio-error").label(),
            Some(tr(language, Text::PreviewAudioFailed))
        );
        w.click("preview-audio-retry", cx);
        assert!(matches!(rx.try_recv(), Ok(Command::RetryAudio)));
    });
}
