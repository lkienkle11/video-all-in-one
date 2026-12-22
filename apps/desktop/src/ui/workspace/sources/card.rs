//! One listed video: thumbnail, duration badge, two-line name, cut count, and remove button.
use super::super::WorkspaceView;
use super::thumb_time;
use crate::ui::icons::AppIcon;
use crate::ui::workspace::file_name;
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Selectable, StyledExt,
    },
    div, img,
    prelude::*,
    px, rgba, white, Context, IntoElement, ObjectFit, Pixels, SharedString, TestSupportExt,
};
use std::path::PathBuf;
use vaio_core::{
    domain::time::{TimeMs, TimeUnit},
    i18n::{tr, tr_fmt, Language, Text},
};

const CARD_THUMB_WIDTH: u32 = 160;

pub(super) struct CardItem {
    pub path: PathBuf,
    pub duration: TimeMs,
    pub has_video: bool,
    pub cut_count: usize,
    pub selected: bool,
}

fn cuts_text(language: Language, count: usize) -> String {
    match count {
        0 => tr(language, Text::SourceCutsNone).to_owned(),
        1 => tr(language, Text::SourceCutsOne).to_owned(),
        n => tr_fmt(language, Text::SourceCutsMany, &[&n.to_string()]),
    }
}

pub(super) fn render(
    view: &WorkspaceView,
    item: CardItem,
    strip: bool,
    unit: TimeUnit,
    rem: Pixels,
    cx: &mut Context<WorkspaceView>,
) -> impl IntoElement {
    let language: Language = view.language(cx);
    let CardItem {
        path,
        duration: length,
        has_video,
        cut_count,
        selected,
    } = item;
    let path_display = path.display();
    let name = file_name(&path);
    let duration = length.format(unit);
    let cuts = cuts_text(language, cut_count);
    let title = format!("{name} · {duration}");
    let frame = if has_video {
        let at = thumb_time(length);
        view.thumbnails.update(cx, |thumbs, cx| {
            thumbs.request(&path, at, CARD_THUMB_WIDTH, cx)
        })
    } else {
        None
    };

    let thumb_visual = match frame {
        Some(frame_path) => div()
            .id(SharedString::from(format!("source-frame:{path_display}")))
            .test_support()
            .size_full()
            .child(img(frame_path).size_full().object_fit(ObjectFit::Cover)),
        None => div()
            .id(SharedString::from(format!(
                "source-placeholder:{path_display}"
            )))
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(cx.theme().muted_foreground)
            .child(AppIcon::Play.icon().size(px(16.))),
    };

    let thumb = div()
        .relative()
        .w(px(72.))
        .h(px(45.))
        .rounded(px(6.))
        .overflow_hidden()
        .flex_shrink_0()
        .bg(cx.theme().muted)
        .child(thumb_visual)
        .child(
            div()
                .id(SharedString::from(format!(
                    "source-duration:{path_display}"
                )))
                .test_support()
                .aria_label(duration.clone())
                .absolute()
                .right(px(3.))
                .bottom(px(3.))
                .bg(rgba(0x0000_00cc))
                .text_color(white())
                .rounded(px(3.))
                .px(px(4.))
                .py(px(1.))
                .text_size(px(10.))
                .font_semibold()
                .child(duration),
        );

    let meta = div()
        .v_flex()
        .flex_1()
        .min_w_0()
        .items_start()
        .gap_0p5()
        .child(
            div()
                .id(SharedString::from(format!("source-name:{path_display}")))
                .test_support()
                .aria_label(name.clone())
                .w_full()
                .min_w_0()
                .text_size(px(13.))
                .font_medium()
                .line_height(gpui_kit::relative(1.25))
                .line_clamp(2)
                .whitespace_normal()
                .text_left()
                .text_color(cx.theme().foreground)
                .child(name.clone()),
        )
        .child(
            div()
                .id(SharedString::from(format!("source-cuts:{path_display}")))
                .test_support()
                .aria_label(cuts.clone())
                .w_full()
                .min_w_0()
                .text_size(px(12.))
                .text_left()
                .truncate()
                .text_color(cx.theme().muted_foreground)
                .child(cuts),
        );

    let select_path = path.clone();
    let mut card = Button::new(SharedString::from(format!("source:{path_display}")))
        .ghost()
        .flex_1()
        .min_w_0()
        .h_auto()
        .p_1()
        .rounded(px(10.))
        .accessibility_label(title.clone())
        .tooltip(title)
        .selected(selected)
        .on_click(cx.listener(move |view, _, window, cx| {
            view.select_source(select_path.clone(), window, cx)
        }))
        .child(
            div()
                .h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .justify_start()
                .gap(rem * 0.6)
                .child(thumb)
                .child(meta),
        );

    let focus = view.source_focus.get(&path);
    if let Some(focus) = focus {
        card = card.track_focus(&focus.card);
    }

    let remove_label = tr_fmt(language, Text::SourceRemoveLabel, &[&name]);
    let mut cross = Button::new(SharedString::from(format!("source-remove:{path_display}")))
        .ghost()
        .icon(AppIcon::X.icon())
        .size(rem * 1.9)
        .flex_shrink_0()
        .accessibility_label(remove_label.clone())
        .tooltip(remove_label)
        .on_click(cx.listener(move |view, _, window, cx| {
            view.open_remove_dialog(path.clone(), window, cx)
        }));
    if let Some(focus) = focus {
        cross = cross.track_focus(&focus.cross);
    }

    div()
        .h_flex()
        .items_start()
        .flex_none()
        .rounded(px(10.))
        .border_1()
        .when(strip, |this| this.w(rem * 15.5))
        .when(!strip, |this| this.w_full().min_w_0())
        .when(selected, |this| {
            this.border_color(cx.theme().accent)
                .bg(cx.theme().accent.opacity(0.12))
        })
        .when(!selected, |this| {
            this.border_color(gpui_kit::transparent_black())
                .bg(cx.theme().background)
        })
        .child(card)
        .child(
            div()
                .flex_shrink_0()
                .pt(rem * 0.25)
                .pr(rem * 0.25)
                .child(cross),
        )
}
