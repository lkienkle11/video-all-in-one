//! The toast center: runs the core [`ToastQueue`] on one timer and draws the toasts.

use super::{level_color, ActionCallback, ToastLevel};
use crate::ui::icons::AppIcon;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Sizable, StyledExt,
    },
    deferred, div,
    prelude::*,
    px, relative, App, Context, Entity, FocusHandle, Global, KeyDownEvent, Render, Subscription,
    TestSupportExt, Window, WindowId,
};
use std::{collections::HashMap, time::Duration};
use vaio_core::{
    feedback::{ToastId, ToastQueue, ToastSpec},
    i18n::{tr, Language, Text},
};

/// How often the countdown moves. The timer only runs while a toast is on screen.
const TICK: Duration = Duration::from_millis(50);
/// Above every dialog layer of the component library, which are deferred at 10 and up, so a
/// toast can still be closed while a dialog is open.
const OVERLAY_PRIORITY: usize = 100;
/// The countdown bar is a hairline-like strip, a physical thickness rather than a layout size.
const COUNTDOWN_HEIGHT_PX: f32 = 3.;

/// The center of every open window, so a toast belongs to the window it was shown in.
#[derive(Default)]
struct Centers(HashMap<WindowId, Entity<ToastCenter>>);
impl Global for Centers {}

/// What the center keeps for one toast; it is dropped together with the toast.
struct ToastState {
    focus: FocusHandle,
    hovered: bool,
    focused: bool,
    action: Option<ActionCallback>,
    _subscriptions: [Subscription; 2],
}

/// Owns the toast queue and its timer, and draws the toasts at the top right of the window.
pub struct ToastCenter {
    queue: ToastQueue,
    states: HashMap<ToastId, ToastState>,
    language: Language,
    last_tick: Option<std::time::Instant>,
    ticking: bool,
}

impl ToastCenter {
    /// The center of `window`, created on first use.
    pub fn for_window(window: &Window, cx: &mut App) -> Entity<Self> {
        let id = window.window_handle().window_id();
        if let Some(center) = cx.default_global::<Centers>().0.get(&id) {
            return center.clone();
        }
        let center = cx.new(|_| Self {
            queue: ToastQueue::default(),
            states: HashMap::new(),
            language: Language::English,
            last_tick: None,
            ticking: false,
        });
        // Centers of windows that have closed are dropped with their toasts.
        let open: Vec<_> = cx
            .windows()
            .iter()
            .map(|handle| handle.window_id())
            .collect();
        let centers = cx.default_global::<Centers>();
        centers.0.retain(|window, _| open.contains(window));
        centers.0.insert(id, center.clone());
        center
    }

    /// The queue: what is on screen and the activity log.
    pub fn queue(&self) -> &ToastQueue {
        &self.queue
    }

    /// The focus handle of a toast that still exists.
    pub fn focus_handle(&self, id: ToastId) -> Option<FocusHandle> {
        self.states.get(&id).map(|state| state.focus.clone())
    }

    /// Sets the language of the words the toasts of `window` draw themselves, such as the
    /// close button.
    pub fn set_language(window: &Window, language: Language, cx: &mut App) {
        Self::for_window(window, cx).update(cx, |center, cx| {
            if center.language != language {
                center.language = language;
                cx.notify();
            }
        });
    }

    /// Adds a toast. A toast of a group that is already shown replaces it in place.
    pub(super) fn push(
        &mut self,
        spec: ToastSpec,
        action: Option<ActionCallback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToastId {
        // Time that has passed is counted before the set of toasts changes.
        self.advance(cx);
        let id = self.queue.push(spec);
        // The overlay must forget every toast the queue evicted: nothing else reports them.
        let evicted = self.queue.take_removed();
        self.forget(evicted);
        match self.states.get_mut(&id) {
            Some(state) => state.action = action,
            None => {
                let state = self.new_state(id, action, window, cx);
                self.states.insert(id, state);
            }
        }
        self.ensure_timer(cx);
        cx.notify();
        id
    }

    /// Closes a toast that is on screen or waiting.
    pub fn dismiss(&mut self, id: ToastId, cx: &mut Context<Self>) {
        self.advance(cx);
        self.queue.dismiss(id);
        self.forget([id]);
        cx.notify();
    }

    fn new_state(
        &self,
        id: ToastId,
        action: Option<ActionCallback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ToastState {
        let focus = cx.focus_handle();
        let focus_in = cx.on_focus_in(&focus, window, move |this, _, cx| {
            this.set_hold(id, cx, |state| state.focused = true);
        });
        let focus_out = cx.on_focus_out(&focus, window, move |this, _, _, cx| {
            this.set_hold(id, cx, |state| state.focused = false);
        });
        ToastState {
            focus,
            hovered: false,
            focused: false,
            action,
            _subscriptions: [focus_in, focus_out],
        }
    }

    /// Pauses a toast while the pointer is over it or the keyboard focus is inside it.
    fn set_hold(
        &mut self,
        id: ToastId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut ToastState),
    ) {
        self.advance(cx);
        if let Some(state) = self.states.get_mut(&id) {
            change(state);
            self.queue.hold(id, state.hovered || state.focused);
            cx.notify();
        }
    }

    fn forget(&mut self, ids: impl IntoIterator<Item = ToastId>) {
        for id in ids {
            self.states.remove(&id);
        }
    }

    /// Counts the time since the last count against every toast that is not paused.
    fn advance(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let elapsed = self
            .last_tick
            .replace(now)
            .map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        let expired = self.queue.tick(elapsed);
        self.forget(expired);
    }

    /// Starts the one timer task if it is not running; it stops itself when nothing is shown.
    fn ensure_timer(&mut self, cx: &mut Context<Self>) {
        if self.ticking || self.queue.visible().is_empty() {
            return;
        }
        self.ticking = true;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(TICK).await;
            let more = this.update(cx, |center, cx| {
                center.advance(cx);
                cx.notify();
                center.ticking = !center.queue.visible().is_empty();
                center.ticking
            });
            if !more.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    fn card(
        &self,
        id: ToastId,
        spec: &ToastSpec,
        ratio: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let color = level_color(spec.level, cx);
        let focus = self.states.get(&id).map(|state| state.focus.clone());
        let element = |part: &str| format!("toast-{}-{part}", id.0);
        let close = tr(self.language, Text::Close);
        let action = self
            .states
            .get(&id)
            .and_then(|state| state.action.clone())
            .zip(spec.action.clone());
        div()
            .id(format!("toast-{}", id.0))
            .test_support()
            .when_some(focus, |this, focus| this.track_focus(&focus))
            .relative()
            .v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow_lg()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let hovered = *hovered;
                this.set_hold(id, cx, |state| state.hovered = hovered);
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.dismiss(id, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .h_flex()
                    .items_start()
                    .gap_2()
                    .p_3()
                    .child(ToastLevel::from(spec.level).icon().icon().text_color(color))
                    .child(
                        div()
                            .v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .when_some(spec.title.clone(), |this, title| {
                                this.child(
                                    div()
                                        .id("toast-title")
                                        .test_support()
                                        .aria_label(title.clone())
                                        .text_sm()
                                        .font_semibold()
                                        .child(title),
                                )
                            })
                            .child(
                                div()
                                    .id("toast-message")
                                    .test_support()
                                    .aria_label(spec.message.clone())
                                    .text_sm()
                                    .line_clamp(4)
                                    .child(spec.message.clone()),
                            )
                            .when_some(action, |this, (callback, label)| {
                                this.child(
                                    Button::new(element("action"))
                                        .xsmall()
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.dismiss(id, cx);
                                            // Run after this update, so the action may show a toast.
                                            let callback = callback.clone();
                                            window
                                                .defer(cx, move |window, cx| callback(window, cx));
                                        })),
                                )
                            }),
                    )
                    .child(
                        Button::new(element("close"))
                            .ghost()
                            .xsmall()
                            .icon(AppIcon::X.icon())
                            .accessibility_label(close)
                            .tooltip(close)
                            .on_click(cx.listener(move |this, _, _, cx| this.dismiss(id, cx))),
                    ),
            )
            .child(
                div()
                    .h(px(COUNTDOWN_HEIGHT_PX))
                    .w_full()
                    .bg(theme.border)
                    .child(
                        div()
                            .id(element("countdown"))
                            .test_support()
                            .h_full()
                            .w(relative(ratio))
                            .bg(color),
                    ),
            )
    }
}

impl Render for ToastCenter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        // Only what is on screen is drawn, so a burst of toasts cannot grow the overlay.
        let toasts: Vec<_> = self
            .queue
            .visible()
            .into_iter()
            .map(|(id, spec, ratio)| (id, spec.clone(), ratio))
            .collect();
        deferred(
            div()
                .absolute()
                .top(rem)
                .right(rem)
                .w(rem * 24.)
                .max_w_full()
                .v_flex()
                .gap_2()
                .children(
                    toasts
                        .iter()
                        .map(|(id, spec, ratio)| self.card(*id, spec, *ratio, cx)),
                ),
        )
        .with_priority(OVERLAY_PRIORITY)
    }
}
