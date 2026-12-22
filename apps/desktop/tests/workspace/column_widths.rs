//! The columns keep their own widths when the window crosses the strip breakpoint.
use super::*;
use gpui_kit::VisualTestContext;

/// The widths of the preview and the inspector, and of the source column when it is one.
fn widths(visual: &mut VisualTestContext) -> Vec<(&'static str, f32)> {
    // Panel sizes are measured on one frame and applied on the next.
    for _ in 0..3 {
        visual.update(|window, cx| window.render_frame(cx));
        visual.run_until_parked();
    }
    visual.update(|window, _| {
        [
            "workspace-sources",
            "workspace-preview",
            "workspace-inspector",
        ]
        .map(|id| (id, f32::from(window.find(id).bounds().size.width)))
        .to_vec()
    })
}

fn assert_same(actual: &[(&str, f32)], expected: &[(&str, f32)], step: &str) {
    for ((id, actual), (_, expected)) in actual.iter().zip(expected) {
        assert!(
            (actual - expected).abs() <= 1.,
            "{step}: {id} is {actual} px wide, expected {expected} px"
        );
    }
}

fn opened(cx: &mut TestAppContext, width: f32, height: f32) -> VisualTestContext {
    let (handle, _, _, _) = open_with_state(cx, Language::English, None, width, height);
    VisualTestContext::from_window(handle, cx)
}

#[gpui_kit::test]
fn columns_have_their_normal_widths_after_narrowing_the_window(cx: &mut TestAppContext) {
    let normal = widths(&mut opened(cx, 960., 600.));
    let mut visual = opened(cx, 1280., 800.);
    widths(&mut visual);

    visual.simulate_resize(size(px(960.), px(600.)));

    assert_same(&widths(&mut visual), &normal, "wide -> narrow");
}

#[gpui_kit::test]
fn columns_have_their_normal_widths_after_wide_narrow_wide(cx: &mut TestAppContext) {
    let mut visual = opened(cx, 1280., 800.);
    let normal = widths(&mut visual);

    visual.simulate_resize(size(px(960.), px(600.)));
    widths(&mut visual);
    visual.simulate_resize(size(px(1280.), px(800.)));

    assert_same(&widths(&mut visual), &normal, "wide -> narrow -> wide");
}
