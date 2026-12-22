use crate::ui::icons::AppIcon;
use gpui_kit::{assets::Assets, AssetSource, Result, SharedString};
use std::borrow::Cow;

const PHOSPHOR_ICONS: &[(&str, &[u8])] = &[
    (
        AppIcon::Plus.path(),
        include_bytes!("../assets/icons/phosphor/regular/plus.svg"),
    ),
    (
        AppIcon::Gear.path(),
        include_bytes!("../assets/icons/phosphor/regular/gear.svg"),
    ),
    (
        AppIcon::Play.path(),
        include_bytes!("../assets/icons/phosphor/regular/play.svg"),
    ),
    (
        AppIcon::Pause.path(),
        include_bytes!("../assets/icons/phosphor/fill/pause-fill.svg"),
    ),
    (
        AppIcon::SkipBack.path(),
        include_bytes!("../assets/icons/mockup/skip-back.svg"),
    ),
    (
        AppIcon::SkipForward.path(),
        include_bytes!("../assets/icons/mockup/skip-forward.svg"),
    ),
    (
        AppIcon::Film.path(),
        include_bytes!("../assets/icons/mockup/film.svg"),
    ),
    (
        AppIcon::SpeakerHigh.path(),
        include_bytes!("../assets/icons/phosphor/regular/speaker-high.svg"),
    ),
    (
        AppIcon::SpeakerSlash.path(),
        include_bytes!("../assets/icons/phosphor/fill/speaker-slash-fill.svg"),
    ),
    (
        AppIcon::Folder.path(),
        include_bytes!("../assets/icons/phosphor/regular/folder.svg"),
    ),
    (
        AppIcon::Export.path(),
        include_bytes!("../assets/icons/phosphor/regular/export.svg"),
    ),
    (
        AppIcon::Stack.path(),
        include_bytes!("../assets/icons/phosphor/regular/stack.svg"),
    ),
    (
        AppIcon::Trash.path(),
        include_bytes!("../assets/icons/phosphor/regular/trash.svg"),
    ),
    (
        AppIcon::Bell.path(),
        include_bytes!("../assets/icons/phosphor/regular/bell.svg"),
    ),
    (
        AppIcon::Info.path(),
        include_bytes!("../assets/icons/phosphor/regular/info.svg"),
    ),
    (
        AppIcon::X.path(),
        include_bytes!("../assets/icons/phosphor/regular/x.svg"),
    ),
    (
        AppIcon::CheckCircle.path(),
        include_bytes!("../assets/icons/phosphor/regular/check-circle.svg"),
    ),
    (
        AppIcon::Warning.path(),
        include_bytes!("../assets/icons/phosphor/regular/warning.svg"),
    ),
    (
        AppIcon::XCircle.path(),
        include_bytes!("../assets/icons/phosphor/regular/x-circle.svg"),
    ),
    (
        AppIcon::DotsThree.path(),
        include_bytes!("../assets/icons/phosphor/regular/dots-three.svg"),
    ),
];

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = PHOSPHOR_ICONS.iter().find(|(name, _)| *name == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<_> = PHOSPHOR_ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect();
        paths.extend(Assets.list(path)?);
        Ok(paths)
    }
}
