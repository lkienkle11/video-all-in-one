//! The selected video's summary and details dialog.

mod dialog;

pub use dialog::full_text;

use super::{export_panel::ExportPanel, layout::Layout, segments::DetailsTab, WorkspaceView};
use crate::{state::Source, ui::settings::label};
use gpui_kit::{
    component::{
        button::Button,
        tab::{Tab, TabBar},
        ActiveTheme, Sizable, StyledExt,
    },
    div,
    prelude::*,
    Context, FocusHandle, IntoElement, TestSupportExt, Window,
};
use std::path::Path;
use vaio_core::{
    domain::{
        media::{MediaInfo, VideoStream},
        time::TimeUnit,
    },
    i18n::{tr, tr_fmt, Language, Text},
};

/// The facts used to choose and edit a video, using the default time unit.
pub fn summary(info: &MediaInfo, language: Language) -> Vec<String> {
    summary_in(info, language, TimeUnit::Seconds, true)
}

fn summary_in(
    info: &MediaInfo,
    language: Language,
    unit: TimeUnit,
    include_secondary: bool,
) -> Vec<String> {
    let mut lines = vec![info.duration.format(unit)];
    if let Some(video) = &info.video {
        lines.extend(resolution(video));
        if include_secondary {
            lines.extend(frame_rate(video, language));
        }
    }
    if include_secondary {
        lines.extend(file_size(info));
    }
    match info.audio.len() {
        0 => lines.push(tr(language, Text::DetailsNoAudio).into()),
        1 => {}
        count => lines.push(tr_fmt(
            language,
            Text::DetailsAudioCount,
            &[&count.to_string()],
        )),
    }
    lines
}

/// Picks one readable name for the detected container, using a matching extension for aliases.
pub fn container_name(format_name: &str, path: &Path) -> String {
    let mut formats = format_name.split(',').map(str::trim);
    let primary = formats.next().unwrap_or_default();
    let extension = path.extension().and_then(|extension| extension.to_str());
    let format = extension
        .filter(|extension| formats.any(|alias| alias.eq_ignore_ascii_case(extension)))
        .unwrap_or(primary);
    match format.to_ascii_lowercase().as_str() {
        "mov" => "QuickTime".into(),
        "matroska" => "Matroska".into(),
        "webm" => "WebM".into(),
        "mpegts" => "MPEG-TS".into(),
        "asf" => "ASF".into(),
        _ => format.to_ascii_uppercase(),
    }
}

fn resolution(video: &VideoStream) -> Option<String> {
    (video.width > 0 && video.height > 0).then(|| format!("{} × {}", video.width, video.height))
}

fn frame_rate(video: &VideoStream, language: Language) -> Option<String> {
    let (numerator, denominator) = video.frame_rate?;
    if numerator == 0 || denominator == 0 {
        return None;
    }
    let rate = f64::from(numerator) / f64::from(denominator);
    let decimal = format!("{rate:.2}");
    let value = if rate < 0.01 {
        format!("{rate:.2e}")
    } else {
        decimal
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    };
    Some(tr_fmt(language, Text::DetailsFps, &[&value]))
}

fn file_size(info: &MediaInfo) -> Option<String> {
    let bytes = info.file_size.filter(|bytes| *bytes > 0)?;
    let (divisor, unit) = match bytes {
        0..1_000 => return Some(format!("{bytes}\u{a0}B")),
        1_000..1_000_000 => (1_000., "kB"),
        1_000_000..1_000_000_000 => (1_000_000., "MB"),
        _ => (1_000_000_000., "GB"),
    };
    Some(format!("{:.1}\u{a0}{unit}", bytes as f64 / divisor))
}

/// Moves focus to the nearest mounted focusable ancestor when a focused element unmounts.
pub(super) fn restore_focus_on_loss(
    window: &mut Window,
    cx: &mut Context<WorkspaceView>,
) -> gpui_kit::Subscription {
    cx.on_focus_lost(window, |view, window, cx| {
        let target = window
            .focus_lost_restore_target(cx)
            .unwrap_or_else(|| view.focus.clone());
        target.focus(window, cx);
    })
}

pub(super) fn render(
    view: &WorkspaceView,
    layout: Layout,
    window: &mut Window,
    cx: &mut Context<WorkspaceView>,
) -> impl IntoElement {
    let focus = window
        .use_keyed_state("details-open-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let settings = view.settings.read(cx);
    let language = settings.language();
    let unit = settings.time_unit();
    let tabbed = layout.details_tabs;
    let was_tabbed = window.use_keyed_state("details-was-tabbed", cx, |_, _| tabbed);
    let inspector_focus = window
        .use_keyed_state("details-inspector-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let segments_focus = window
        .use_keyed_state("details-segments-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let export_focus = window
        .use_keyed_state("details-export-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let entering_tabs = !*was_tabbed.read(cx) && tabbed;
    if *was_tabbed.read(cx) != tabbed {
        was_tabbed.update(cx, |state, _| *state = tabbed);
    }
    if entering_tabs {
        if export_focus.contains_focused(window, cx) {
            view.editor.update(cx, |editor, _| {
                editor.select_tab_silent(DetailsTab::Export);
                editor.reveal_scroll().request_focus_reveal();
            });
        } else if segments_focus.contains_focused(window, cx) {
            view.editor.update(cx, |editor, _| {
                editor.select_tab_silent(DetailsTab::Segments);
                editor.reveal_scroll().request_focus_reveal();
            });
        }
    }
    let scroll = view.editor.read(cx).reveal_scroll();
    let active_tab = view.editor.read(cx).active_tab();
    let source = view.state.read(cx).selected();
    div()
        .when(entering_tabs, |this| {
            this.on_children_prepainted(move |_, _, _| scroll.clear_focus_reveal())
        })
        .id("workspace-inspector")
        .test_support()
        .v_flex()
        .size_full()
        .min_w_0()
        .child(match source {
            Some(source) => {
                render_summary(source, language, unit, !tabbed, focus).into_any_element()
            }
            None => label("inspector-title", tr(language, Text::InspectorTitle))
                .min_w_0()
                .px_3()
                .py_1()
                .font_semibold()
                .into_any_element(),
        })
        .when(tabbed, |this| {
            this.child(
                div().px_3().child(
                    TabBar::new("details-tabs")
                        .underline()
                        .small()
                        .selected_index(active_tab as usize)
                        .children([
                            Tab::new().label(tr(language, Text::SegmentsTitle)),
                            Tab::new().label(tr(language, Text::ExportTitle)),
                        ])
                        .on_click(cx.listener(|view, index, _, cx| {
                            let tab = if *index == 1 {
                                DetailsTab::Export
                            } else {
                                DetailsTab::Segments
                            };
                            view.editor
                                .update(cx, |editor, cx| editor.set_active_tab(tab, cx));
                            cx.notify();
                        })),
                ),
            )
        })
        .child(
            div()
                .id("inspector-content")
                .test_support()
                .track_focus(&inspector_focus)
                .flex_1()
                .min_h_0()
                .min_w_0()
                .overflow_y_scroll()
                .track_scroll(view.editor.read(cx).scroll_handle())
                .px_3()
                .py_1()
                .v_flex()
                .gap_1()
                .when(
                    source.is_none() && (!tabbed || active_tab == DetailsTab::Segments),
                    |this| {
                        this.child(
                            label("inspector-empty", tr(language, Text::InspectorEmpty)).min_w_0(),
                        )
                    },
                )
                .when(!tabbed || active_tab == DetailsTab::Segments, |this| {
                    this.child(
                        div()
                            .min_w_0()
                            .track_focus(&segments_focus)
                            .child(view.editor.clone()),
                    )
                })
                .when(!tabbed || active_tab == DetailsTab::Export, |this| {
                    this.child(
                        div()
                            .min_w_0()
                            .track_focus(&export_focus)
                            .child(view.export.clone()),
                    )
                }),
        )
        .child(
            div()
                .px_3()
                .py_1()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(ExportPanel::actions(view.export.clone())),
        )
}

fn render_summary(
    source: &Source,
    language: Language,
    unit: TimeUnit,
    include_secondary: bool,
    focus: FocusHandle,
) -> impl IntoElement {
    let path = source.path().to_owned();
    let info = source.info().clone();
    let lines = summary_in(&info, language, unit, include_secondary);
    div()
        .id("inspector-title")
        .test_support()
        .v_flex()
        .w_full()
        .min_w_0()
        .flex_shrink_0()
        .gap_1()
        .px_3()
        .py_1()
        .child(
            div()
                .id("inspector-streams")
                .test_support()
                .aria_label(lines.join("\n"))
                .w_full()
                .min_w_0()
                .text_sm()
                .child(lines.join(" · ")),
        )
        .child(
            Button::new("details-open")
                .label(tr(language, Text::DetailsOpen))
                .w_full()
                .min_w_0()
                .track_focus(&focus)
                .on_click(move |_, window, cx| {
                    // GPUI Kit buttons leave focus unchanged on mouse clicks. Give the
                    // modal a restoration target for both mouse and keyboard activation.
                    focus.focus(window, cx);
                    dialog::open(&path, &info, language, unit, window, cx);
                }),
        )
}
