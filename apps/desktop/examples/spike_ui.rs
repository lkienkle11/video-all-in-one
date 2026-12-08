//! UI and seek probes for the v0.4.0 design.

use gpui_kit::{
    actions,
    component::{
        input::{Input, InputState},
        slider::{Slider, SliderEvent, SliderState},
        tooltip::Tooltip,
        ActiveTheme, Icon,
    },
    div, img,
    prelude::*,
    px, size, App, AssetSource, Context, Entity, FocusHandle, Image, ImageFormat, IntoElement,
    KeyBinding, Render, RenderImage, Result, SharedString, SvgRenderer, Window, WindowOptions,
};
use std::{
    borrow::Cow,
    io::Error,
    path::Path,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::watch;
use vaio_core::{domain::time::TimeMs, ports::player::VideoPlayer};
use vaio_media::player::MpvPlayer;

const DUOTONE: &str = "spike/duotone.svg";
const LOGO: &str = "spike/logo.svg";
const DUOTONE_SVG: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
<rect x="4" y="4" width="56" height="56" rx="10" fill="#137b80" fill-opacity=".3"/>
<path d="M25 17v30l23-15z" fill="#137b80"/>
</svg>"##;
const LOGO_SVG: &[u8] =
    br##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
<circle cx="25" cy="25" r="20" fill="#d84346"/>
<circle cx="42" cy="24" r="17" fill="#2376d8"/>
<path d="M7 39h50L32 60z" fill="#f7b920"/>
</svg>"##;

struct SpikeAssets;

impl AssetSource for SpikeAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes = match path {
            DUOTONE => DUOTONE_SVG,
            LOGO => LOGO_SVG,
            _ if path.starts_with("spike/") => return Ok(None),
            _ => return gpui_kit::assets::Assets.load(path),
        };
        Ok(Some(Cow::Borrowed(bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(
            [DUOTONE, LOGO]
                .into_iter()
                .filter(|asset| asset.starts_with(path))
                .map(SharedString::from),
        );
        Ok(paths)
    }
}

actions!(spike_ui, [DeleteSegment]);

fn bind_delete(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", DeleteSegment, Some("SpikeUi && !Input")),
        KeyBinding::new("delete", DeleteSegment, Some("SpikeUi && !Input")),
    ]);
}

struct SpikeUi {
    input: Entity<InputState>,
    focus: FocusHandle,
    segment_present: bool,
}

impl Render for SpikeUi {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .key_context("SpikeUi")
            .on_action(cx.listener(|view, _: &DeleteSegment, _, cx| {
                view.segment_present = false;
                cx.notify();
            }))
            .children([DUOTONE, LOGO].map(|path| {
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(Icon::default().path(path).size(px(64.)))
                    .child(img(path).size(px(64.)))
                    .child(path)
            }))
            .child(Input::new(&self.input))
            .child(
                div()
                    .id("grab-focus")
                    .tab_index(1)
                    .track_focus(&self.focus)
                    .cursor_grab()
                    .tooltip(|window, cx| Tooltip::new("tooltip()").build(window, cx))
                    .child(format!("segment_present = {}", self.segment_present)),
            )
            .child(format!("WindowAppearance::{:?}", window.appearance()))
    }
}

fn seek_median(samples: &mut [Duration; 50]) -> Duration {
    samples.sort_unstable();
    samples[24] + (samples[25] - samples[24]) / 2
}

fn load_player(path: &Path) -> Result<(MpvPlayer, u64)> {
    let mut player = MpvPlayer::new(640, 360)
        .and_then(|player| player.with_audio(false))
        .map_err(|error| Error::other(format!("{error:?}")))?;
    let info = player
        .load(path)
        .map_err(|error| Error::other(format!("{error:?}")))?;
    if !info
        .video
        .is_some_and(|video| video.width >= 3840 && video.height >= 2160)
        || info.duration.0 < 1000
    {
        return Err(Error::other("a 4K clip of at least one second is required").into());
    }
    Ok((player, info.duration.0 - 100))
}

fn time_seeks(path: &Path) -> Result<()> {
    let (mut player, last_ms) = load_player(path)?;
    let mut samples = [Duration::ZERO; 50];
    for (index, sample) in samples.iter_mut().enumerate() {
        // Visit non-consecutive positions and stay clear of the end of the clip.
        let target = 100 + (last_ms - 100) * ((index as u64 * 37) % 50) / 49;
        let started = Instant::now();
        player
            .seek(TimeMs(target))
            .map_err(|error| Error::other(format!("seek to {target} ms: {error:?}")))?;
        *sample = started.elapsed();
    }
    let median = seek_median(&mut samples);
    println!(
        "50 absolute+exact seeks: median {median:.3?}, p95 {:.3?}, max {:.3?}",
        samples[47], samples[49]
    );
    Ok(())
}

fn next_seek(receiver: &mpsc::Receiver<u64>) -> Option<u64> {
    let first = receiver.recv().ok()?;
    Some(receiver.try_iter().last().unwrap_or(first))
}

fn scrub_frame(player: &MpvPlayer, svg: SvgRenderer) -> Result<Arc<RenderImage>> {
    let frame = player
        .current_frame()
        .ok_or_else(|| Error::other("missing settled frame"))?;
    // GPUI Kit exposes the BMP decoder and takes top-down BGRA pixels here.
    let mut bmp = vec![0_u8; 54 + frame.rgba.len()];
    let length = u32::try_from(bmp.len())?;
    bmp[..2].copy_from_slice(b"BM");
    bmp[2..6].copy_from_slice(&length.to_le_bytes());
    bmp[10..14].copy_from_slice(&54_u32.to_le_bytes());
    bmp[14..18].copy_from_slice(&40_u32.to_le_bytes());
    bmp[18..22].copy_from_slice(&i32::try_from(frame.width)?.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-i32::try_from(frame.height)?).to_le_bytes());
    bmp[26..28].copy_from_slice(&1_u16.to_le_bytes());
    bmp[28..30].copy_from_slice(&32_u16.to_le_bytes());
    let (pixels, _) = frame.rgba.as_chunks::<4>();
    let (bitmap, _) = bmp[54..].as_chunks_mut::<4>();
    for (rgba, bgra) in pixels.iter().zip(bitmap) {
        bgra.copy_from_slice(&[rgba[2], rgba[1], rgba[0], 255]);
    }
    Image::from_bytes(ImageFormat::Bmp, bmp).to_image_data(svg)
}

struct ScrubView {
    slider: Entity<SliderState>,
    frame: Arc<RenderImage>,
    _slider_events: gpui_kit::Subscription,
    _frames: gpui_kit::Task<()>,
}

impl Render for ScrubView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(cx.theme().background)
            .flex()
            .flex_col()
            .items_center()
            .p_4()
            .child(img(self.frame.clone()).w(px(640.)).h(px(360.)))
            .child(Slider::new(&self.slider).w(px(640.)))
    }
}

fn open_scrub(path: &Path, cx: &mut App) -> Result<()> {
    let (mut player, last_ms) = load_player(path)?;
    let svg = cx.svg_renderer();
    let frame = scrub_frame(&player, svg.clone())?;
    let (frames, mut updates) = watch::channel(frame.clone());
    let (requests, pending) = mpsc::channel();
    thread::spawn(move || {
        while let Some(target) = next_seek(&pending) {
            if let Err(error) = player.seek(TimeMs(target)) {
                eprintln!("seek to {target} ms: {error:?}");
                break;
            }
            match scrub_frame(&player, svg.clone()) {
                Ok(frame) => {
                    if frames.send(frame).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    eprintln!("{error:#}");
                    break;
                }
            }
        }
    });
    gpui_kit::open_window(visual_window_options(), cx, |_, cx| {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(100.)
                .max(last_ms as f32)
                .step(16.)
                .default_value(100.)
        });
        cx.new(|cx: &mut Context<ScrubView>| ScrubView {
            _slider_events: cx.subscribe(&slider, move |_, _, event, _| {
                if let SliderEvent::Change(value) = event {
                    let _ = requests.send((value.end() as u64).min(last_ms));
                }
            }),
            _frames: cx.spawn(async move |view, cx| {
                while updates.changed().await.is_ok() {
                    let frame = updates.borrow_and_update().clone();
                    if view
                        .update(cx, |view, cx| {
                            view.frame = frame;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }),
            slider,
            frame,
        })
    })?;
    Ok(())
}

fn visual_window_options() -> WindowOptions {
    WindowOptions {
        window_min_size: Some(size(px(960.), px(600.))),
        ..Default::default()
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let scrub_path = match args.as_slice() {
        [mode, path] if mode == "--seek" => return time_seeks(Path::new(path)),
        [mode, path] if mode == "--scrub" => Some(path.clone()),
        [] => None,
        _ => return Err(Error::other("usage: spike_ui [--seek CLIP | --scrub CLIP]").into()),
    };
    gpui_kit::application()
        .with_assets(SpikeAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let result = if let Some(path) = &scrub_path {
                open_scrub(Path::new(path), cx)
            } else {
                bind_delete(cx);
                gpui_kit::open_window(visual_window_options(), cx, |window, cx| {
                    let input = cx.new(|cx| InputState::new(window, cx));
                    cx.new(|cx| SpikeUi {
                        input,
                        focus: cx.focus_handle(),
                        segment_present: true,
                    })
                })
                .map(|_| ())
            };
            if let Err(error) = result {
                eprintln!("{error:#}");
                cx.quit();
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Focusable;

    #[test]
    fn lists_and_loads_both_svg_fixtures() {
        let paths = SpikeAssets.list("spike/").unwrap();
        for path in [DUOTONE, LOGO] {
            assert!(paths.iter().any(|listed| listed == path), "missing {path}");
            let bytes = SpikeAssets.load(path).unwrap().expect("listed SVG loads");
            assert!(bytes.starts_with(b"<svg"), "{path}");
        }
        assert!(SpikeAssets.load("spike/missing.svg").unwrap().is_none());
    }

    fn check_delete_key(cx: &mut gpui_kit::TestAppContext, key: &str) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            bind_delete(cx);
        });
        let (window, view) = cx.update(|cx| {
            gpui_kit::open_window(Default::default(), cx, |window, cx| {
                let input = cx.new(|cx| InputState::new(window, cx));
                cx.new(|cx| SpikeUi {
                    input,
                    focus: cx.focus_handle(),
                    segment_present: true,
                })
            })
            .unwrap()
        });
        window
            .update(cx, |_, window, cx| {
                view.read(cx)
                    .input
                    .read(cx)
                    .focus_handle(cx)
                    .focus(window, cx);
            })
            .unwrap();
        cx.simulate_keystrokes(window, key);
        assert!(
            cx.read(|cx| view.read(cx).segment_present),
            "{key} deleted the segment while the empty Input had focus"
        );
        cx.simulate_input(window, "x");
        cx.simulate_keystrokes(window, "backspace");
        assert!(cx.read(|cx| view.read(cx).input.read(cx).value().is_empty()));

        window
            .update(cx, |_, window, cx| {
                view.read(cx).focus.clone().focus(window, cx);
            })
            .unwrap();
        cx.simulate_keystrokes(window, key);
        assert!(!cx.read(|cx| view.read(cx).segment_present));
    }

    #[gpui_kit::test]
    fn focused_input_keeps_segment_on_backspace(cx: &mut gpui_kit::TestAppContext) {
        check_delete_key(cx, "backspace");
    }

    #[gpui_kit::test]
    fn focused_input_keeps_segment_on_delete(cx: &mut gpui_kit::TestAppContext) {
        check_delete_key(cx, "delete");
    }

    #[test]
    fn median_averages_the_two_middle_seek_times() {
        let mut samples = std::array::from_fn(|index| Duration::from_millis(49 - index as u64));
        assert_eq!(seek_median(&mut samples), Duration::from_micros(24_500));
    }

    #[test]
    fn seek_worker_takes_the_newest_pending_target() {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(100).unwrap();
        sender.send(200).unwrap();
        sender.send(300).unwrap();
        drop(sender);

        assert_eq!(next_seek(&receiver), Some(300));
        assert_eq!(next_seek(&receiver), None);
    }
}
