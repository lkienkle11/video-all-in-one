use super::toasts::*;
use std::time::Duration;

fn spec(level: Level, message: &str) -> ToastSpec {
    ToastSpec {
        level,
        title: None,
        message: message.to_string(),
        group: None,
        actions: Vec::new(),
    }
}

fn grouped(level: Level, message: &str, group: &'static str) -> ToastSpec {
    ToastSpec {
        group: Some(group),
        ..spec(level, message)
    }
}

fn with_action(level: Level, message: &str, action: &str) -> ToastSpec {
    ToastSpec {
        actions: vec![action.to_string()],
        ..spec(level, message)
    }
}

#[test]
fn duration_for_clamps_and_applies_floors() {
    assert_eq!(duration_for(Level::Info, 0, false), Duration::from_secs(4));
    assert_eq!(
        duration_for(Level::Success, 33, false),
        Duration::from_secs(4)
    );
    assert_eq!(duration_for(Level::Info, 50, false), Duration::from_secs(5));
    assert_eq!(
        duration_for(Level::Info, 100, false),
        Duration::from_secs(8)
    );
    assert_eq!(
        duration_for(Level::Info, 200, false),
        Duration::from_secs(10)
    );
    assert_eq!(
        duration_for(Level::Info, usize::MAX, false),
        Duration::from_secs(10)
    );

    assert_eq!(
        duration_for(Level::Warning, 0, false),
        Duration::from_secs(6)
    );
    assert_eq!(
        duration_for(Level::Warning, 50, false),
        Duration::from_secs(6)
    );
    assert_eq!(
        duration_for(Level::Warning, 100, false),
        Duration::from_secs(8)
    );
    assert_eq!(
        duration_for(Level::Warning, 200, false),
        Duration::from_secs(10)
    );

    assert_eq!(duration_for(Level::Error, 0, false), Duration::from_secs(8));
    assert_eq!(
        duration_for(Level::Error, 80, false),
        Duration::from_secs(8)
    );
    assert_eq!(
        duration_for(Level::Error, 110, false),
        Duration::from_millis(8_600)
    );
    assert_eq!(
        duration_for(Level::Error, 200, false),
        Duration::from_secs(10)
    );

    assert_eq!(duration_for(Level::Info, 0, true), Duration::from_secs(10));
    assert_eq!(
        duration_for(Level::Warning, 0, true),
        Duration::from_secs(10)
    );
    assert_eq!(duration_for(Level::Error, 0, true), Duration::from_secs(10));
}

#[test]
fn held_toast_does_not_count_down() {
    let mut q = ToastQueue::default();
    let id = q.push(spec(Level::Info, "short"));
    assert_eq!(q.visible().len(), 1);
    assert!((q.visible()[0].2 - 1.0).abs() < f32::EPSILON);

    assert!(q.tick(Duration::from_secs(1)).is_empty());
    assert!((q.visible()[0].2 - 0.75).abs() < 1e-6);

    q.hold(id, true);
    assert!(q.tick(Duration::from_secs(5)).is_empty());
    assert_eq!(q.visible().len(), 1);
    assert!((q.visible()[0].2 - 0.75).abs() < 1e-6);

    q.hold(id, false);
    assert!(q.tick(Duration::from_secs(2)).is_empty());
    assert!((q.visible()[0].2 - 0.25).abs() < 1e-6);

    assert_eq!(q.tick(Duration::from_secs(1)), vec![id]);
    assert!(q.visible().is_empty());
}

#[test]
fn fourth_info_evicts_oldest_unheld_info_or_success() {
    let mut q = ToastQueue::default();
    let id1 = q.push(spec(Level::Info, "one"));
    let id2 = q.push(spec(Level::Success, "two"));
    let id3 = q.push(spec(Level::Info, "three"));
    assert_eq!(
        q.visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>(),
        vec![id1, id2, id3]
    );

    let id4 = q.push(spec(Level::Info, "four"));
    assert_eq!(
        q.visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>(),
        vec![id2, id3, id4]
    );

    q.hold(id2, true);
    let id5 = q.push(spec(Level::Info, "five"));
    assert_eq!(
        q.visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>(),
        vec![id2, id4, id5]
    );
}

#[test]
fn protected_toasts_queue_newcomer_and_promote_after_dismiss_or_expiry() {
    let mut q = ToastQueue::default();
    let err_id = q.push(spec(Level::Error, "err"));
    let warn_id = q.push(spec(Level::Warning, "warn"));
    let act_id = q.push(with_action(Level::Info, "deleted", "Undo"));

    let queued_info = q.push(spec(Level::Info, "queued info"));
    let queued_success = q.push(spec(Level::Success, "queued success"));

    let visible_ids = |q: &ToastQueue| {
        q.visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>()
    };

    assert_eq!(visible_ids(&q), vec![err_id, warn_id, act_id]);

    assert!(q.tick(Duration::from_secs(5)).is_empty());
    assert_eq!(visible_ids(&q), vec![err_id, warn_id, act_id]);

    q.dismiss(err_id);
    assert_eq!(visible_ids(&q), vec![warn_id, act_id, queued_info]);
    assert!((q.visible()[2].2 - 1.0).abs() < f32::EPSILON);

    let expired = q.tick(Duration::from_secs(1));
    assert_eq!(expired, vec![warn_id]);
    assert_eq!(visible_ids(&q), vec![act_id, queued_info, queued_success]);
    assert!((q.visible()[1].2 - 0.75).abs() < 1e-6);
    assert!((q.visible()[2].2 - 1.0).abs() < f32::EPSILON);
}

#[test]
fn same_group_replaces_in_place_and_restarts_timer() {
    let mut q = ToastQueue::default();
    let id1 = q.push(grouped(Level::Info, "first", "export"));
    let id2 = q.push(spec(Level::Info, "middle"));
    let id3 = q.push(grouped(Level::Warning, "third", "probe"));

    assert!(q.tick(Duration::from_secs(2)).is_empty());
    assert!((q.visible()[0].2 - 0.5).abs() < 1e-6);

    q.hold(id1, true);
    let id4 = q.push(grouped(Level::Success, "replaced", "export"));
    assert_eq!(id4, id1);
    let visible = q.visible();
    assert_eq!(visible.len(), 3);
    assert_eq!(visible[0].0, id1);
    assert_eq!(visible[0].1.message, "replaced");
    assert_eq!(visible[0].1.level, Level::Success);
    assert!((visible[0].2 - 1.0).abs() < f32::EPSILON);
    assert_eq!(visible[1].0, id2);
    assert_eq!(visible[2].0, id3);

    // Unrelated id2 expires after 2s more, while replaced id1 restarted its 4s timer and stays held.
    assert_eq!(q.tick(Duration::from_secs(2)), vec![id2]);
    assert!((q.visible()[0].2 - 1.0).abs() < f32::EPSILON);

    q.hold(id1, false);
    assert_eq!(q.tick(Duration::from_secs(2)), vec![id3]);
    assert!((q.visible()[0].2 - 0.5).abs() < 1e-6);
}

#[test]
fn same_group_replaces_queued_toast_without_duplicating() {
    let mut q = ToastQueue::default();
    let e1 = q.push(spec(Level::Error, "e1"));
    let e2 = q.push(spec(Level::Error, "e2"));
    let e3 = q.push(spec(Level::Error, "e3"));
    let q1 = q.push(grouped(Level::Info, "old queued", "batch"));
    q.hold(q1, true);
    let q2 = q.push(grouped(Level::Info, "new queued", "batch"));
    assert_eq!(q2, q1);

    q.dismiss(e1);
    q.dismiss(e2);
    let visible = q.visible();
    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0].0, e3);
    assert_eq!(visible[1].0, q1);
    assert_eq!(visible[1].1.message, "new queued");

    // Hold carried over on the queued replacement too.
    assert!(q.tick(Duration::from_secs(5)).is_empty());
    assert_eq!(q.visible().len(), 2);
}

#[test]
fn dismiss_queued_toast_removes_it_before_promotion() {
    let mut q = ToastQueue::default();
    let e1 = q.push(spec(Level::Error, "e1"));
    let _e2 = q.push(spec(Level::Error, "e2"));
    let _e3 = q.push(spec(Level::Error, "e3"));
    let q1 = q.push(spec(Level::Info, "skip me"));
    let q2 = q.push(spec(Level::Info, "show me"));

    q.dismiss(q1);
    q.dismiss(e1);
    assert_eq!(q.visible()[2].0, q2);
}

#[test]
fn log_keeps_50_newest_first_including_queued() {
    let mut q = ToastQueue::default();
    for i in 1..=55 {
        // Errors are never evicted, so 4..=55 are queued while 1..=3 are visible.
        q.push(spec(Level::Error, &format!("msg-{i}")));
    }

    let messages: Vec<&str> = q.log().map(|s| s.message.as_str()).collect();
    assert_eq!(messages.len(), 50);
    assert_eq!(messages.first().copied(), Some("msg-55"));
    assert_eq!(messages.last().copied(), Some("msg-6"));
}

#[test]
fn newcomer_queues_behind_waiting_toasts_and_serves_fifo() {
    let mut q = ToastQueue::default();
    let e1 = q.push(spec(Level::Error, "e1"));
    let e2 = q.push(spec(Level::Error, "e2"));
    let info1 = q.push(spec(Level::Info, "held info"));
    q.hold(info1, true);

    let q1 = q.push(spec(Level::Info, "waiting first"));
    q.hold(info1, false);
    let q2 = q.push(spec(Level::Info, "newcomer second"));

    let visible_ids = |q: &ToastQueue| {
        q.visible()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect::<Vec<_>>()
    };
    assert_eq!(visible_ids(&q), vec![e1, e2, q1]);

    q.dismiss(e1);
    assert_eq!(visible_ids(&q), vec![e2, q1, q2]);
}

#[test]
fn take_removed_drains_evicted_toast_ids_only() {
    let mut q = ToastQueue::default();
    let id1 = q.push(spec(Level::Info, "one"));
    let id2 = q.push(spec(Level::Success, "two"));
    let id3 = q.push(spec(Level::Info, "three"));
    assert!(q.take_removed().is_empty());

    let _id4 = q.push(spec(Level::Info, "four"));
    q.hold(id2, true);
    let _id5 = q.push(spec(Level::Info, "five"));
    assert_eq!(q.take_removed(), vec![id1, id3]);
    assert!(q.take_removed().is_empty());

    // Manual dismiss and timer expiry do not appear in take_removed.
    q.dismiss(id2);
    let _ = q.tick(Duration::from_secs(10));
    assert!(q.take_removed().is_empty());
}

#[test]
fn group_replacements_update_log_in_place_preserving_earlier_error() {
    let mut q = ToastQueue::default();
    q.push(spec(Level::Error, "earlier error"));
    q.push(grouped(Level::Info, "progress 0", "export"));
    for i in 1..=60 {
        q.push(grouped(Level::Info, &format!("progress {i}"), "export"));
    }

    let messages: Vec<&str> = q.log().map(|s| s.message.as_str()).collect();
    assert_eq!(messages, vec!["progress 60", "earlier error"]);
}
