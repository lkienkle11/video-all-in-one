use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    /// The size of the area both rectangles cover; zero when they do not touch.
    pub fn overlap(&self, other: &Rect) -> i64 {
        let side = |start: i32, length: i32, other_start: i32, other_length: i32| {
            let end = (i64::from(start) + i64::from(length))
                .min(i64::from(other_start) + i64::from(other_length));
            (end - i64::from(start.max(other_start))).max(0)
        };
        side(self.x, self.width, other.x, other.width)
            * side(self.y, self.height, other.y, other.height)
    }
}

/// The main window as it was last seen. `bounds` is the restore rectangle while maximised.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct WindowState {
    pub bounds: Rect,
    pub maximized: bool,
    pub display: Option<String>,
}

/// One screen: its stable identifier and the part a window may use.
pub struct DisplayArea {
    pub id: String,
    pub usable: Rect,
}

/// No screen is this large; a saved side beyond it means the file is corrupt.
const MAX_SIDE: i32 = 100_000;
const DEFAULT_PERCENT: i64 = 70;

/// The saved state, unless its size shows that the file is corrupt.
fn usable_state(saved: Option<&WindowState>) -> Option<&WindowState> {
    saved.filter(|state| {
        let sane = 1..=MAX_SIDE;
        sane.contains(&state.bounds.width) && sane.contains(&state.bounds.height)
    })
}

/// The display the main window opens on: the saved one, else the first.
pub fn target_display<'a>(
    saved: Option<&WindowState>,
    displays: &'a [DisplayArea],
) -> Option<&'a DisplayArea> {
    let first = displays.first();
    let Some(state) = usable_state(saved) else {
        return first;
    };
    match &state.display {
        Some(id) => displays.iter().find(|display| &display.id == id).or(first),
        // Without an identifier the display the window covers most is the one it was on.
        None => displays
            .iter()
            .filter(|display| display.usable.overlap(&state.bounds) > 0)
            .max_by_key(|display| display.usable.overlap(&state.bounds))
            .or(first),
    }
}

/// Where to open the main window: the rectangle and whether to maximise it.
pub fn place(
    saved: Option<&WindowState>,
    displays: &[DisplayArea],
    min: (i32, i32),
) -> (Rect, bool) {
    let target = target_display(saved, displays);
    let saved = usable_state(saved);
    let Some(target) = target else {
        let smallest = Rect {
            x: 0,
            y: 0,
            width: min.0,
            height: min.1,
        };
        return saved.map_or((smallest, false), |state| (state.bounds, state.maximized));
    };
    let usable = target.usable;
    let Some(state) = saved else {
        let share = |side: i32| (i64::from(side) * DEFAULT_PERCENT / 100) as i32;
        let width = share(usable.width).max(min.0);
        let height = share(usable.height).max(min.1);
        return (centred(width, height, usable), false);
    };
    let width = state.bounds.width.max(min.0).min(usable.width);
    let height = state.bounds.height.max(min.1).min(usable.height);
    let gone = state.display.as_ref().is_some_and(|id| id != &target.id);
    if gone {
        return (centred(width, height, usable), state.maximized);
    }
    let x = state.bounds.x;
    let y = state.bounds.y;
    let bounds = Rect {
        x: x.min(usable.x.saturating_add(usable.width - width))
            .max(usable.x),
        y: y.min(usable.y.saturating_add(usable.height - height))
            .max(usable.y),
        width,
        height,
    };
    (bounds, state.maximized)
}

/// A rectangle of this size in the middle of `area`, never larger than the area.
fn centred(width: i32, height: i32, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x.saturating_add((area.width - width) / 2),
        y: area.y.saturating_add((area.height - height) / 2),
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: (i32, i32) = (960, 600);

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn display() -> [DisplayArea; 1] {
        [DisplayArea {
            id: "primary".into(),
            usable: rect(100, 50, 1600, 900),
        }]
    }

    fn saved(bounds: Rect, display: &str) -> WindowState {
        WindowState {
            bounds,
            maximized: true,
            display: Some(display.into()),
        }
    }

    #[test]
    fn first_launch_centres_seventy_percent() {
        assert_eq!(
            place(None, &display(), MIN),
            (rect(340, 185, 1120, 630), false)
        );
    }

    #[test]
    fn default_respects_minimum() {
        let mut displays = display();
        displays[0].usable = rect(0, 0, 1200, 800);
        assert_eq!(
            place(None, &displays, MIN),
            (rect(120, 100, 960, 600), false)
        );
    }

    #[test]
    fn missing_display_centres_on_first() {
        let saved = saved(rect(2000, 80, 1000, 650), "unplugged");
        assert_eq!(
            place(Some(&saved), &display(), MIN),
            (rect(400, 175, 1000, 650), true)
        );
    }

    #[test]
    fn offscreen_origin_is_clamped() {
        let saved = saved(rect(i32::MAX, i32::MIN, 1000, 650), "primary");
        assert_eq!(
            place(Some(&saved), &display(), MIN),
            (rect(700, 50, 1000, 650), true)
        );
    }

    #[test]
    fn oversized_window_is_shrunk() {
        let saved = saved(rect(100, 50, 2000, 1000), "primary");
        assert_eq!(
            place(Some(&saved), &display(), MIN),
            (display()[0].usable, true)
        );
    }

    #[test]
    fn corrupt_width_uses_default() {
        for width in [0, -5, i32::MAX] {
            let saved = saved(rect(200, 60, width, 650), "primary");
            assert_eq!(
                place(Some(&saved), &display(), MIN),
                (rect(340, 185, 1120, 630), false)
            );
        }
    }

    #[test]
    fn no_display_never_panics() {
        assert_eq!(place(None, &[], MIN), (rect(0, 0, 960, 600), false));
        let saved = saved(rect(20, 30, 1000, 650), "primary");
        assert_eq!(
            place(Some(&saved), &[], MIN),
            (rect(20, 30, 1000, 650), true)
        );
    }

    #[test]
    fn a_state_without_a_display_id_stays_on_the_display_it_covers() {
        let displays = [
            DisplayArea {
                id: "left".into(),
                usable: rect(0, 0, 1600, 900),
            },
            DisplayArea {
                id: "right".into(),
                usable: rect(1600, 0, 1600, 900),
            },
        ];
        let mut state = saved(rect(1700, 40, 1000, 650), "unused");
        state.display = None;
        assert_eq!(
            place(Some(&state), &displays, MIN),
            (rect(1700, 40, 1000, 650), true)
        );
    }

    #[test]
    fn a_corrupt_height_uses_default() {
        for height in [0, -5, i32::MAX] {
            let saved = saved(rect(200, 60, 1000, height), "primary");
            assert_eq!(
                place(Some(&saved), &display(), MIN),
                (rect(340, 185, 1120, 630), false)
            );
        }
    }

    #[test]
    fn the_target_display_follows_where_the_window_will_open() {
        let displays = [
            DisplayArea {
                id: "left".into(),
                usable: rect(0, 0, 1600, 900),
            },
            DisplayArea {
                id: "right".into(),
                usable: rect(1600, 0, 1600, 900),
            },
        ];
        let target = |state: Option<&WindowState>| {
            target_display(state, &displays).map(|display| display.id.as_str())
        };
        let good = saved(rect(1700, 40, 1000, 650), "right");
        assert_eq!(target(Some(&good)), Some("right"));
        // A corrupt size opens the default, which is on the first display.
        let corrupt = saved(rect(1700, 40, 0, 650), "right");
        assert_eq!(target(Some(&corrupt)), Some("left"));
        assert_eq!(target(Some(&saved(good.bounds, "unplugged"))), Some("left"));
        assert_eq!(target(None), Some("left"));
    }
}
