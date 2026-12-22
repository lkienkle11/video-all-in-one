//! One listed video: the button that selects it and the button that removes it from the list.
use super::super::WorkspaceView;
use crate::state::Source;
use crate::ui::icons::AppIcon;
use crate::ui::workspace::file_name;
use gpui_kit::{
    component::{button::Button, Selectable, StyledExt},
    div,
    prelude::*,
    Context, IntoElement, SharedString,
};
use vaio_core::{
    domain::time::TimeUnit,
    i18n::{tr_fmt, Language, Text},
};

pub(super) fn render(
    view: &WorkspaceView,
    index: usize,
    source: &Source,
    selected: bool,
    rail: bool,
    unit: TimeUnit,
    cx: &Context<WorkspaceView>,
) -> impl IntoElement {
    let language: Language = view.language(cx);
    let path = source.path().to_owned();
    let name = file_name(&path);
    let title = format!("{} · {}", name, source.info().duration.format(unit));
    let visible_label = if rail {
        format!("{}", index + 1)
    } else {
        title.clone()
    };
    let select_path = path.clone();
    let mut card = Button::new(SharedString::from(format!("source:{}", path.display())))
        .flex_1()
        .min_w_0()
        .label(visible_label)
        .accessibility_label(title.clone())
        .tooltip(title)
        .selected(selected)
        .on_click(cx.listener(move |view, _, window, cx| {
            view.select_source(select_path.clone(), window, cx)
        }));
    let focus = view.source_focus.get(&path);
    if let Some(focus) = focus {
        card = card.track_focus(&focus.card);
    }
    let remove_label = tr_fmt(language, Text::SourceRemoveLabel, &[&name]);
    let mut cross = Button::new(SharedString::from(format!(
        "source-remove:{}",
        path.display()
    )))
    .icon(AppIcon::X.icon())
    .flex_shrink_0()
    .accessibility_label(remove_label.clone())
    .tooltip(remove_label)
    .on_click(
        cx.listener(move |view, _, window, cx| view.open_remove_dialog(path.clone(), window, cx)),
    );
    if let Some(focus) = focus {
        cross = cross.track_focus(&focus.cross);
    }
    div()
        .h_flex()
        .w_full()
        .min_w_0()
        .gap_1()
        .child(card)
        .child(cross)
}
