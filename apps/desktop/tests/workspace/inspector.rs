//! The restyled inspector: segment lengths, the set-from-preview buttons, the export button.
use super::*;
use gpui_kit::AnyWindowHandle;
use vaio_core::{
    domain::{
        media::MediaInfo,
        time::{TimeMs, TimeUnit},
    },
    draft::list::Edge,
};

const DURATION: TimeMs = TimeMs(600_000);
const LONG_NAME: &str =
    "Buổi họp dự án quý IV năm 2026 có phụ đề tiếng Việt và tiếng Anh đầy đủ.mp4";

/// Lists a long-named source without reading a file and cuts `cuts` (start, end) seconds in it.
fn open_cut(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    cuts: &[(u64, u64)],
) -> AnyWindowHandle {
    cx.executor().allow_parking();
    let (window, _view, state, _) = open_with_state(cx, Language::Vietnamese, None, width, height);
    let path = directory("inspector").join(LONG_NAME);
    cx.update(|cx| {
        state.update(cx, |state, cx| {
            let info = MediaInfo {
                duration: DURATION,
                container: "mov,mp4,m4a,3gp,3g2,mj2".to_owned(),
                file_size: None,
                bit_rate: None,
                video: None,
                audio: Vec::new(),
                subtitles: Vec::new(),
            };
            state.add_source(path.clone(), info, cx);
            state.edit_draft(&path, cx, |draft| {
                let unit = TimeUnit::Seconds;
                for &(start, end) in cuts {
                    let id = draft
                        .times
                        .add_at(TimeMs(start * 1_000), DURATION, unit)
                        .unwrap();
                    draft
                        .times
                        .take_position(id, Edge::End, TimeMs(end * 1_000), DURATION, unit)
                        .unwrap();
                }
            });
        })
    });
    cx.run_until_parked();
    window
}

#[gpui_kit::test]
async fn segment_row_shows_its_length(cx: &mut TestAppContext) {
    let handle = open_cut(cx, (1200., 800.), &[(10, 30)]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let length = window.find("segment-1-length");
        assert!(length.visible());
        assert_eq!(length.label(), Some("20 giây"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn set_start_and_end_buttons_have_distinct_labels(cx: &mut TestAppContext) {
    let handle = open_cut(cx, (1200., 800.), &[(10, 30)]);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("segment-1-start-preview").label(),
            Some("Lấy đầu từ bản xem")
        );
        assert_eq!(
            window.find("segment-1-end-preview").label(),
            Some("Lấy cuối từ bản xem")
        );
    })
    .unwrap();
}

/// The export button is pinned under the scroll area, on both tabs, however many cuts exist.
#[gpui_kit::test]
async fn export_button_stays_visible_at_960x600(cx: &mut TestAppContext) {
    let size = (MIN_WINDOW_WIDTH_PX, MIN_WINDOW_HEIGHT_PX);
    let handle = open_cut(cx, size, &[(10, 30), (40, 60), (70, 90), (100, 120)]);
    for tab in [0usize, 1] {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.within("details-tabs").click(tab, cx);
            window.render_frame(cx);
            let inspector = window.find("workspace-inspector").bounds();
            let content = window.find("inspector-content").bounds();
            let button = window.find("export-button");
            assert!(button.visible(), "tab {tab}");
            let bounds = button.bounds();
            assert!(
                bounds.top() >= content.bottom()
                    && bounds.bottom() <= inspector.bottom()
                    && bounds.bottom() <= px(MIN_WINDOW_HEIGHT_PX)
                    && bounds.left() >= inspector.left()
                    && bounds.right() <= inspector.right(),
                "tab {tab}: button={bounds:?} content={content:?} inspector={inspector:?}"
            );
        })
        .unwrap();
        cx.run_until_parked();
    }
}
