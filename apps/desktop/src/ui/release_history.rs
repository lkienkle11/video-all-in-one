use vaio_core::i18n::Language;

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub title: String,
    pub body: String,
}

pub fn releases(changelog: &str, language: Language) -> Vec<Release> {
    let heading = match language {
        Language::English => "### English",
        Language::Vietnamese => "### Tiếng Việt",
    };
    changelog
        .split("\n## ")
        .skip(1)
        .map(|section| {
            let (title, rest) = section.split_once('\n').unwrap_or((section, ""));
            Release {
                title: title.trim().to_owned(),
                body: language_body(rest, heading),
            }
        })
        .collect()
}

fn language_body(section: &str, heading: &str) -> String {
    let mut lines = Vec::new();
    let mut inside = false;
    for line in section.lines() {
        if line.starts_with("### ") {
            inside = line.trim_end() == heading;
        } else if inside {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::prelude::*;
use gpui_kit::{div, App, Context, IntoElement, Render, ScrollHandle, Window};
use vaio_core::i18n::{tr, Text};

struct ReleaseHistory {
    releases: Vec<Release>,
    open: Vec<usize>,
    scroll: ScrollHandle,
}

pub(crate) fn open(language: Language, window: &mut Window, cx: &mut App) {
    let history = cx.new(|_| ReleaseHistory {
        releases: releases(CHANGELOG, language),
        open: vec![0],
        scroll: ScrollHandle::new(),
    });
    super::modal::open_modal(
        window,
        cx,
        tr(language, Text::ReleaseHistoryTitle).into(),
        history,
        vec![],
    );
}

impl Render for ReleaseHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut accordion = Accordion::new("release-history-accordion")
            .multiple(true)
            .on_toggle_click(cx.listener(|this, open: &[usize], _, cx| {
                this.open = open.to_vec();
                cx.notify();
            }));
        for (index, release) in self.releases.iter().enumerate() {
            let title = release.title.clone();
            let body = release.body.clone();
            let is_open = self.open.contains(&index);
            accordion = accordion.item(|item| {
                item.title(title)
                    .open(is_open)
                    .child(div().id(("release-body", index)).test_support().child(body))
            });
        }
        // The accordion asks for the full height of its parent and clips its items, so it sits
        // in a box of its own height; otherwise it is squeezed to the list and nothing scrolls.
        let max_h = window.viewport_size().height * 0.6;
        div()
            .relative()
            .w_full()
            .max_h(max_h)
            .child(
                div()
                    .id("release-history-scroll")
                    .test_support()
                    .w_full()
                    .max_h(max_h)
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().flex_none().w_full().child(accordion)),
            )
            .vertical_scrollbar(&self.scroll)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        px, size, AppContext, Bounds, Empty, TestAppContext, WindowBounds, WindowOptions,
    };

    #[gpui_kit::test]
    fn releases_dialog_returns_to_settings(cx: &mut TestAppContext) {
        use crate::ui::{modal::open_modal, settings::SettingsView};
        use vaio_core::update::UpdateState;
        use vaio_platform::{channel::Channel, settings_store::SettingsStore};

        cx.update(gpui_kit::init);
        let (handle, _) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(800.), px(800.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |_, cx| cx.new(|_| Empty),
            )
            .unwrap()
        });
        cx.update_window(handle, |_, window, cx| {
            let settings = cx.new(|cx| {
                SettingsView::new(
                    SettingsStore::new(std::env::temp_dir().join("vaio-history-test-missing")),
                    Channel::Development,
                    UpdateState::Idle,
                    |_, _, _| {},
                    cx,
                )
            });
            open_modal(window, cx, "Settings".into(), settings, vec![]);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("settings-release-history", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find(("release-body", 0_usize)).visible());
            assert!(window.try_find(("release-body", 1_usize)).is_none());
            window.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("release-body", 0_usize)).is_none());
            assert!(window.find("settings-release-history").visible());
            assert_eq!(
                window.find("settings-release-history").focused(),
                Some(true)
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn a_long_release_history_scrolls_in_a_small_window(cx: &mut TestAppContext) {
        use gpui_kit::{point, ScrollDelta};

        cx.update(gpui_kit::init);
        let (handle, _) = cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(960.), px(600.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |_, cx| cx.new(|_| Empty),
            )
            .unwrap()
        });
        cx.update_window(handle, |_, window, cx| {
            open(Language::Vietnamese, window, cx)
        })
        .unwrap();
        cx.run_until_parked();
        let before = cx
            .update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.find(("release-body", 0_usize)).bounds()
            })
            .unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.scroll(
                "release-history-scroll",
                ScrollDelta::Pixels(point(px(0.), px(-300.))),
                cx,
            );
            window.render_frame(cx);
            let after = window.find(("release-body", 0_usize)).bounds();
            assert!(after.top() < before.top(), "{before:?} {after:?}");
        })
        .unwrap();
    }

    const SAMPLE: &str = "# Changelog\n\nintro\n\n## 0.2.0\n\n### English\n\nNew things.\n\n### Tiếng Việt\n\nĐiều mới.\n\n## 0.1.0\n\n### English\n\nFirst.\n\n### Tiếng Việt\n\nĐầu tiên.\n";

    fn release(title: &str, body: &str) -> Release {
        Release {
            title: title.to_owned(),
            body: body.to_owned(),
        }
    }

    fn version(title: &str) -> (u32, u32, u32) {
        let mut parts = title.split('.').map(|part| part.parse::<u32>().unwrap());
        (
            parts.next().unwrap(),
            parts.next().unwrap(),
            parts.next().unwrap(),
        )
    }

    #[test]
    fn releases_split_titles_and_pick_the_language_body() {
        assert_eq!(
            releases(SAMPLE, Language::English),
            vec![release("0.2.0", "New things."), release("0.1.0", "First.")]
        );
        assert_eq!(
            releases(SAMPLE, Language::Vietnamese),
            vec![release("0.2.0", "Điều mới."), release("0.1.0", "Đầu tiên.")]
        );
    }

    #[test]
    fn releases_on_real_changelog_are_newest_first_and_unique() {
        let all = releases(CHANGELOG, Language::English);
        let titles: Vec<&str> = all.iter().map(|r| r.title.as_str()).collect();

        assert_eq!(titles.first().copied(), Some(env!("CARGO_PKG_VERSION")));
        assert_eq!(titles.last(), Some(&"0.1.0"));

        let mut unique = titles.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), titles.len());

        let versions: Vec<(u32, u32, u32)> = titles.iter().map(|t| version(t)).collect();
        assert!(versions.windows(2).all(|pair| pair[0] > pair[1]));
    }

    #[test]
    fn releases_on_real_changelog_take_each_language_from_its_own_heading() {
        let english = releases(CHANGELOG, Language::English);
        let vietnamese = releases(CHANGELOG, Language::Vietnamese);

        assert_eq!(english.len(), vietnamese.len());
        let english_050 = english.iter().find(|r| r.title == "0.5.0").unwrap();
        let vietnamese_050 = vietnamese.iter().find(|r| r.title == "0.5.0").unwrap();
        assert!(english_050.body.contains("This version fixes"));
        assert!(vietnamese_050.body.contains("Bản này sửa mười lỗi"));
        assert!(!vietnamese_050.body.contains("This version"));
        assert!(!english.iter().any(|r| r.body.contains("### ")));
        assert!(!vietnamese.iter().any(|r| r.body.contains("### ")));
    }
}
