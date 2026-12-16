use super::*;
use std::time::Duration;
#[test]
fn interaction_bank_transitions_and_prunes_idle_slots() {
    let t0 = Instant::now();
    let motion = crate::theme::fixture::definition().motion;
    let mut bank = InteractionMotionBank::default();

    bank.set_hover("btn-a", true, motion.hover, motion.slide, t0);
    bank.set_press("btn-a", true, motion.press, t0);
    assert!(bank.is_active(t0 + Duration::from_millis(35)));
    let mid = bank.sample("btn-a", t0 + Duration::from_millis(35));
    assert!(mid.hover_fast > 0.1 && mid.hover_fast < 1.0);
    assert!(mid.press > 0.3 && mid.press <= 1.0);
    assert!(mid.press_scale() < 1.0 && mid.press_scale() >= 0.975);
    assert_eq!(bank.sample("other", t0).press_scale(), 1.0);

    let t1 = t0 + Duration::from_millis(300);
    assert!(!bank.advance(t1));
    // 离开并释放按压后，等待过渡完成应自动清理槽位
    bank.set_hover("btn-a", false, motion.hover, motion.slide, t1);
    bank.release_all_press(motion.hover, t1);
    assert!(bank.is_active(t1 + Duration::from_millis(50)));
    let t2 = t1 + Duration::from_millis(300);
    assert!(!bank.advance(t2));
    assert!(bank.slots.is_empty());
}
