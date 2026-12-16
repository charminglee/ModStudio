use super::*;

#[test]
fn samples_share_the_same_deadline_at_different_refresh_rates() {
    let start = Instant::now();
    let motion = Motion::new(250, Easing::Standard);
    for hz in [60, 120, 144] {
        let mut scalar = ScalarTransition::new(0.);
        let mut enter = OneShotTransition::start(start, motion);
        for index in 0..hz / 4 {
            let now = start + Duration::from_secs_f64(f64::from(index) / f64::from(hz));
            scalar.set_target(1., motion, now);
            assert!(scalar.advance(now) && enter.advance(now));
            assert_eq!(scalar.value(now), enter.sample(now));
        }
        let end = start + motion.duration;
        assert!(!scalar.advance(end) && !enter.advance(end));
        assert_eq!(scalar.value(end), 1.);
        assert_eq!(enter.sample(end), 1.);
    }
}

#[test]
fn changes_direction_without_a_jump_and_tracks_selection() {
    let start = Instant::now();
    let motion = Motion::new(240, Easing::Standard);
    let now = start + Duration::from_millis(50);
    let mut scalar = ScalarTransition::new(0.);
    scalar.set_target(1., motion, start);
    let mid = scalar.value(now);
    assert!((0.1..1.0).contains(&mid));
    scalar.set_target(0., motion, now);
    assert_eq!(scalar.value(now), mid);
    scalar.set_target(0., Motion::new(0, Easing::Linear), now);
    assert!(!scalar.advance(now));
    assert_eq!(scalar.value(now), 0.);

    let mut nav = NavHighlightState::default();
    nav.sync_target(Some("a"), Some((0., 0., 100., 40.)), motion, start);
    assert!(!nav.is_active(start));
    nav.sync_target(Some("b"), Some((200., 0., 90., 40.)), motion, start);
    assert!(nav.is_active(now));
    let (x, _, w, _) = nav.sample(now).unwrap();
    assert!((0.0..200.).contains(&x) && (90.0..100.).contains(&w));
    nav.sync_target(None, None, motion, now);
    assert!(nav.sample(now).is_none() && !nav.advance(now));
}

#[test]
fn presence_transition_supports_exit_and_interrupted_reopen() {
    let t0 = Instant::now();
    let mut p = PresenceTransition::new(PresenceMotion {
        enter: Motion::new(200, Easing::Standard),
        exit: Motion::new(160, Easing::EaseIn),
    });

    p.open("panel", t0);
    assert!(p.is_open());
    let f_mid = p.sample(t0 + Duration::from_millis(100)).unwrap();
    assert!(f_mid.entering && f_mid.progress > 0.5 && f_mid.progress < 1.0);

    // 进场完成转为稳态
    assert!(!p.advance(t0 + Duration::from_millis(210)));
    let f_done = p.sample(t0 + Duration::from_millis(210)).unwrap();
    assert!(!f_done.entering && !f_done.exiting && (f_done.progress - 1.0).abs() < 1e-4);

    // 退场期间保留快照
    let t_close = t0 + Duration::from_millis(250);
    p.close(t_close);
    assert!(!p.is_open());
    assert!(p.is_mounted());
    let f_exit = p.sample(t_close + Duration::from_millis(80)).unwrap();
    assert!(f_exit.exiting && f_exit.progress > 0.0 && f_exit.progress < 1.0);
    let exit_progress = f_exit.progress;

    // 退场中途重新打开应从当前进度无缝反向弹回，避免归零闪烁
    let t_reopen = t_close + Duration::from_millis(80);
    p.open("panel", t_reopen);
    let f_reopen = p.sample(t_reopen).unwrap();
    assert!(f_reopen.entering);
    assert!((f_reopen.progress - exit_progress).abs() < 0.02);

    p.dismiss();
    assert!(!p.is_mounted());
}

#[test]
fn release_snapshot_when_exit_finishes() {
    let now = Instant::now();
    let motion = Motion::new(200, Easing::Linear);
    let mut layer = PresenceTransition::new(PresenceMotion {
        enter: motion,
        exit: motion,
    });
    layer.open("一", now);
    layer.close(now);
    assert!(!layer.is_open() && layer.active_mut().is_none());
    assert!(layer.sample(now).unwrap().exiting);
    assert!(!layer.advance(now + motion.duration));
    assert!(layer.value().is_none());
    layer.snap_present("二");
    layer.close(now);
    layer.close(now + Duration::from_millis(100));
    assert!(!layer.advance(now + motion.duration));
    assert!(!layer.is_mounted());
}

#[test]
fn stagger_caps_delays_and_stops_after_the_last_item() {
    let start = Instant::now();
    let stagger = crate::theme::fixture::definition().motion.stagger;
    let mut list = OneShotTransition::staggered(start, stagger);
    for (index, delay) in [0, 24, 48, 72, 72, 72].into_iter().enumerate() {
        let now = start + Duration::from_millis(delay);
        assert_eq!(list.item(now, index), 0.);
        assert!(list.item(now + Duration::from_millis(4), index) > 0.);
    }
    assert_eq!(list.item(start, 6), 1.);
    assert!(list.advance(start + stagger.item.duration));
    assert!(!list.advance(start + stagger.item.duration + stagger.max_delay));
}
