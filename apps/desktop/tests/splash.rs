use gpui_kit::test::TestWindowExt;
use gpui_kit::{px, size, AppContext, Bounds, TestAppContext, WindowKind};
use std::time::Duration;
use vaio_core::i18n::Language;
use vaio_desktop::splash::{close_after_minimum, open_splash, splash_options};
use vaio_platform::channel::Channel;

#[test]
fn the_splash_window_has_no_title_bar_and_cannot_be_resized() {
    let options = splash_options(Bounds::new(Default::default(), size(px(420.), px(240.))));
    assert!(options.titlebar.is_none());
    assert!(!options.is_resizable);
    assert!(!options.is_minimizable);
    assert!(matches!(options.kind, WindowKind::PopUp));
}

#[gpui_kit::test]
fn splash_shows_the_product_name_the_version_and_a_status(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::English)))
        .expect("the splash opens");
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("splash-title").label(),
            Some("Video All-in-One")
        );
        assert_eq!(
            window.find("splash-version").label(),
            Some(concat!("Version ", env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(window.find("splash-status").label(), Some("Starting…"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn splash_text_falls_back_to_english_when_no_language_is_saved(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, None))
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("splash-status").label(), Some("Starting…"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn splash_text_is_vietnamese_when_the_saved_language_is_vietnamese(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::Vietnamese)))
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("splash-status").label(),
            Some("Đang khởi động…")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn the_splash_stays_for_the_whole_second_then_closes(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::English)))
        .unwrap();
    // The app was ready after 300 ms, so 700 ms are left.
    cx.update(|cx| close_after_minimum(cx, handle, Duration::from_millis(300)));
    cx.executor().advance_clock(Duration::from_millis(690));
    cx.run_until_parked();
    assert!(
        cx.update(|cx| cx.windows().contains(&handle)),
        "closed too early"
    );
    cx.executor().advance_clock(Duration::from_millis(20));
    cx.run_until_parked();
    assert!(
        cx.update(|cx| !cx.windows().contains(&handle)),
        "still open after the minimum"
    );
}

#[gpui_kit::test]
fn a_slow_start_closes_the_splash_at_once(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let handle = cx
        .update(|cx| open_splash(cx, Channel::Production, Some(Language::English)))
        .unwrap();
    cx.update(|cx| close_after_minimum(cx, handle, Duration::from_secs(3)));
    cx.run_until_parked();
    assert!(cx.update(|cx| !cx.windows().contains(&handle)));
}
