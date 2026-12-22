//! Brings the app forward when a later copy asks the running one to show itself.
//!
//! What the locked GPUI version does on each system when a window is activated:
//! macOS orders it to the front, Windows also restores a minimised one, X11 asks the window
//! manager to make it active. On Wayland GPUI asks the compositor for its own activation token
//! and takes none from outside, so the compositor may only mark the window as asking for
//! attention.

use gpui_kit::{AnyWindowHandle, App, Global};
use tokio::sync::mpsc::UnboundedReceiver;

/// Opens the main window, or does nothing while the app data is not open yet.
pub type OpenMainWindow = fn(&mut App) -> Option<AnyWindowHandle>;

/// Raises the app for every request of `requests`, on the UI thread. Each request carries the
/// activation token of the copy that sent it, when it had one.
pub fn serve(mut requests: UnboundedReceiver<Option<String>>, open: OpenMainWindow, cx: &mut App) {
    cx.set_global(Opener(open));
    cx.spawn(async move |cx| {
        while let Some(activation_token) = requests.recv().await {
            cx.update(|cx| raise(activation_token, cx));
        }
    })
    .detach();
}

/// Puts the app in front of the other apps with its front window focused, which may be the
/// splash or the start-up error. With no window left, the main window is opened again.
///
/// The token is not used: GPUI has no way to activate an open window with it.
pub fn raise(_activation_token: Option<String>, cx: &mut App) {
    let front = cx
        .active_window()
        .or_else(|| cx.window_stack()?.first().copied())
        .or_else(|| cx.windows().first().copied());
    let opener = cx.try_global::<Opener>().map(|opener| opener.0);
    let Some(window) = front.or_else(|| opener.and_then(|open| open(cx))) else {
        return;
    };
    // macOS keeps an app in the background, or hidden, until the app itself is activated.
    cx.activate(true);
    let _ = window.update(cx, |_, window, _| window.activate_window());
}

struct Opener(OpenMainWindow);

impl Global for Opener {}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext, Empty, TestAppContext, WindowOptions};
    use tokio::sync::mpsc;

    fn open_unfocused(cx: &mut App) -> Option<AnyWindowHandle> {
        let options = WindowOptions {
            focus: false,
            ..Default::default()
        };
        cx.open_window(options, |_, cx| cx.new(|_| Empty))
            .ok()
            .map(Into::into)
    }

    fn serving(cx: &mut TestAppContext) -> mpsc::UnboundedSender<Option<String>> {
        let (sender, requests) = mpsc::unbounded_channel();
        cx.update(|cx| serve(requests, open_unfocused, cx));
        sender
    }

    #[gpui_kit::test]
    fn raise_with_no_window_opens_the_main_window(cx: &mut TestAppContext) {
        let _sender = serving(cx);

        cx.update(|cx| raise(None, cx));
        cx.run_until_parked();

        cx.update(|cx| {
            assert_eq!(cx.windows().len(), 1);
            assert_eq!(cx.active_window(), Some(cx.windows()[0]));
        });
    }

    #[gpui_kit::test]
    fn raise_with_a_window_does_not_open_another(cx: &mut TestAppContext) {
        let _sender = serving(cx);
        let window = cx.update(|cx| open_unfocused(cx).expect("a test window"));
        cx.update(|cx| assert_eq!(cx.active_window(), None));

        cx.update(|cx| raise(None, cx));
        cx.run_until_parked();

        cx.update(|cx| {
            assert_eq!(cx.windows(), vec![window]);
            assert_eq!(cx.active_window(), Some(window));
        });
    }

    #[gpui_kit::test]
    fn a_request_of_a_later_copy_raises_the_app(cx: &mut TestAppContext) {
        let sender = serving(cx);
        cx.run_until_parked();

        sender.send(None).expect("the app still listens");
        cx.run_until_parked();

        cx.update(|cx| assert_eq!(cx.windows().len(), 1));
    }
}
