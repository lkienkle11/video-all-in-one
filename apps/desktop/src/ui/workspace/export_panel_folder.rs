use super::*;
use crate::commands::export::{
    default_output_dir_or_videos, recheck_output_folder, user_videos_dir,
};
use std::time::Duration;
use vaio_media::folder_check::FolderCheck;

/// How long the folder text must stay unchanged before the folder is checked.
const CHECK_PAUSE: Duration = Duration::from_millis(300);

impl ExportPanel {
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
