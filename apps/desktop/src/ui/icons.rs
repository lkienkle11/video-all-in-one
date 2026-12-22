use gpui_kit::component::Icon;

#[derive(Clone, Copy)]
pub enum AppIcon {
    Plus,
    Gear,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Film,
    SpeakerHigh,
    SpeakerSlash,
    Folder,
    Export,
    Stack,
    Trash,
    Bell,
    Info,
    X,
    CheckCircle,
    Warning,
    XCircle,
    DotsThree,
}

impl AppIcon {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Plus => "icons/phosphor/regular/plus.svg",
            Self::Gear => "icons/phosphor/regular/gear.svg",
            Self::Play => "icons/phosphor/regular/play.svg",
            Self::Pause => "icons/phosphor/fill/pause-fill.svg",
            Self::SkipBack => "icons/mockup/skip-back.svg",
            Self::SkipForward => "icons/mockup/skip-forward.svg",
            Self::Film => "icons/mockup/film.svg",
            Self::SpeakerHigh => "icons/phosphor/regular/speaker-high.svg",
            Self::SpeakerSlash => "icons/phosphor/fill/speaker-slash-fill.svg",
            Self::Folder => "icons/phosphor/regular/folder.svg",
            Self::Export => "icons/phosphor/regular/export.svg",
            Self::Stack => "icons/phosphor/regular/stack.svg",
            Self::Trash => "icons/phosphor/regular/trash.svg",
            Self::Bell => "icons/phosphor/regular/bell.svg",
            Self::Info => "icons/phosphor/regular/info.svg",
            Self::X => "icons/phosphor/regular/x.svg",
            Self::CheckCircle => "icons/phosphor/regular/check-circle.svg",
            Self::Warning => "icons/phosphor/regular/warning.svg",
            Self::XCircle => "icons/phosphor/regular/x-circle.svg",
            Self::DotsThree => "icons/phosphor/regular/dots-three.svg",
        }
    }

    pub fn icon(self) -> Icon {
        Icon::default().path(self.path())
    }
}
