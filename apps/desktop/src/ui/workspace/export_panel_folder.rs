use super::*;
use crate::commands::export::{
    default_output_dir_or_videos, recheck_output_folder, user_videos_dir,
};
use std::time::Duration;
use vaio_media::folder_check::FolderCheck;
use vaio_platform::file_dialog::pick_folder;

/// How long the folder text must stay unchanged before the folder is checked.
const CHECK_PAUSE: Duration = Duration::from_millis(300);

/// Shortens `path` with a middle ellipsis until `fits` accepts the result, keeping
/// the final path component whole whenever `…<last component>` fits.
pub(super) fn middle_ellipsis_fitting(path: &str, mut fits: impl FnMut(&str) -> bool) -> String {
    if path.is_empty() || fits(path) {
        return path.to_owned();
    }
    if !fits("…") {
        return String::new();
    }
    let trimmed = path.trim_end_matches(std::path::is_separator);
    let path = if trimmed.is_empty() { path } else { trimmed };
    if fits(path) {
        return path.to_owned();
    }
    if let Some(sep_pos) = path.rfind(std::path::is_separator) {
        let tail = &path[sep_pos..];
        let only_tail = format!("…{tail}");
        if sep_pos > 0 && fits(&only_tail) {
            let prefix_bounds: Vec<usize> = path[..sep_pos]
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(sep_pos))
                .collect();
            let (mut lo, mut hi) = (0usize, prefix_bounds.len() - 1);
            while lo < hi {
                let mid = (lo + hi).div_ceil(2);
                let candidate = format!("{}…{tail}", &path[..prefix_bounds[mid]]);
                if fits(&candidate) {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            return format!("{}…{tail}", &path[..prefix_bounds[lo]]);
        }
        let tail_starts: Vec<usize> = tail
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(tail.len()))
            .collect();
        let (mut lo, mut hi) = (0usize, tail_starts.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let candidate = format!("…{}", &tail[tail_starts[mid]..]);
            if fits(&candidate) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        return format!("…{}", &tail[tail_starts[lo]..]);
    }
    let bounds: Vec<usize> = path
        .char_indices()
        .map(|(index, _)| index)
        .chain(std::iter::once(path.len()))
        .collect();
    let total_chars = bounds.len() - 1;
    let (mut lo, mut hi) = (0usize, total_chars);
    while lo < hi {
        let keep = (lo + hi).div_ceil(2);
        let left = keep / 2;
        let right = keep - left;
        let candidate = format!(
            "{}…{}",
            &path[..bounds[left]],
            &path[bounds[total_chars - right]..]
        );
        if fits(&candidate) {
            lo = keep;
        } else {
            hi = keep - 1;
        }
    }
    let left = lo / 2;
    let right = lo - left;
    format!(
        "{}…{}",
        &path[..bounds[left]],
        &path[bounds[total_chars - right]..]
    )
}

/// Shortens `path` to at most `max_chars` characters with a middle ellipsis while
/// keeping the last component visible.
pub(super) fn middle_ellipsis(path: &str, max_chars: usize) -> String {
    middle_ellipsis_fitting(path, |candidate| candidate.chars().count() <= max_chars)
}

fn shape_text(
    text: &str,
    font: gpui_kit::Font,
    font_size: gpui_kit::Pixels,
    color: gpui_kit::Hsla,
    window: &Window,
) -> gpui_kit::ShapedLine {
    let run = gpui_kit::TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(SharedString::from(text.to_owned()), font_size, &[run], None)
}

/// Shortens `path` once to fit within `max_width` pixels and returns the shaped line.
pub(super) fn fit_folder_path(
    path: &str,
    max_width: gpui_kit::Pixels,
    font: gpui_kit::Font,
    font_size: gpui_kit::Pixels,
    color: gpui_kit::Hsla,
    window: &Window,
) -> (SharedString, gpui_kit::ShapedLine) {
    let shape = |text: &str| shape_text(text, font.clone(), font_size, color, window);
    let fitted = if max_width <= px(0.) {
        String::new()
    } else {
        middle_ellipsis_fitting(path, |candidate| shape(candidate).width <= max_width)
    };
    let line = shape(&fitted);
    (SharedString::from(fitted), line)
}

pub(super) fn text_fits_width(
    text: &str,
    max_width: gpui_kit::Pixels,
    window: &Window,
    cx: &gpui_kit::App,
) -> bool {
    if text.is_empty() {
        return true;
    }
    shape_text(
        text,
        window.text_style().font(),
        window.rem_size() * 0.875,
        cx.theme().foreground,
        window,
    )
    .width
        <= max_width
}

/// Paints the unfocused folder path shortened once to its laid-out width.
pub(super) fn fitted_folder_text(full_path: SharedString) -> impl IntoElement {
    gpui_kit::canvas(
        move |bounds, window, _| {
            let text_style = window.text_style();
            let font_size = text_style.font_size.to_pixels(window.rem_size());
            let line_height = window.pixel_snap(
                text_style
                    .line_height
                    .to_pixels(font_size.into(), window.rem_size()),
            );
            let (_, line) = fit_folder_path(
                &full_path,
                bounds.size.width,
                text_style.font(),
                font_size,
                text_style.color,
                window,
            );
            (line, line_height)
        },
        |bounds, (line, line_height), window, cx| {
            let y = bounds.origin.y + (bounds.size.height - line_height) / 2.;
            let _ = line.paint(
                gpui_kit::point(bounds.origin.x, y),
                line_height,
                gpui_kit::TextAlign::Left,
                None,
                window,
                cx,
            );
        },
    )
    .w_full()
    .min_w_0()
    .h_full()
}

/// Returns the dotted output extension shown next to the stem, matching `media_planner`.
/// Whether a source with this file extension is saved as MP4 instead of in its own container.
pub(super) fn needs_mp4_container(source: &Path) -> bool {
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    !matches!(ext.as_str(), "" | "mp4" | "mov" | "mkv")
}

pub(super) fn output_extension(
    source: Option<&Path>,
    cut: CutMode,
    format: OutputFormat,
    reencoded: bool,
) -> Option<String> {
    let source = source?;
    Some(format!(".{}", format.extension(source, cut, reencoded)))
}

impl ExportPanel {
    /// Returns the trimmed folder input text as the file dialog's starting directory.
    pub(in crate::ui::workspace) fn folder_start_dir(&self, cx: &gpui_kit::App) -> Option<PathBuf> {
        let text = self.folder.read(cx).value();
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
    }

    pub(super) fn pick_output_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start_dir = self.folder_start_dir(cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(folder) = pick_folder(start_dir.as_deref()).await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.apply_picked_folder(folder, window, cx);
                });
            }
        })
        .detach();
    }

    pub(in crate::ui::workspace) fn apply_picked_folder(
        &mut self,
        folder: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let value = folder.to_string_lossy().into_owned();
        self.default_folder_task = None;
        self.folder
            .update(cx, |input, cx| input.set_value(value, window, cx));
        self.save_options(cx);
        self.check_folder(false, window, cx);
        cx.notify();
    }

    pub(super) fn load_default_folder(
        &mut self,
        source: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = cx.background_spawn(async move {
            default_output_dir_or_videos(
                &source,
                &|path| path.exists(),
                user_videos_dir().as_deref(),
            )
        });
        self.default_folder_task = Some(cx.spawn_in(window, async move |this, cx| {
            let folder = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.default_folder_task = None;
                if let Some(folder) = folder.filter(|_| this.folder.read(cx).value().is_empty()) {
                    this.folder.update(cx, |input, cx| {
                        input.set_value(folder.to_string_lossy().into_owned(), window, cx)
                    });
                }
                cx.notify();
            });
        }));
    }

    /// Checks the folder text, after a short pause when `pause` is set (the user is typing).
    /// The answer shows under the field; a folder that vanished and was created again says so.
    pub(super) fn check_folder(
        &mut self,
        pause: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.check_generation += 1;
        let generation = self.check_generation;
        let text = self.folder.read(cx).value().trim().to_owned();
        if text.is_empty() {
            self.folder_note = None;
            cx.notify();
            return;
        }
        let runtime = self.state.read(cx).runtime().clone();
        let path = PathBuf::from(&text);
        let verified = self.verified_folder.clone();
        let (check_path, known) = (path.clone(), verified.clone());
        let task = runtime.spawn(async move {
            if pause {
                tokio::time::sleep(CHECK_PAUSE).await;
            }
            tokio::task::spawn_blocking(move || {
                recheck_output_folder(&check_path, known.as_deref())
            })
            .await
            .ok()
            .flatten()
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update_in(cx, |this, window, cx| {
                if generation == this.check_generation {
                    this.apply_check(path, verified, result, window, cx);
                }
            });
        })
        .detach();
    }

    fn apply_check(
        &mut self,
        path: PathBuf,
        verified: Option<PathBuf>,
        result: Option<FolderCheck>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(result) = result else {
            self.folder_note = None;
            cx.notify();
            return;
        };
        self.folder_note = match &result {
            FolderCheck::Ready | FolderCheck::Created => None,
            FolderCheck::NotAbsolute => Some(Text::ExportErrorFolder),
            FolderCheck::IsAFile => Some(Text::ExportErrorFolderIsFile),
            FolderCheck::NotWritable => Some(Text::ExportErrorFolderNotWritable),
            FolderCheck::CannotCreate(_) => Some(Text::ExportErrorFolderCreate),
        };
        let usable = matches!(result, FolderCheck::Ready | FolderCheck::Created);
        self.verified_folder = usable.then(|| path.clone());
        if result == FolderCheck::Created && verified.as_deref() == Some(path.as_path()) {
            let language = self.settings.read(cx).language();
            notify_titled(
                window,
                cx,
                ToastLevel::Info,
                tr(language, Text::ToastFolderRecreatedTitle),
                tr_fmt(
                    language,
                    Text::ToastFolderRecreatedBody,
                    &[&path.to_string_lossy()],
                ),
            );
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "export_panel_folder_tests.rs"]
mod tests;
