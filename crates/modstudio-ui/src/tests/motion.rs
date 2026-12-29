use super::*;

#[test]
fn reversing_a_modal_preserves_position_and_disables_outgoing_mutation() {
    let start = Instant::now();
    let mut layer = PresenceTransition::new(PresenceMotion {
        enter: Motion::new(200, Easing::Linear),
        exit:  Motion::new(100, Easing::Linear),
    });
    layer.snap_present("旧内容");
    layer.close(start);
    let halfway = start + Duration::from_millis(50);
    assert!(layer.active_mut().is_none());
    let frame = layer.sample(halfway).unwrap();
    assert!(frame.exiting);
    assert_eq!(*frame.value, "旧内容");
    assert_eq!(frame.progress, 0.5);
    layer.open("新内容", halfway);
    assert_eq!(layer.sample(halfway).unwrap().progress, 0.5);
    assert!(!layer.advance(halfway + Duration::from_millis(100)));
    assert_eq!(layer.active_mut().copied(), Some("新内容"));
}

#[test]
fn same_frame_dismissal_holds_the_input_barrier_until_the_exit_finishes() {
    let start = Instant::now();
    let motion = Motion::new(200, Easing::Linear);
    let mut layer = PresenceTransition::new(PresenceMotion {
        enter: motion,
        exit:  motion,
    });
    layer.open((), start);
    layer.close(start);
    assert!(layer.sample(start).unwrap().exiting);
    assert!(layer.is_mounted() && !layer.is_open());
    layer.close(start + Duration::from_millis(25));
    assert!(!layer.advance(start + Duration::from_millis(31)));
    assert!(!layer.is_mounted());
}

#[test]
fn only_the_first_rows_are_staggered_and_delay_is_bounded() {
    let start = Instant::now();
    let mut list = OneShotTransition::staggered(
        start,
        Stagger {
            item:      Motion::new(300, Easing::Standard),
            step:      Duration::from_millis(24),
            max_delay: Duration::from_millis(72),
            limit:     6,
        },
    );
    for (index, delay) in [0, 24, 48, 72, 72, 72].into_iter().enumerate() {
        let now = start + Duration::from_millis(delay);
        assert_eq!(list.item(now, index), 0.);
        assert!(list.item(now + Duration::from_millis(1), index) > 0.);
    }
    assert_eq!(list.item(start, 6), 1.);
    assert!(list.advance(start + Duration::from_millis(371)));
    assert!(!list.advance(start + Duration::from_millis(372)));
}

#[test]
fn repeated_targets_keep_their_deadline_and_hover_reverses_without_jumping() {
    let start = Instant::now();
    let motion = Motion::new(200, Easing::Linear);
    let mut bank = InteractionMotionBank::default();
    bank.set_hover("行", true, motion, motion, start);
    let mid = start + Duration::from_millis(100);
    bank.set_hover("行", true, motion, motion, mid);
    let end = mid + Duration::from_millis(100);
    assert!(!bank.advance(end));
    assert_eq!(bank.sample("行", end).hover_fast, 1.);
    bank.set_hover("行", false, motion, motion, end);
    let reverse = end + Duration::from_millis(100);
    bank.set_hover("行", true, motion, motion, reverse);
    assert_eq!(bank.sample("行", reverse).hover_fast, 0.5);
    assert!(bank.advance(reverse));
}

#[test]
fn zero_duration_finishes_without_requesting_another_frame() {
    let start = Instant::now();
    let motion = Motion::new(0, Easing::Emphasized);
    let mut layer = PresenceTransition::new(PresenceMotion {
        enter: motion,
        exit:  motion,
    });
    layer.open((), start);
    assert_eq!(layer.sample(start).unwrap().progress, 1.);
    assert!(!layer.advance(start));
    layer.close(start);
    assert!(!layer.is_mounted());
}
