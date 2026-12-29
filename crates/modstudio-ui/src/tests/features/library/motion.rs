use std::time::Duration;

use super::*;

use crate::themes;
#[test]
fn mod_list_flip_clamps_travel_and_resets_across_categories() {
    let t0 = Instant::now();
    let reorder = themes::resolve(&themes::registry().get(&themes::DEFAULT_THEME.into()).unwrap())
        .motion
        .reorder;
    let mut flip = ModListFlipTracker::new(reorder);

    flip.sync_positions("娜娜莉", vec![("a".into(), 0.0), ("b".into(), 120.0)], t0);
    // 同分类内 b 从 120 上移至 20，位移差 +100 应被限幅到 +32px
    let t1 = t0 + Duration::from_millis(20);
    flip.sync_positions("娜娜莉", vec![("b".into(), 20.0)], t1);
    let (dy, op) = flip.sample("b", t1).expect("b should animate");
    assert!((dy - 32.0).abs() < 0.01);
    assert!((op - 0.72).abs() < 0.01);

    // 动画结束后自动清理
    assert!(!flip.advance(t1 + reorder.duration + Duration::from_millis(1)));
    assert!(flip.sample("b", t1 + reorder.duration).is_none());

    // 跨分类切换不应触发 FLIP
    let t2 = t1 + Duration::from_millis(400);
    flip.sync_positions("薄荷", vec![("b".into(), 200.0)], t2);
    assert!(flip.sample("b", t2).is_none());
}

#[test]
fn mod_status_tracker_triggers_only_on_status_change() {
    let t0 = Instant::now();
    let motion = themes::resolve(&themes::registry().get(&themes::DEFAULT_THEME.into()).unwrap()).motion;
    let mut tracker = ModStatusTransitionTracker::new(&motion);
    tracker.sync_mods(vec![("m1".into(), ModStatusKind::Uninstalled)], t0);
    assert!(tracker.sample("m1", t0).is_none());

    let t1 = t0 + Duration::from_millis(50);
    tracker.sync_mods(vec![("m1".into(), ModStatusKind::Installed)], t1);
    let (prev, color_t, alpha) = tracker
        .sample("m1", t1 + Duration::from_millis(70))
        .expect("status change should animate");
    assert_eq!(prev, ModStatusKind::Uninstalled);
    assert!(color_t > 0.3 && color_t < 1.0);
    assert!(alpha > 0.4 && alpha < 1.0);

    assert!(!tracker.advance(t1 + motion.tint.duration + Duration::from_millis(1)));
    assert!(tracker.sample("m1", t1 + motion.tint.duration).is_none());
}
