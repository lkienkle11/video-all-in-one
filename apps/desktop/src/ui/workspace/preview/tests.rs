use super::*;
use gpui_kit::{test::TestWindowExt, App, TestAppContext, WindowOptions};
use std::sync::{Arc, OnceLock};
use tokio::runtime::Runtime;
use vaio_core::update::UpdateState::Idle;
use vaio_platform::{channel::Channel::Development, settings_store::SettingsStore};
use worker::{test_frame, test_snap};

fn rt() -> tokio::runtime::Handle {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| Runtime::new().unwrap()).handle().clone()
}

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
    cx.update(gpui_kit::init);
    let store = SettingsStore::new(std::env::temp_dir().join("vaio-prev-test"));
    let (tx, rx) = mpsc::channel();
    let rt = rt();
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

#[gpui_kit::test]
fn only_the_newest_frames_stay_in_the_atlas_and_none_after_a_failure(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, id1, id2| {
        let frames: Vec<_> = (0..50)
            .map(|r| test_frame(r as u8, cx.svg_renderer()))
            .collect();
        for frame in &frames {
            let s = test_snap(20_000, id2, false, Some(frame.clone()));
            p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
            w.render_frame(cx);
        }
        let held = |w: &Window| frames.iter().filter(|f| w.has_image_atlas_entry(f)).count();
        assert!((1..=2).contains(&held(w)), "held {}", held(w));
        let _ = id1;
        let failed = Snapshot {
            failed: true,
            ..Snapshot::default()
        };
        p.update(cx, |p, cx| p.apply_snapshot(failed, w, cx));
        w.render_frame(cx);
        assert_eq!(held(w), 0);
    });
}

#[gpui_kit::test]
fn the_shown_position_ignores_a_pending_seek(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, _, _| {
        assert_eq!(p.read(cx).position(), TimeMs(20_000));
        assert_eq!(p.read(cx).shown_position(), TimeMs(0));
        let s = test_snap(5_000, 0, false, Some(test_frame(1, cx.svg_renderer())));
        p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
        assert_eq!(p.read(cx).position(), TimeMs(20_000));
        assert_eq!(p.read(cx).shown_position(), TimeMs(5_000));
    });
}

#[gpui_kit::test]
fn set_from_preview_saves_the_shown_frame_not_the_pending_target(cx: &mut TestAppContext) {
    use crate::{state::AppState, ui::workspace::segments::SegmentEditor};
    use vaio_core::{
        domain::{media::MediaInfo, time::TimeUnit},
        draft::list::Edge,
    };
    with_two_seeks(cx, |w, cx, p, _, _| {
        let s = test_snap(5_000, 0, false, Some(test_frame(1, cx.svg_renderer())));
        p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
        assert_eq!(p.read(cx).position(), TimeMs(20_000));
        let (_, rx) = tokio::sync::mpsc::unbounded_channel();
        let state = cx.new(|_| AppState::new(rt(), None, rx));
        let path = std::path::PathBuf::from("/tmp/clip.mp4");
        let info = MediaInfo {
            duration: TimeMs(25_000),
            container: "mp4".into(),
            file_size: None,
            bit_rate: None,
            video: None,
            audio: vec![],
        };
        state.update(cx, |s, cx| s.add_source(path.clone(), info, cx));
        let id = state.update(cx, |s, cx| {
            s.edit_draft(&path, cx, |d| {
                d.times.add_at(TimeMs(0), TimeMs(25_000), TimeUnit::Seconds)
            })
            .unwrap()
        });
        let settings = p.read(cx).settings.clone();
        let (st, pv) = (state.clone(), p.clone());
        let editor = cx.new(|cx| SegmentEditor::new(st, settings, pv, w, cx));
        editor.update(cx, |e, cx| e.set_from_preview(id, Edge::End, w, cx));
        let times = state.read(cx).selected_times().unwrap();
        let end = times.list().segments()[0].end();
        assert_eq!(end, TimeMs(5_000));
    });
}

#[gpui_kit::test]
fn loading_another_file_releases_the_old_frames(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, _, id2| {
        let frame = test_frame(9, cx.svg_renderer());
        let s = test_snap(20_000, id2, false, Some(frame.clone()));
        p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
        w.render_frame(cx);
        assert!(w.has_image_atlas_entry(&frame));
        p.update(cx, |p, cx| {
            p.load(PathBuf::from("/nonexistent/a.mp4"), w, cx)
        });
        w.render_frame(cx);
        assert!(!w.has_image_atlas_entry(&frame));
    });
}

struct Holder(Option<Entity<PreviewView>>);
impl Render for Holder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.0.clone())
    }
}

#[gpui_kit::test]
fn dropping_the_view_releases_its_frame(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let store = SettingsStore::new(std::env::temp_dir().join("vaio-prev-test"));
    let rt = rt();
    let frame = cx.update(|cx| test_frame(3, cx.svg_renderer()));
    let image = frame.clone();
    let (handle, holder) = cx.update(|cx| {
        let set = cx.new(|cx| SettingsView::new(store, Development, Idle, |_, _, _| {}, cx));
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| {
                let preview = cx.new(|cx| {
                    let mut v = PreviewView::new(rt, false, set, w, cx);
                    v.apply_snapshot(test_snap(0, 0, false, Some(image)), w, cx);
                    v
                });
                Holder(Some(preview))
            })
        })
        .unwrap()
    });
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.has_image_atlas_entry(&frame));
        holder.update(cx, |h, cx| {
            h.0 = None;
            cx.notify();
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert!(!w.has_image_atlas_entry(&frame));
    })
    .unwrap();
}

#[gpui_kit::test]
fn a_seek_to_or_past_the_duration_leaves_the_preview_loaded(cx: &mut TestAppContext) {
    with_two_seeks(cx, |w, cx, p, _, _| {
        p.update(cx, |p, cx| p.seek_to(TimeMs(99_000), w, cx));
        assert_eq!(p.read(cx).position(), TimeMs(25_000));
        let id = p.read(cx).pending_seek.unwrap().id;
        // The worker answers a seek it could not settle with the old frame and the seek id.
        let s = test_snap(24_960, id, false, Some(test_frame(5, cx.svg_renderer())));
        p.update(cx, |p, cx| p.apply_snapshot(s, w, cx));
        assert!(p.read(cx).loaded() && !p.read(cx).snapshot.failed);
        assert_eq!(p.read(cx).position(), TimeMs(24_960));
    });
}
