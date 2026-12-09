use gpui_kit::component::Icon;

#[derive(Clone, Copy)]
pub enum AppIcon {
    Plus,
    Gear,
    Play,
    Pause,
    SpeakerHigh,
    SpeakerSlash,
    Folder,
    Export,
    Stack,
    Trash,
    Bell,
    Info,
}

impl AppIcon {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Plus => "icons/phosphor/regular/plus.svg",
            Self::Gear => "icons/phosphor/regular/gear.svg",
            Self::Play => "icons/phosphor/regular/play.svg",
            Self::Pause => "icons/phosphor/fill/pause-fill.svg",
            Self::SpeakerHigh => "icons/phosphor/regular/speaker-high.svg",
            Self::SpeakerSlash => "icons/phosphor/fill/speaker-slash-fill.svg",
            Self::Folder => "icons/phosphor/regular/folder.svg",
            Self::Export => "icons/phosphor/regular/export.svg",
            Self::Stack => "icons/phosphor/regular/stack.svg",
            Self::Trash => "icons/phosphor/regular/trash.svg",
            Self::Bell => "icons/phosphor/regular/bell.svg",
            Self::Info => "icons/phosphor/regular/info.svg",
        }
    }

    pub fn icon(self) -> Icon {
        Icon::default().path(self.path())
    }
}
