use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    div, AnyWindowHandle, App, AppContext, Context, Entity, IntoElement, Render, TestAppContext,
    Window, WindowOptions,
};
use vaio_core::{
    domain::job::{JobId, JobState},
    i18n::{tr, tr_fmt, Language, Text},
    ports::events::JobEvent,
};
use vaio_desktop::{
    quit_guard::{
        closing_last_window_quits, quit_decision, register_quit_action, should_open_on_reopen,
        QuitDecision,
    },
    state::AppState,
};

#[test]
fn no_running_jobs_quits_now() {
    assert_eq!(quit_decision(0), QuitDecision::QuitNow);
}

#[test]
fn running_jobs_ask_first_with_the_count() {
    assert_eq!(quit_decision(3), QuitDecision::AskFirst { running: 3 });
}

#[cfg(target_os = "macos")]
#[test]
fn closing_the_last_window_does_not_quit_on_macos() {
    assert!(!closing_last_window_quits());
}

#[cfg(not(target_os = "macos"))]
#[test]
fn closing_the_last_window_quits_elsewhere() {
    assert!(closing_last_window_quits());
}

struct Content;

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn open_window(cx: &mut App) -> Option<AnyWindowHandle> {
    Some(
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Content))
            .unwrap()
            .0,
    )
}

fn open(
    cx: &mut TestAppContext,
    jobs: &[JobState],
) -> (AnyWindowHandle, Entity<AppState>, tokio::runtime::Runtime) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (window, state) = cx.update(|cx| {
        gpui_kit::init(cx);
        let (_, receiver) = tokio::sync::mpsc::unbounded_channel();
        let state = cx.new(|_| {
            let mut state = AppState::new(runtime.handle().clone(), None, receiver);
            for (index, &job) in jobs.iter().enumerate() {
                state.apply_event(JobEvent::StateChanged(JobId(index as i64 + 1), job));
            }
            state
        });
        // The headless platform's quit method is a no-op. Run GPUI's shutdown routine instead.
        register_quit_action(
            state.clone(),
            open_window,
            || Language::English,
            |cx| cx.defer(App::shutdown),
            cx,
        );
        (open_window(cx).unwrap(), state)
    });
    (window, state, runtime)
}

fn request_quit(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.press("secondary-q", cx))
        .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn quit_action_quits_when_nothing_runs(cx: &mut TestAppContext) {
    let (window, _, _runtime) = open(cx, &[]);
    request_quit(cx, window);
    cx.update(|cx| assert!(cx.windows().is_empty()));
}

#[gpui_kit::test]
fn quit_action_with_a_running_export_opens_the_question_and_does_not_quit(cx: &mut TestAppContext) {
    let (window, _, _runtime) = open(cx, &[JobState::Running]);
    request_quit(cx, window);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("modal-title").label(),
            Some("1 export is not finished")
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn answering_stay_keeps_the_app_and_the_export_running(cx: &mut TestAppContext) {
    let (window, state, _runtime) = open(cx, &[JobState::Running]);
    request_quit(cx, window);
    cx.update_window(window, |_, window, cx| window.click("keep-exporting", cx))
        .unwrap();
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("modal-title").is_none());
        assert_eq!(state.read(cx).jobs()[0].state(), Some(JobState::Running));
    })
    .unwrap();
}

#[gpui_kit::test]
fn answering_quit_anyway_quits(cx: &mut TestAppContext) {
    let (window, _, _runtime) = open(cx, &[JobState::Running, JobState::Queued]);
    request_quit(cx, window);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("modal-title").label(),
            Some("2 exports are not finished")
        );
        window.click("quit-anyway", cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update(|cx| assert!(cx.windows().is_empty()));
}

#[test]
fn reopen_opens_a_window_when_none_is_open() {
    assert!(should_open_on_reopen(0));
}

#[test]
fn reopen_does_not_open_a_second_window_when_one_is_open() {
    assert!(!should_open_on_reopen(1));
}

#[test]
fn every_quit_text_has_both_language_texts() {
    for (key, english, vietnamese) in [
        (Text::QuitMenu, "Quit", "Thoát"),
        (
            Text::QuitOneExport,
            "{0} export is not finished",
            "{0} lượt xuất chưa hoàn tất",
        ),
        (
            Text::QuitMultipleExports,
            "{0} exports are not finished",
            "{0} lượt xuất chưa hoàn tất",
        ),
        (Text::QuitKeepExporting, "Keep exporting", "Tiếp tục xuất"),
        (Text::QuitAnyway, "Quit anyway", "Vẫn thoát"),
    ] {
        assert!(Text::ALL.contains(&key));
        assert_eq!(tr(Language::English, key), english);
        assert_eq!(tr(Language::Vietnamese, key), vietnamese);
    }
    assert_eq!(
        tr_fmt(Language::Vietnamese, Text::QuitMultipleExports, &["2"]),
        "2 lượt xuất chưa hoàn tất"
    );
}

#[gpui_kit::test]
fn quit_dialog_buttons_share_the_footer_and_are_tall(cx: &mut TestAppContext) {
    let (window, _, _runtime) = open(cx, &[JobState::Running]);
    request_quit(cx, window);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let stay = window.find("keep-exporting").bounds();
        let quit = window.find("quit-anyway").bounds();
        let difference = f32::from(stay.size.width - quit.size.width).abs();
        assert!(difference <= 1., "{stay:?} {quit:?}");
        assert!(f32::from(stay.size.height) >= 44., "{stay:?}");
    })
    .unwrap();
}
