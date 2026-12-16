use super::*;
use gpui_kit::{App, Window};
use std::{cell::Cell, rc::Rc};
use vaio_desktop::ui::toast::notify_actions;

#[gpui_kit::test]
fn an_action_toast_runs_its_action_and_closes(cx: &mut TestAppContext) {
    let harness = open(cx, Language::English);
    let ran = Rc::new(Cell::new(0));
    let counter = ran.clone();
    let id = cx
        .update_window(harness.handle, |_, window, cx| {
            notify_action(
                window,
                cx,
                ToastLevel::Info,
                "Saved",
                "The video is ready.",
                "Open folder",
                move |_, _| counter.set(counter.get() + 1),
            )
        })
        .unwrap();
    cx.run_until_parked();
    cx.update_window(harness.handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(element_id(id, "action")).label(),
            Some("Open folder")
        );
    })
    .unwrap();
    advance(cx, 9_000);
    assert_eq!(toast_count(cx, &harness), 1, "an action toast lasts 10 s");
    click_id(cx, &harness, element_id(id, "action"));
    assert_eq!(ran.get(), 1);
    assert_eq!(toast_count(cx, &harness), 0);
}

#[gpui_kit::test]
fn action_toast_shows_both_buttons(cx: &mut TestAppContext) {
    let harness = open(cx, Language::Vietnamese);
    let first = Rc::new(Cell::new(0));
    let second = Rc::new(Cell::new(0));
    let first_callback = first.clone();
    let second_callback = second.clone();
    let id = cx
        .update_window(harness.handle, |_, window, cx| {
            notify_actions(
                window,
                cx,
                ToastLevel::Error,
                "Không thể xuất video",
                "Không đủ dung lượng đĩa để xuất.",
                vec![
                    (
                        "Xem chi tiết".into(),
                        Rc::new(move |_: &mut Window, _: &mut App| {
                            first_callback.set(first_callback.get() + 1);
                        }) as Rc<dyn Fn(&mut Window, &mut App)>,
                    ),
                    (
                        "Chọn thư mục khác".into(),
                        Rc::new(move |_, _| second_callback.set(second_callback.get() + 1)),
                    ),
                ],
            )
        })
        .unwrap();
    for (part, text) in [
        ("action", "Xem chi tiết"),
        ("action-1", "Chọn thư mục khác"),
    ] {
        cx.update_window(harness.handle, |_, window, cx| {
            window.render_frame(cx);
            let button = window.find(element_id(id, part));
            assert!(button.visible());
            assert_eq!(button.label(), Some(text));
        })
        .unwrap();
    }
    click_id(cx, &harness, element_id(id, "action-1"));
    assert_eq!(first.get(), 0);
    assert_eq!(second.get(), 1);
    assert_eq!(toast_count(cx, &harness), 0);
}
