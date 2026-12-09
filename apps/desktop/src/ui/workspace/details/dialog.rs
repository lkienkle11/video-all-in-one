use super::{container_name, file_size, frame_rate, resolution};
use crate::ui::modal::{open_modal, ModalAction};
use gpui_kit::{
    component::StyledExt, div, prelude::*, App, ClipboardItem, IntoElement, RenderOnce,
    SharedString, TestSupportExt, Window,
};
use std::path::Path;
use vaio_core::{
    domain::{
        media::{AudioStream, MediaInfo},
        time::TimeUnit,
    },
    i18n::{tr, tr_fmt, Language, Text},
};

type Row = (SharedString, String);

#[derive(Clone)]
struct Section {
    title: &'static str,
    rows: Vec<Row>,
}

impl Section {
    fn new(language: Language, title: Text) -> Self {
        Self {
            title: tr(language, title),
            rows: Vec::new(),
        }
    }

    fn add(&mut self, id: &'static str, language: Language, key: Text, value: String) {
        if !value.is_empty() {
            self.rows
                .push((id.into(), tr_fmt(language, key, &[&value])));
        }
    }
}

fn sections(path: &Path, info: &MediaInfo, language: Language, unit: TimeUnit) -> [Section; 3] {
    let mut file = Section::new(language, Text::DetailsFile);
    file.add(
        "details-name",
        language,
        Text::DetailsName,
        super::super::file_name(path),
    );
    if let Some(folder) = path.parent() {
        file.add(
            "details-folder",
            language,
            Text::DetailsFolder,
            folder.display().to_string(),
        );
    }
    if let Some(size) = file_size(info) {
        file.add("details-size", language, Text::DetailsSize, size);
    }
    file.add(
        "details-format",
        language,
        Text::InspectorContainer,
        container_name(&info.container, path),
    );

    let mut video = Section::new(language, Text::DetailsVideo);
    if let Some(stream) = &info.video {
        video.add(
            "details-codec",
            language,
            Text::DetailsCodec,
            stream.codec.trim().to_ascii_uppercase(),
        );
        if let Some(size) = resolution(stream) {
            video.add("details-resolution", language, Text::InspectorVideo, size);
        }
        if let Some(rate) = frame_rate(stream, language) {
            video.add("details-frame-rate", language, Text::DetailsFrameRate, rate);
        }
    }
    if let Some(rate) = info.bit_rate.filter(|rate| *rate > 0) {
        video.add(
            "details-bit-rate",
            language,
            Text::DetailsBitRate,
            rate.to_string(),
        );
    }
    video.add(
        "details-duration",
        language,
        Text::DetailsDuration,
        info.duration.format(unit),
    );

    let mut audio = Section::new(language, Text::DetailsAudio);
    if info.audio.is_empty() {
        audio.rows.push((
            "details-no-audio".into(),
            tr(language, Text::DetailsNoAudio).into(),
        ));
    } else {
        audio
            .rows
            .extend(info.audio.iter().enumerate().map(|(index, track)| {
                let number = index + 1;
                let description = audio_description(track, language);
                let text = if description.is_empty() {
                    tr_fmt(language, Text::DetailsTrack, &[&number.to_string()])
                } else {
                    format!("{number}. {description}")
                };
                (format!("details-audio-{number}").into(), text)
            }));
    }
    [file, video, audio]
}

fn audio_description(track: &AudioStream, language: Language) -> String {
    let mut values = Vec::new();
    if !track.codec.trim().is_empty() {
        values.push(track.codec.trim().to_ascii_uppercase());
    }
    match track.channels {
        0 => {}
        1 => values.push(tr(language, Text::DetailsMono).into()),
        2 => values.push(tr(language, Text::DetailsStereo).into()),
        6 => values.push("5.1".into()),
        count => values.push(tr_fmt(
            language,
            Text::DetailsChannels,
            &[&count.to_string()],
        )),
    }
    if let Some(rate) = track.sample_rate.filter(|rate| *rate > 0) {
        values.push(tr_fmt(language, Text::DetailsHertz, &[&rate.to_string()]));
    }
    values.join(" · ")
}

/// The localized details to copy, with exact duration and the raw probe container.
pub fn full_text(path: &Path, info: &MediaInfo, language: Language) -> String {
    let mut sections = sections(path, info, language, TimeUnit::Milliseconds);
    if !container_name(&info.container, path).eq_ignore_ascii_case(info.container.trim()) {
        sections[0].add(
            "details-raw-format",
            language,
            Text::DetailsRawFormat,
            info.container.trim().to_owned(),
        );
    }
    sections
        .into_iter()
        .filter(|section| !section.rows.is_empty())
        .map(|section| {
            let mut lines = vec![section.title.to_owned()];
            lines.extend(section.rows.into_iter().map(|(_, text)| text));
            lines.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[derive(Clone, IntoElement)]
struct Body([Section; 3]);

impl RenderOnce for Body {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id("details-body")
            .v_flex()
            .gap_3()
            .max_h(window.viewport_size().height * 0.55)
            .overflow_y_scroll()
            .children(
                self.0
                    .into_iter()
                    .filter(|section| !section.rows.is_empty())
                    .map(|section| {
                        div()
                            .v_flex()
                            .flex_shrink_0()
                            .gap_1()
                            .child(div().font_semibold().child(section.title))
                            .children(section.rows.into_iter().map(|(id, text)| {
                                div()
                                    .id(id)
                                    .test_support()
                                    .min_w_0()
                                    .aria_label(text.clone())
                                    .text_sm()
                                    .child(text)
                            }))
                    }),
            )
    }
}

pub(super) fn open(
    path: &Path,
    info: &MediaInfo,
    language: Language,
    unit: TimeUnit,
    window: &mut Window,
    cx: &mut App,
) {
    let text = full_text(path, info, language);
    open_modal(
        window,
        cx,
        tr(language, Text::DetailsTitle).into(),
        Body(sections(path, info, language, unit)),
        vec![
            ModalAction::new(
                "details-copy",
                tr(language, Text::QueueCopyDetails),
                move |_, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    false
                },
            ),
            ModalAction::new("details-close", tr(language, Text::Close), |_, _| true),
        ],
    );
}
