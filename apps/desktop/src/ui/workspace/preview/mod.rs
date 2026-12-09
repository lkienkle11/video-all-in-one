//! Retains preview controls; native calls and bitmap conversion run on a Tokio blocking worker.
mod worker;

use crate::ui::icons::AppIcon;
use crate::ui::settings::{label, SettingsView};
use gpui_kit::{
    component::{
        button::Button,
        slider::{Slider, SliderEvent, SliderState},
        ActiveTheme, Disableable, StyledExt,
    },
    div, img,
    prelude::*,
    AppContext, Context, Entity, IntoElement, ObjectFit, Render, Subscription, Task,
    TestSupportExt, Window,
};
use std::{path::PathBuf, sync::mpsc};
use tokio::{runtime::Handle, sync::watch};
use vaio_core::{
    domain::time::TimeMs,
    i18n::{tr, Text},
};
use worker::{playback, seek_for, Command, Snapshot};

#[derive(Clone, Copy)]
struct PendingSeek {
    id: u64,
    target: TimeMs,
}

pub(super) struct PreviewView {
    runtime: Handle,
    audio: bool,
    muted: bool,
    settings: Entity<SettingsView>,
    selected: bool,
    /// True from the first user change until release: playback snapshots must not move the thumb.
    scrubbing: bool,
    snapshot: Snapshot,
    pending_seek: Option<PendingSeek>,
    next_seek_id: u64,
    commands: Option<mpsc::Sender<Command>>,
    seek: Entity<SliderState>,
    receiver_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}
impl PreviewView {
    pub fn position(&self) -> TimeMs {
        match self.pending_seek {
            Some(pending) => pending.target,
            None => self.snapshot.position,
        }
    }

    pub fn duration(&self) -> TimeMs {
        self.snapshot.duration
    }

    /// Asks the worker to show the frame at `target`; position and slider show `target` until acknowledged.
    pub fn seek_to(&mut self, target: TimeMs, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        let target = TimeMs(target.0.min(self.snapshot.duration.0));
        let id = self.next_seek_id;
        self.next_seek_id += 1;
        self.pending_seek = Some(PendingSeek { id, target });
        if let Some(commands) = &self.commands {
            let _ = commands.send(Command::Seek { id, target });
        }
        if !self.scrubbing {
            self.sync_slider(target, window, cx);
        }
        cx.notify();
    }

    pub fn loaded(&self) -> bool {
        self.snapshot.loaded
    }

    pub fn is_ready(&self) -> bool {
        self.snapshot.loaded && self.snapshot.duration.0 > 0
    }

    pub fn new(
        runtime: Handle,
        audio: bool,
        settings: Entity<SettingsView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let seek = cx.new(|_| SliderState::new().min(0.).max(1000.).step(1.));
        let subscription = cx.subscribe_in(&seek, window, |view, _, event, window, cx| {
            // Every change seeks while the thumb moves; the worker keeps only the newest target.
            if matches!(event, SliderEvent::Change(_)) {
                view.scrubbing = true;
            }
            if matches!(event, SliderEvent::Release(_)) {
                view.scrubbing = false;
            }
            if let Some(target) = seek_for(event, view.duration()) {
                view.seek_to(target, window, cx);
            }
        });
        let language = cx.observe(&settings, |_, _, cx| cx.notify());
        Self {
            runtime,
            audio,
            muted: false,
            settings,
            selected: false,
            scrubbing: false,
            snapshot: Snapshot::default(),
            pending_seek: None,
            next_seek_id: 1,
            commands: None,
            seek,
            receiver_task: None,
            _subscriptions: vec![subscription, language],
        }
    }

    pub fn load(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Replacing these drops the previous worker's command sender and UI receiver.
        self.commands = None;
        self.receiver_task = None;
        self.selected = true;
        self.scrubbing = false;
        self.snapshot = Snapshot::default();
        self.pending_seek = None;
        self.seek
            .update(cx, |seek, cx| seek.set_value(0., window, cx));
        let (commands, receiver) = mpsc::channel();
        let (sender, mut snapshots) = watch::channel(Snapshot::default());
        let svg = cx.svg_renderer();
        let audio = self.audio;
        let muted = self.muted;
        self.runtime.spawn_blocking(move || {
            if let Err(error) = playback(&path, audio, muted, receiver, &sender, svg) {
                eprintln!("Preview failed: {error}");
                let _ = sender.send(Snapshot {
                    failed: true,
                    ..Snapshot::default()
                });
            }
        });
        self.commands = Some(commands);
        self.receiver_task = Some(cx.spawn_in(window, async move |view, cx| {
            while snapshots.changed().await.is_ok() {
                let snapshot = snapshots.borrow_and_update().clone();
                if let Err(error) = view.update_in(cx, |view, window, cx| {
                    view.apply_snapshot(snapshot, window, cx);
                }) {
                    eprintln!("Preview receiver stopped: {error}");
                    break;
                }
            }
        }));
        cx.notify();
    }

    fn sync_slider(&self, position: TimeMs, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.duration.0 == 0 {
            return;
        }
        let fraction = (position.0 as f64 / self.snapshot.duration.0 as f64 * 1000.) as f32;
        self.seek
            .update(cx, |seek, cx| seek.set_value(fraction, window, cx));
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        if snapshot.failed {
            self.pending_seek = None;
            self.snapshot = snapshot;
            cx.notify();
            return;
        }
        if let Some(pending) = self.pending_seek {
            if snapshot.seek_id < pending.id {
                if let Some(image) = snapshot.image {
                    self.snapshot.image = Some(image);
                    cx.notify();
                }
                return;
            }
            self.pending_seek = None;
        }
        self.snapshot = snapshot;
        if !self.scrubbing {
            self.sync_slider(self.snapshot.position, window, cx);
        }
        cx.notify();
    }
}

impl Render for PreviewView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let language = settings.language();
        let unit = settings.time_unit();
        let (play_icon, play_label) = if self.snapshot.playing {
            (AppIcon::Pause, Text::PreviewPause)
        } else {
            (AppIcon::Play, Text::PreviewPlay)
        };
        let play_label = tr(language, play_label);
        let (mute_icon, mute_label) = if self.muted {
            (AppIcon::SpeakerSlash, Text::PreviewUnmute)
        } else {
            (AppIcon::SpeakerHigh, Text::PreviewMute)
        };
        let mute_label = tr(language, mute_label);
        div()
            .id("workspace-preview")
            .test_support()
            .v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .p_3()
            .gap_2()
            .child(label("preview-title", tr(language, Text::PreviewTitle)).font_semibold())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .bg(cx.theme().muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!self.selected, |this| {
                        this.child(label("preview-empty", tr(language, Text::PreviewEmpty)))
                    })
                    .when(self.selected && !self.snapshot.loaded, |this| {
                        this.child(label(
                            "preview-status",
                            tr(
                                language,
                                if self.snapshot.failed {
                                    Text::PreviewFailed
                                } else {
                                    Text::PreviewLoading
                                },
                            ),
                        ))
                    })
                    .when_some(self.snapshot.image.clone(), |this, image| {
                        this.child(img(image).size_full().object_fit(ObjectFit::Contain))
                    }),
            )
            .when(self.selected, |this| {
                this.child(
                    div()
                        .h_flex()
                        .gap_3()
                        .child(
                            Button::new("preview-play")
                                .icon(play_icon.icon())
                                .accessibility_label(play_label)
                                .tooltip(play_label)
                                .disabled(!self.snapshot.loaded)
                                .on_click(cx.listener(|view, _, _, _| {
                                    if let Some(commands) = &view.commands {
                                        let _ = commands.send(Command::Toggle);
                                    }
                                })),
                        )
                        .child(
                            Button::new("preview-mute")
                                .icon(mute_icon.icon())
                                .accessibility_label(mute_label)
                                .tooltip(mute_label)
                                .disabled(!self.snapshot.loaded)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.muted = !view.muted;
                                    if let Some(commands) = &view.commands {
                                        let _ = commands.send(Command::Mute(view.muted));
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("preview-seek")
                                .test_support()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    Slider::new(&self.seek)
                                        .disabled(!self.snapshot.loaded)
                                        .accessibility_label(tr(language, Text::PreviewSeek)),
                                ),
                        )
                        .child(label(
                            "preview-position",
                            format!(
                                "{} / {}",
                                self.position().format(unit),
                                self.duration().format(unit)
                            ),
                        )),
                )
            })
    }
}

#[cfg(test)]
mod tests {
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
}
