fn run(player: &mut Recorder, commands: Vec<Command>) -> Snapshot {
    let mut waiting = None;
    let mut snapshot = Snapshot::default();
    apply(player, &mut snapshot, commands, &mut waiting).unwrap();
    snapshot
}

#[test]
fn mute_command_reaches_the_player() {
    let mut player = Recorder::default();
    let snapshot = run(&mut player, vec![Command::Mute(true), Command::Mute(false)]);
    assert_eq!(player.calls, ["mute true", "mute false"]);
    assert_eq!(snapshot.seek_id, 0);
}

#[test]
fn a_worker_started_muted_mutes_after_load() {
    let mut player = Recorder::default();
    open(&mut player, Path::new("a.mp4"), true).unwrap();
    assert_eq!(player.calls, ["load", "mute true"]);
    let mut player = Recorder::default();
    open(&mut player, Path::new("a.mp4"), false).unwrap();
    assert_eq!(player.calls, ["load"]);
}

#[test]
fn only_the_newest_queued_seek_runs_and_records_its_id() {
    let mut player = Recorder::default();
    let snapshot = run(
        &mut player,
        vec![
            Command::Seek {
                id: 1,
                target: TimeMs(1),
            },
            Command::Mute(true),
            Command::Seek {
                id: 2,
                target: TimeMs(9),
            },
        ],
    );
    assert_eq!(player.calls, ["mute true", "seek 9"]);
    assert_eq!(snapshot.seek_id, 2);
}

#[test]
fn change_and_release_both_give_a_seek_target() {
    let duration = TimeMs(10_000);
    let change = SliderEvent::Change(SliderValue::Single(250.));
    let release = SliderEvent::Release(SliderValue::Single(1000.));
    assert_eq!(seek_for(&change, duration), Some(TimeMs(2_500)));
    assert_eq!(seek_for(&release, duration), Some(TimeMs(10_000)));
}

#[test]
fn a_seek_that_fails_keeps_the_preview_and_acknowledges_the_seek() {
    let mut player = Recorder {
        fail_seek: true,
        ..Recorder::default()
    };
    let mut waiting = None;
    let mut snapshot = Snapshot {
        loaded: true,
        ..Snapshot::default()
    };
    let commands = vec![Command::Seek {
        id: 7,
        target: TimeMs(9),
    }];
    assert!(apply(&mut player, &mut snapshot, commands, &mut waiting).is_ok());
    assert!(snapshot.loaded && !snapshot.failed);
    assert_eq!(snapshot.seek_id, 7);
}

#[gpui_kit::test]
fn one_worker_tick_at_end_clears_playing_and_keeps_image(cx: &mut gpui_kit::TestAppContext) {
    let svg = cx.update(|cx| cx.svg_renderer());
    let image = test_frame(42, svg.clone());
    let mut snapshot = test_snap(10_000, 0, true, Some(image.clone()));
    let mut player = Recorder {
        at_end: true,
        ..Recorder::default()
    };
    let mut pixels = None;
    let mut waiting = None;
    tick(
        &mut player,
        &mut snapshot,
        &mut pixels,
        &mut waiting,
        false,
        &svg,
    )
    .unwrap();
    assert!(!snapshot.playing);
    assert!(Arc::ptr_eq(snapshot.image.as_ref().unwrap(), &image));
}

#[test]
fn toggle_at_end_seeks_to_zero_and_plays() {
    let mut player = Recorder {
        at_end: true,
        ..Recorder::default()
    };
    let mut snapshot = Snapshot {
        loaded: true,
        playing: false,
        ..Snapshot::default()
    };
    let mut waiting = None;
    apply(&mut player, &mut snapshot, [Command::Toggle], &mut waiting).unwrap();
    assert!(snapshot.playing);
    assert!(!player.at_end());
    assert_eq!(player.calls, ["seek 0", "play"]);
}
