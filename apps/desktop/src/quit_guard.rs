//! Routes user quit requests through the unfinished-export check.

use crate::{
    state::AppState,
    ui::{
        quit_dialog::{QuitDialog, QuitJobRow},
        workspace::row_percent,
    },
};
use gpui_kit::{actions, AnyWindowHandle, App, Entity, KeyBinding, Menu, MenuItem, Window};
use vaio_core::{
    domain::job::JobState,
    i18n::{tr, Language, Text},
};

actions!(desktop, [Quit]);

#[derive(Debug, PartialEq, Eq)]
pub enum QuitDecision {
    QuitNow,
    AskFirst { running: usize },
}

pub fn quit_decision(running_jobs: usize) -> QuitDecision {
    match running_jobs {
        0 => QuitDecision::QuitNow,
        running => QuitDecision::AskFirst { running },
    }
}

pub fn closing_last_window_quits() -> bool {
    cfg!(not(target_os = "macos"))
}

pub fn should_open_on_reopen(open_windows: usize) -> bool {
    open_windows == 0
}

pub(crate) fn set_quit_menu(language: Language, cx: &App) {
    cx.set_menus([Menu::new(tr(language, Text::AppTitle))
        .items([MenuItem::action(tr(language, Text::QuitMenu), Quit)])]);
}

/// Registers the shared keyboard and application-menu action.
pub fn register_quit_action(
    state: Entity<AppState>,
    open_window: fn(&mut App) -> Option<AnyWindowHandle>,
    language: impl Fn() -> Language + 'static,
    quit: fn(&mut App),
    cx: &mut App,
) {
    let shortcut = if cfg!(target_os = "macos") {
        "cmd-q"
    } else {
        "ctrl-q"
    };
    cx.bind_keys([KeyBinding::new(shortcut, Quit, None)]);
    set_quit_menu(language(), cx);
    cx.on_action(move |_: &Quit, cx| {
        let running_jobs = state.read(cx).running_job_count();
        match quit_decision(running_jobs) {
            QuitDecision::QuitNow => quit(cx),
            QuitDecision::AskFirst { running } => {
                let jobs = state
                    .read(cx)
                    .jobs()
                    .iter()
                    .filter_map(|job| {
                        let job_state = job.state()?;
                        matches!(job_state, JobState::Queued | JobState::Running).then(|| {
                            QuitJobRow {
                                name: job
                                    .video_name()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| format!("#{}", job.id().0)),
                                progress: job.progress(),
                                percent: row_percent(job_state, job.progress()).unwrap_or(0),
                            }
                        })
                    })
                    .collect();
                let language = language();
                // A key binding can dispatch while GPUI has the window on its update stack.
                cx.defer(move |cx| {
                    let window = cx
                        .active_window()
                        .or_else(|| cx.windows().first().copied())
                        .or_else(|| open_window(cx));
                    if let Some(window) = window {
                        let _ = window.update(cx, |_, window, cx| {
                            window.activate_window();
                            QuitDialog::open(language, running, jobs, quit, window, cx);
                        });
                    }
                });
            }
        }
    });
}

/// Allows a native close to proceed immediately, or vetoes it while the question is open.
pub fn confirm_window_close(
    running_jobs: usize,
    language: Language,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    match quit_decision(running_jobs) {
        QuitDecision::QuitNow => true,
        QuitDecision::AskFirst { running } => {
            QuitDialog::open(language, running, vec![], |cx| cx.quit(), window, cx);
            false
        }
    }
}
