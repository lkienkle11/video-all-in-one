use super::*;
use gpui_kit::{test::TestWindowExt, App, TestAppContext, WindowOptions};
use std::sync::{Arc, OnceLock};
use tokio::runtime::Runtime;
use vaio_core::update::UpdateState::Idle;
use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};
use worker::{test_frame, test_snap};

fn check(w: &mut Window, cx: &mut App, p: &Entity<PreviewView>, ms: u64, sld: f32) {
    w.render_frame(cx);
    let lbl = format!("00:00:{:02} / 00:00:25", ms / 1000);
    assert_eq!(p.read(cx).position(), TimeMs(ms));
    assert_eq!(w.find("preview-position").label(), Some(lbl.as_str()));
    assert!((p.read(cx).seek.read(cx).value().end() - sld).abs() < 0.01);
}

fn with_two_seeks(
    cx: &mut TestAppContext,
    body: impl FnOnce(&mut Window, &mut App, Entity<PreviewView>, u64, u64),
) {
    static RT: OnceLock<Runtime> = OnceLock::new();
    cx.update(gpui_kit::init);
    let store = SettingsStore::new(std::env::temp_dir().join("vaio-prev-test"));
    let (tx, rx) = mpsc::channel();
    let rt = RT.get_or_init(|| Runtime::new().unwrap()).handle().clone();
    let (handle, preview) = cx.update(|cx| {
        let set = cx.new(|cx| SettingsView::new(store, Development, Idle, |_, _, _| {}, cx));
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| {
                let mut v = PreviewView::new(rt, false, set, w, cx);
                (v.selected, v.commands) = (true, Some(tx));
                v.apply_snapshot(test_snap(0, 0, false, None), w, cx);
                v
            })
        })
        .unwrap()
    });
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        preview.update(cx, |p, cx| p.seek_to(TimeMs(10_000), w, cx));
        preview.update(cx, |p, cx| p.seek_to(TimeMs(20_000), w, cx));
        check(w, cx, &preview, 20_000, 800.0);
        let (id1, id2) = match (rx.try_recv().unwrap(), rx.try_recv().unwrap()) {
            (Command::Seek { id: a, .. }, Command::Seek { id: b, .. }) => (a, b),
            _ => panic!("expected Command::Seek"),
        };
        assert!(id2 > id1);
        body(w, cx, preview, id1, id2);
    })
    .unwrap();
}

#[gpui_kit::test]
fn pending_seek_and_older_snapshots_preserve_newest_target(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, id1, id2| {
        for (pos, id, pl) in [(500, 0, true), (10_000, id1, false)] {
            let s = test_snap(pos, id, pl, None);
            p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
            check(w, cx, &p, 20_000, 800.0);
        }
        let s = test_snap(19_960, id2, false, None);
        p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
        check(w, cx, &p, 19_960, 798.4);
    });
}

#[gpui_kit::test]
fn older_snapshots_still_update_decoded_frame(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, id1, id2| {
        let [f1, f2, f3] = [10, 20, 30].map(|r| test_frame(r, cx.svg_renderer()));
        let cases = [
            (Some(f1), 10_000, id1),
            (Some(f2.clone()), 12_000, id1),
            (None, 12_500, id1),
            (Some(f3), 20_000, id2),
        ];
        for (img, pos, id) in cases {
            let exp = img.clone().unwrap_or_else(|| f2.clone());
            let s = test_snap(pos, id, false, img);
            p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
            check(w, cx, &p, 20_000, 800.0);
            let got = p.read(cx).snapshot.image.as_ref().unwrap();
            assert!(Arc::ptr_eq(got, &exp));
        }
    });
}
