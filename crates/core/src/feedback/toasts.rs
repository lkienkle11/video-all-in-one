//! Bounded toast queue, auto-dismiss timers, eviction and activity log.

use std::collections::VecDeque;
use std::time::Duration;

const MAX_VISIBLE: usize = 3;
const MAX_LOG: usize = 50;
const BASE_DURATION_MS: u64 = 2_000;
const MS_PER_CHAR: u64 = 60;
const MIN_DURATION_MS: u64 = 4_000;
const MAX_DURATION_MS: u64 = 10_000;
const WARNING_FLOOR_MS: u64 = 6_000;
const ERROR_FLOOR_MS: u64 = 8_000;
const ACTION_FLOOR_MS: u64 = 10_000;

/// Severity of a toast notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Neutral informational notice.
    Info,
    /// Positive completion notice.
    Success,
    /// Non-fatal cautionary notice.
    Warning,
    /// Failure notice.
    Error,
}

/// Content and grouping metadata for a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastSpec {
    /// Severity level, controlling minimum duration and eviction eligibility.
    pub level: Level,
    /// Optional short heading shown above the message.
    pub title: Option<String>,
    /// Main toast body.
    pub message: String,
    /// Optional group key; a new toast with the same group replaces the active one in place.
    pub group: Option<&'static str>,
    /// Optional action button label; action toasts are protected from eviction and last at least 10 s.
    pub action: Option<String>,
}

/// Identifier assigned to each pushed toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToastId(pub u64);

/// Returns how long a toast stays visible before expiring.
pub fn duration_for(level: Level, characters: usize, has_action: bool) -> Duration {
    let char_ms = u64::try_from(characters)
        .unwrap_or(u64::MAX)
        .saturating_mul(MS_PER_CHAR);
    let clamped_ms = BASE_DURATION_MS
        .saturating_add(char_ms)
        .clamp(MIN_DURATION_MS, MAX_DURATION_MS);
    let floor_ms = if has_action {
        ACTION_FLOOR_MS
    } else {
        match level {
            Level::Info | Level::Success => MIN_DURATION_MS,
            Level::Warning => WARNING_FLOOR_MS,
            Level::Error => ERROR_FLOOR_MS,
        }
    };
    Duration::from_millis(clamped_ms.max(floor_ms))
}

#[derive(Debug, Clone)]
struct Entry {
    id: ToastId,
    spec: ToastSpec,
    total: Duration,
    remaining: Duration,
    held: bool,
}

impl Entry {
    fn new(id: ToastId, spec: ToastSpec) -> Self {
        let characters = spec
            .title
            .as_deref()
            .map_or(0, |t| t.chars().count())
            .saturating_add(spec.message.chars().count());
        let total = duration_for(spec.level, characters, spec.action.is_some());
        Self {
            id,
            spec,
            total,
            remaining: total,
            held: false,
        }
    }

    fn is_evictable(&self) -> bool {
        !self.held
            && self.spec.action.is_none()
            && matches!(self.spec.level, Level::Info | Level::Success)
    }

    fn remaining_ratio(&self) -> f32 {
        if self.total.is_zero() {
            0.0
        } else {
            (self.remaining.as_secs_f64() / self.total.as_secs_f64()).clamp(0.0, 1.0) as f32
        }
    }
}

/// Manages visible toasts, pending queue and the 50-entry activity log.
#[derive(Debug, Clone, Default)]
pub struct ToastQueue {
    next_id: u64,
    visible: Vec<Entry>,
    queued: VecDeque<Entry>,
    log: VecDeque<ToastSpec>,
    removed: Vec<ToastId>,
}

impl ToastQueue {
    /// Enqueues or shows a toast, replacing an existing toast in the same group if present.
    pub fn push(&mut self, spec: ToastSpec) -> ToastId {
        if let Some(group) = spec.group {
            if let Some(slot) = self
                .visible
                .iter_mut()
                .find(|e| e.spec.group == Some(group))
                .or_else(|| self.queued.iter_mut().find(|e| e.spec.group == Some(group)))
            {
                let id = slot.id;
                let held = slot.held;
                let mut entry = Entry::new(id, spec.clone());
                entry.held = held;
                *slot = entry;
                self.update_group_log(group, spec);
                return id;
            }
        }

        self.next_id += 1;
        let id = ToastId(self.next_id);
        self.record_log(spec.clone());
        let entry = Entry::new(id, spec);

        self.queued.push_back(entry);
        if self.visible.len() >= MAX_VISIBLE {
            if let Some(idx) = self.evictable_index() {
                let evicted = self.visible.remove(idx);
                self.removed.push(evicted.id);
            }
        }
        self.promote_queued();
        id
    }

    /// Advances un-held visible toast timers by `elapsed` and returns expired toast IDs.
    ///
    /// Promoted toasts from the queue start with a full lifetime (this `tick`'s `elapsed` is not
    /// subtracted from newly promoted entries).
    pub fn tick(&mut self, elapsed: Duration) -> Vec<ToastId> {
        let mut expired = Vec::new();
        self.visible.retain_mut(|entry| {
            if !entry.held {
                entry.remaining = entry.remaining.saturating_sub(elapsed);
            }
            if entry.remaining.is_zero() {
                expired.push(entry.id);
                false
            } else {
                true
            }
        });
        self.promote_queued();
        expired
    }

    /// Pauses or resumes the countdown of a toast (e.g. on hover or keyboard focus).
    pub fn hold(&mut self, id: ToastId, held: bool) {
        if let Some(entry) = self.visible.iter_mut().find(|e| e.id == id) {
            entry.held = held;
        } else if let Some(entry) = self.queued.iter_mut().find(|e| e.id == id) {
            entry.held = held;
        }
    }

    /// Dismisses a visible or queued toast and promotes the next queued toast if a slot opens.
    pub fn dismiss(&mut self, id: ToastId) {
        let before = self.visible.len();
        self.visible.retain(|e| e.id != id);
        if self.visible.len() < before {
            self.promote_queued();
        } else {
            self.queued.retain(|e| e.id != id);
        }
    }

    /// Returns currently visible toasts along with their remaining time ratio in `1.0..=0.0`.
    pub fn visible(&self) -> Vec<(ToastId, &ToastSpec, f32)> {
        self.visible
            .iter()
            .map(|entry| (entry.id, &entry.spec, entry.remaining_ratio()))
            .collect()
    }

    /// Iterates over the activity log, newest first, keeping at most 50 entries.
    pub fn log(&self) -> impl Iterator<Item = &ToastSpec> {
        self.log.iter()
    }

    /// Drains the IDs of toasts removed by eviction since the last call.
    pub fn take_removed(&mut self) -> Vec<ToastId> {
        std::mem::take(&mut self.removed)
    }

    fn record_log(&mut self, spec: ToastSpec) {
        if self.log.len() == MAX_LOG {
            self.log.pop_back();
        }
        self.log.push_front(spec);
    }

    fn update_group_log(&mut self, group: &'static str, spec: ToastSpec) {
        if let Some(existing) = self.log.iter_mut().find(|entry| entry.group == Some(group)) {
            *existing = spec;
        } else {
            self.record_log(spec);
        }
    }

    fn evictable_index(&self) -> Option<usize> {
        self.visible
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.is_evictable())
            .min_by_key(|(_, entry)| entry.id.0)
            .map(|(idx, _)| idx)
    }

    fn promote_queued(&mut self) {
        while self.visible.len() < MAX_VISIBLE {
            let Some(next) = self.queued.pop_front() else {
                break;
            };
            self.visible.push(next);
        }
    }
}
