//! Retains preview controls; native calls and bitmap conversion run on a Tokio blocking worker.
mod worker;

use crate::ui::icons::AppIcon;
use crate::ui::settings::{label, SettingsView};
use gpui_kit::{
    component::{
        button::Button,
        slider::{Slider, SliderEvent, SliderState},
        ActiveTheme, Disableable, Sizable, StyledExt,
    },
    div, img,
    prelude::*,
    AppContext, Context, Entity, IntoElement, ObjectFit, Render, RenderImage, Subscription, Task,
    TestSupportExt, Window,
};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc},
};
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

    /// The position of the frame the preview really shows, ignoring a seek that is still pending.
    pub fn shown_position(&self) -> TimeMs {
        self.snapshot.position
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
        // The view is gone: free its last frame in every window.
        let release = cx.on_release(|view, cx| {
            if let Some(image) = view.snapshot.image.take() {
                cx.drop_image(image, None);
            }
        });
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
            _subscriptions: vec![subscription, language, release],
        }
    }

    pub fn load(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // Replacing these drops the previous worker's command sender and UI receiver.
        self.commands = None;
        self.receiver_task = None;
        self.selected = true;
        self.scrubbing = false;
        let old = std::mem::take(&mut self.snapshot).image;
        self.release(old, window, cx);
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

    /// Stops the playback and shows the empty preview, for when no video is selected.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commands = None;
        self.receiver_task = None;
        self.selected = false;
        self.scrubbing = false;
        let old = std::mem::take(&mut self.snapshot).image;
        self.release(old, window, cx);
        self.pending_seek = None;
        self.seek
            .update(cx, |seek, cx| seek.set_value(0., window, cx));
    }
    fn sync_slider(&self, position: TimeMs, window: &mut Window, cx: &mut Context<Self>) {
        if self.snapshot.duration.0 == 0 {
            return;
        }
        let fraction = (position.0 as f64 / self.snapshot.duration.0 as f64 * 1000.) as f32;
        self.seek
            .update(cx, |seek, cx| seek.set_value(fraction, window, cx));
    }

    /// Frees the picture memory of a frame that is no longer shown (not the one now held).
    fn release(&self, old: Option<Arc<RenderImage>>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = old {
            if !self
                .snapshot
                .image
                .as_ref()
                .is_some_and(|new| Arc::ptr_eq(new, &old))
            {
                cx.drop_image(old, Some(window));
            }
        }
    }

    fn apply_snapshot(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        if snapshot.failed {
            self.pending_seek = None;
            let old = std::mem::replace(&mut self.snapshot, snapshot).image;
            self.release(old, window, cx);
            cx.notify();
            return;
        }
        if let Some(pending) = self.pending_seek {
            if snapshot.seek_id < pending.id {
                if let Some(image) = snapshot.image {
                    let old = self.snapshot.image.replace(image);
                    self.snapshot.position = snapshot.position;
                    self.release(old, window, cx);
                    cx.notify();
                }
                return;
            }
            self.pending_seek = None;
        }
        let old = std::mem::replace(&mut self.snapshot, snapshot).image;
        self.release(old, window, cx);
        if !self.scrubbing {
            self.sync_slider(self.snapshot.position, window, cx);
        }
        cx.notify();
    }
}

impl Render for PreviewView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.read(cx);
        let language = settings.language();
        let unit = settings.time_unit();
        let rem = window.rem_size();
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
            .when(self.selected && self.snapshot.audio_error, |this| {
                this.child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(
                            label(
                                "preview-audio-error",
                                tr(language, Text::PreviewAudioFailed),
                            )
                            .text_xs()
                            .text_color(cx.theme().danger),
                        )
                        .child(
                            Button::new("preview-audio-retry")
                                .small()
                                .flex_none()
                                .label(tr(language, Text::PreviewAudioRetry))
                                .on_click(cx.listener(|view, _, _, _| {
                                    if let Some(commands) = &view.commands {
                                        let _ = commands.send(Command::RetryAudio);
                                    }
                                })),
                        ),
                )
            })
            .when(self.selected, |this| {
                this.child(
                    div()
                        .h_flex()
                        .flex_wrap()
                        .min_w_0()
                        .items_center()
                        .gap_1()
                        .child(
                            Button::new("preview-play")
                                .small()
                                .flex_none()
                                .icon(play_icon.icon())
                                .accessibility_label(play_label)
                                .tooltip(play_label)
                                .disabled(!self.snapshot.loaded)
                                .on_click(cx.listener(|view, _, _, cx| {
                                    if let Some(commands) = &view.commands {
                                        let _ = commands.send(Command::Toggle);
                                        // The worker confirms the new state in its next snapshot;
                                        // the label does not wait for that round trip.
                                        view.snapshot.playing = !view.snapshot.playing;
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            Button::new("preview-mute")
                                .small()
                                .flex_none()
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
                                .min_w(rem * 3.)
                                .child(
                                    Slider::new(&self.seek)
                                        .disabled(!self.snapshot.loaded)
                                        .accessibility_label(tr(language, Text::PreviewSeek)),
                                ),
                        )
                        .child(
                            label(
                                "preview-position",
                                format!(
                                    "{} / {}",
                                    self.position().format(unit),
                                    self.duration().format(unit)
                                ),
                            )
                            .text_xs()
                            .whitespace_nowrap()
                            .flex_none(),
                        ),
                )
            })
    }
}

#[cfg(test)]
mod tests;
