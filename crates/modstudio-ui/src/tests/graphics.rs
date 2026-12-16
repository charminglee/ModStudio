use super::*;

#[test]
fn skyline_freezes_once_across_blur_and_hide_then_resumes_at_the_same_phase() {
    let start = Instant::now();
    let at = |secs| start + Duration::from_secs(secs);
    let period = Duration::from_secs(40);
    let mut city = CityScroll::new(start, true);
    city.set_running(false, at(10));
    city.set_running(false, at(20));
    assert_eq!(city.offset(period), -0.25);
    city.set_running(true, at(60));
    city.set_running(true, at(65));
    assert_eq!((city.offset(period) - 1.5).rem_euclid(1.), 0.75);
    city.set_running(false, at(70));
    assert_eq!(city.offset(period), -0.5);
    assert_eq!(city.offset(Duration::ZERO), 0.);

    let mut inactive = CityScroll::new(start, false);
    inactive.set_running(false, at(5));
    assert_eq!(inactive.offset(period), 0.);
    inactive.set_running(true, at(90));
    inactive.set_running(true, at(95));
    assert_eq!(inactive.paused, Duration::from_secs(90));
    inactive.set_running(false, at(100));
    assert_eq!(inactive.offset(period), -0.25);
}
