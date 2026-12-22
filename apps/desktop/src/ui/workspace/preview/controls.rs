//! The skip buttons and the audio failure notice of the preview.
use super::{worker::Command, PreviewView};
use crate::ui::{icons::AppIcon, settings::label};
use gpui_kit::{
    component::{button::Button, ActiveTheme, Disableable, Sizable, StyledExt},
    div,
    prelude::*,
    Context, IntoElement,
};
use vaio_core::{
    domain::time::TimeMs,
    i18n::{tr, Language, Text},
};

const SKIP_MS: u64 = 5_000;

/// Where a skip from `position` lands, kept inside the source.
fn skip_target(position: TimeMs, duration: TimeMs, forward: bool) -> TimeMs {
    let target = if forward {
        position.0.saturating_add(SKIP_MS)
    } else {
        position.0.saturating_sub(SKIP_MS)
    };
    TimeMs(target.min(duration.0))
}

impl PreviewView {
    pub(super) fn skip_button(
        &self,
        forward: bool,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (id, icon, text) = if forward {
            (
                "preview-skip-forward",
                AppIcon::SkipForward,
                Text::PreviewSkipForward,
            )
        } else {
            (
                "preview-skip-back",
                AppIcon::SkipBack,
                Text::PreviewSkipBack,
            )
        };
        let name = tr(language, text);
        Button::new(id)
            .small()
            .flex_none()
            .icon(icon.icon())
            .accessibility_label(name)
            .tooltip(name)
            .disabled(!self.is_ready())
            .on_click(cx.listener(move |view, _, window, cx| {
                let target = skip_target(view.position(), view.duration(), forward);
                view.seek_to(target, window, cx);
            }))
    }
    pub(super) fn audio_error(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .h_flex()
            .flex_wrap()
            .min_w_0()
            .items_center()
            .gap_2()
            .child(
                label(
                    "preview-audio-error",
                    tr(language, Text::PreviewAudioFailed),
                )
                .text_xs()
                .text_color(cx.theme().danger),
            )
            .child(
                Button::new("preview-audio-retry")
                    .small()
                    .flex_none()
                    .label(tr(language, Text::PreviewAudioRetry))
                    .on_click(cx.listener(|view, _, _, _| {
                        if let Some(commands) = &view.commands {
                            let _ = commands.send(Command::RetryAudio);
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_moves_five_seconds_and_clamps() {
        let end = TimeMs(60_000);
        assert_eq!(skip_target(TimeMs(20_000), end, false), TimeMs(15_000));
        assert_eq!(skip_target(TimeMs(20_000), end, true), TimeMs(25_000));
        assert_eq!(skip_target(TimeMs(2_000), end, false), TimeMs(0));
        assert_eq!(skip_target(TimeMs(58_000), end, true), end);
    }
}
