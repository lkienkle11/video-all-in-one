//! A watchdog for the window tests: it names the phase a stuck test is in and fails it, so a hang
//! on one CI runner shows where it happens instead of running into the 10 minute limit.
//!
//! A test marks its phases with `phase("probe")`; the guard prints how long the phase took when
//! it ends. A thread started by the first phase checks every 5 seconds: a test older than
//! `LIMIT` gets a report on stderr (its phase stack and the seconds spent in each phase), and
//! the next phase it starts panics. A test that stays stuck inside one native call can not be
//! interrupted, so after `GRACE` more seconds the whole test binary exits with code 101.
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    thread::{self, ThreadId},
    time::{Duration, Instant},
};

pub const LIMIT: Duration = Duration::from_secs(90);
pub const GRACE: Duration = Duration::from_secs(30);

struct Entry {
    test: String,
    started: Instant,
    open: Vec<(&'static str, Instant)>,
    done: Vec<(&'static str, Duration)>,
    reported: bool,
}

pub struct Due {
    pub report: String,
    pub exit: bool,
}

#[derive(Default)]
pub struct Ledger {
    entries: HashMap<ThreadId, Entry>,
}

impl Ledger {
    /// Starts a phase of `test`; returns a message when the test is already over the limit.
    pub fn begin(
        &mut self,
        id: ThreadId,
        test: &str,
        phase: &'static str,
        now: Instant,
    ) -> Option<String> {
        let entry = self.entries.entry(id).or_insert_with(|| Entry {
            test: test.to_owned(),
            started: now,
            open: Vec::new(),
            done: Vec::new(),
            reported: false,
        });
        entry.open.push((phase, now));
        (now.duration_since(entry.started) > LIMIT).then(|| entry.describe(now))
    }

    /// Ends the innermost phase and returns the timing line to print.
    pub fn end(&mut self, id: ThreadId, now: Instant) -> Option<String> {
        let entry = self.entries.get_mut(&id)?;
        let (phase, since) = entry.open.pop()?;
        let took = now.duration_since(since);
        entry.done.push((phase, took));
        Some(format!(
            "[timing] {}: {phase} took {:.2}s",
            entry.test,
            took.as_secs_f64()
        ))
    }

    /// Forgets a test whose thread has finished.
    pub fn finish(&mut self, id: ThreadId) {
        self.entries.remove(&id);
    }

    /// Reports each test over `LIMIT` once, and asks to exit when one is still running after
    /// `LIMIT + GRACE`.
    pub fn due(&mut self, now: Instant) -> Vec<Due> {
        let mut due = Vec::new();
        for entry in self.entries.values_mut() {
            let age = now.duration_since(entry.started);
            if age > LIMIT + GRACE {
                due.push(Due {
                    report: entry.describe(now),
                    exit: true,
                });
            } else if age > LIMIT && !entry.reported {
                entry.reported = true;
                due.push(Due {
                    report: entry.describe(now),
                    exit: false,
                });
            }
        }
        due
    }
}

impl Entry {
    fn describe(&self, now: Instant) -> String {
        let stack: Vec<String> = self
            .open
            .iter()
            .map(|(phase, since)| {
                format!(
                    "{phase} ({:.1}s so far)",
                    now.duration_since(*since).as_secs_f64()
                )
            })
            .collect();
        let done: Vec<String> = self
            .done
            .iter()
            .map(|(phase, took)| format!("{phase} {:.2}s", took.as_secs_f64()))
            .collect();
        format!(
            "[watchdog] test {} has run {:.0}s. In phase: {}. Finished phases: {}",
            self.test,
            now.duration_since(self.started).as_secs_f64(),
            if stack.is_empty() {
                "none (between phases)".to_owned()
            } else {
                stack.join(" > ")
            },
            if done.is_empty() {
                "none".to_owned()
            } else {
                done.join(", ")
            },
        )
    }
}

fn ledger() -> &'static Mutex<Ledger> {
    static LEDGER: OnceLock<Mutex<Ledger>> = OnceLock::new();
    LEDGER.get_or_init(|| {
        thread::Builder::new()
            .name("test-watchdog".into())
            .spawn(|| loop {
                thread::sleep(Duration::from_secs(5));
                let due = ledger().lock().unwrap().due(Instant::now());
                for item in due {
                    eprintln!("{}", item.report);
                    if item.exit {
                        eprintln!(
                            "[watchdog] the test is stuck inside one call: exiting the test binary"
                        );
                        std::process::exit(101);
                    }
                }
            })
            .unwrap();
        Mutex::new(Ledger::default())
    })
}

struct Registered(ThreadId);
impl Drop for Registered {
    fn drop(&mut self) {
        if let Ok(mut ledger) = ledger().lock() {
            ledger.finish(self.0);
        }
    }
}
thread_local! {
    static REGISTERED: Registered = Registered(thread::current().id());
}

/// Marks the start of a phase of the running test; the timing line prints when it is dropped.
/// Panics (failing the test) when the test has already run longer than `LIMIT`.
pub fn phase(name: &'static str) -> Phase {
    REGISTERED.with(|_| ());
    let current = thread::current();
    let message = ledger().lock().unwrap().begin(
        current.id(),
        current.name().unwrap_or("unnamed"),
        name,
        Instant::now(),
    );
    if let Some(message) = message {
        eprintln!("{message}");
        panic!("{message}");
    }
    Phase
}

/// The phases the running test has finished so far, in order (used to check the helpers mark them).
pub fn finished_phases() -> Vec<&'static str> {
    let id = thread::current().id();
    ledger()
        .lock()
        .unwrap()
        .entries
        .get(&id)
        .map(|entry| entry.done.iter().map(|(phase, _)| *phase).collect())
        .unwrap_or_default()
}

pub struct Phase;
impl Drop for Phase {
    fn drop(&mut self) {
        let line = ledger()
            .lock()
            .ok()
            .and_then(|mut ledger| ledger.end(thread::current().id(), Instant::now()));
        if let Some(line) = line {
            eprintln!("{line}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> ThreadId {
        thread::current().id()
    }

    #[test]
    fn a_report_names_the_test_the_open_phase_and_the_finished_phases() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        ledger.begin(id(), "t_rows", "fixture", t0);
        ledger.end(id(), t0 + Duration::from_secs(4));
        ledger.begin(id(), "t_rows", "probe", t0 + Duration::from_secs(4));
        let due = ledger.due(t0 + Duration::from_secs(100));
        assert_eq!(due.len(), 1);
        assert!(!due[0].exit);
        let report = &due[0].report;
        assert!(report.contains("t_rows"), "{report}");
        assert!(
            report.contains("In phase: probe (96.0s so far)"),
            "{report}"
        );
        assert!(report.contains("fixture 4.00s"), "{report}");
    }

    #[test]
    fn a_test_under_the_limit_is_not_reported_and_a_report_comes_once() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        ledger.begin(id(), "t", "fixture", t0);
        assert!(ledger.due(t0 + Duration::from_secs(89)).is_empty());
        assert_eq!(ledger.due(t0 + Duration::from_secs(91)).len(), 1);
        assert!(ledger.due(t0 + Duration::from_secs(95)).is_empty());
    }

    #[test]
    fn a_test_stuck_past_the_grace_asks_the_process_to_exit() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        ledger.begin(id(), "t", "probe", t0);
        ledger.due(t0 + Duration::from_secs(91));
        let due = ledger.due(t0 + Duration::from_secs(125));
        assert!(due.len() == 1 && due[0].exit);
    }

    #[test]
    fn starting_a_phase_after_the_limit_fails_and_a_finished_test_is_forgotten() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        assert!(ledger.begin(id(), "t", "a", t0).is_none());
        let late = t0 + Duration::from_secs(91);
        assert!(ledger.begin(id(), "t", "b", late).is_some());
        ledger.finish(id());
        assert!(ledger.due(late + Duration::from_secs(100)).is_empty());
    }

    #[test]
    fn a_test_that_never_leaves_its_setup_phase_is_reported_as_setup() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        ledger.begin(id(), "t_open", "setup", t0);
        let due = ledger.due(t0 + Duration::from_secs(95));
        assert_eq!(due.len(), 1);
        assert!(
            due[0].report.contains("In phase: setup (95.0s so far)"),
            "{}",
            due[0].report
        );
    }

    #[test]
    fn ending_a_phase_prints_its_duration() {
        let mut ledger = Ledger::default();
        let t0 = Instant::now();
        ledger.begin(id(), "t", "probe", t0);
        let line = ledger.end(id(), t0 + Duration::from_millis(1500)).unwrap();
        assert_eq!(line, "[timing] t: probe took 1.50s");
    }
}
