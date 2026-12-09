//! Unit tests of the seek tolerance and the end-seek settle rule.
use super::*;

#[test]
fn the_tolerance_follows_the_frame_rate_within_bounds() {
    let long = TimeMs(60_000);
    assert_eq!(frame_tolerance_ms(Some(25.), long), 40);
    assert_eq!(frame_tolerance_ms(Some(10.), long), 100);
    assert_eq!(frame_tolerance_ms(Some(24.), long), 42);
    assert_eq!(frame_tolerance_ms(Some(120.), long), 40);
}

#[test]
fn a_very_low_frame_rate_is_capped_by_250_ms_and_a_fifth_of_the_clip() {
    assert_eq!(frame_tolerance_ms(Some(0.2), TimeMs(60_000)), 250);
    assert_eq!(frame_tolerance_ms(Some(0.2), TimeMs(1_000)), 200);
    assert_eq!(frame_tolerance_ms(Some(0.05), TimeMs(60_000)), 40);
}

#[test]
fn a_missing_or_malformed_frame_rate_falls_back_to_40_ms() {
    let long = TimeMs(60_000);
    for fps in [
        None,
        Some(0.),
        Some(-5.),
        Some(f64::NAN),
        Some(f64::INFINITY),
        Some(1e-308),
        Some(1e12),
    ] {
        assert_eq!(frame_tolerance_ms(fps, long), 40, "{fps:?}");
    }
}

#[test]
fn a_frame_that_stays_far_from_a_normal_seek_target_never_settles() {
    let t0 = Instant::now();
    let mut settle = Settle::new(false);
    for ms in (0..2_000).step_by(10) {
        let now = t0 + Duration::from_millis(ms);
        assert!(!settle.observe(now, t0, Some(TimeMs(0)), true));
    }
}

#[test]
fn an_end_seek_settles_after_200_ms_of_the_same_frame_and_position() {
    let t0 = Instant::now();
    let mut settle = Settle::new(true);
    assert!(!settle.observe(t0, t0, Some(TimeMs(2_000)), true));
    assert!(!settle.observe(
        t0 + Duration::from_millis(199),
        t0,
        Some(TimeMs(2_000)),
        true
    ));
    assert!(settle.observe(
        t0 + Duration::from_millis(200),
        t0,
        Some(TimeMs(2_000)),
        true
    ));
}

#[test]
fn a_new_frame_or_position_restarts_the_settle_count() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut settle = Settle::new(true);
    assert!(!settle.observe(t0, t0, Some(TimeMs(2_000)), true));
    // A new frame arrives just before the 200 ms mark: the count starts over.
    assert!(!settle.observe(t0 + ms(199), t0 + ms(150), Some(TimeMs(2_000)), true));
    assert!(!settle.observe(t0 + ms(250), t0 + ms(150), Some(TimeMs(2_000)), true));
    // A moved position restarts it too.
    assert!(!settle.observe(t0 + ms(300), t0 + ms(150), Some(TimeMs(2_040)), true));
    assert!(!settle.observe(t0 + ms(499), t0 + ms(150), Some(TimeMs(2_040)), true));
    assert!(settle.observe(t0 + ms(500), t0 + ms(150), Some(TimeMs(2_040)), true));
}

#[test]
fn an_end_seek_needs_a_known_position_and_a_fresh_frame() {
    let t0 = Instant::now();
    let mut settle = Settle::new(true);
    for ms in (0..1_000).step_by(10) {
        let now = t0 + Duration::from_millis(ms);
        assert!(!settle.observe(now, t0, None, true));
        assert!(!settle.observe(now, t0, Some(TimeMs(2_000)), false));
    }
}

#[test]
fn only_a_seek_at_or_near_the_end_is_an_end_seek() {
    let clip = TimeMs(20_000);
    assert!(!is_end_seek(TimeMs(0), clip, 40));
    assert!(!is_end_seek(TimeMs(19_900), clip, 40));
    assert!(is_end_seek(TimeMs(19_920), clip, 40));
    assert!(is_end_seek(clip, clip, 40));
    assert!(is_end_seek(TimeMs(20_001), clip, 40));
}

#[test]
fn the_tolerance_never_drops_below_40_ms_even_for_a_tiny_clip() {
    assert_eq!(frame_tolerance_ms(Some(25.), TimeMs(100)), 40);
    assert_eq!(frame_tolerance_ms(Some(25.), TimeMs(4)), 40);
    assert_eq!(frame_tolerance_ms(None, TimeMs(0)), 40);
}
