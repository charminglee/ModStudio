use super::*;

#[test]
fn only_official_nte_launcher_uses_click() {
    let path = Path::new(r"D:\Games\NTELauncher.exe");
    assert!(supports("nte", path));
    assert!(supports("nte", Path::new("ntelauncher.EXE")));
    assert!(!supports("sp", path));
    assert!(!supports("nte", Path::new("NTEGame.exe")));
    assert!(!supports("nte", Path::new("CustomNTELauncher.exe")));
}

#[test]
fn launcher_must_be_ready_on_its_current_window_thread() {
    let versions = "07:31:41.224 [42]: [DEBUG] [GameClientAgent::patcherVersionInfoGetted]  [fhd]1.6.7 --> 1.6.7  \r\n";
    let updated = format!("[42]: [DEBUG] [GameClientAgent::setStatus]  [fhd] status 20 --> 7\r\n{versions}");
    assert!(ready_from_log(&updated, 42));
    assert!(!ready_from_log(&updated, 4));
    assert!(!ready_from_log(&updated.replace("--> 1.6.7", "--> 1.6.8"), 42));
    assert!(!ready_from_log(&updated.replace("1.6.7", "unknown"), 42));
    for event in [
        "launchGame] start game",
        "onBeginCheckGameResVersion]",
        "setStatus] status 22 --> 7",
        "_setWorkingStatus] [fhd] 0 -- > 7",
        "setGameRunning] 1 1 status:22",
    ] {
        let log = format!("{updated}[42]: [DEBUG] [GameClientAgent::{event}\r\n");
        assert!(!ready_from_log(&log, 42));
        let ready = format!(
            "{log}[42]: [DEBUG] [GameClientAgent::onGameElementUpdateFinished] all ready, wait for start game  [fhd]"
        );
        assert!(ready_from_log(&ready, 42));
    }
}

#[test]
fn cold_start_waits_for_local_resources_after_both_version_checks() {
    let mut log = String::new();
    for event in [
        "onBeginCheckGameResVersion] reset, 5",
        "setStatus]  [fhd] status 15 --> 7",
        "patcherVersionInfoGetted]  [fhd]1.6.7 --> 1.6.7",
        "onBeginCheckGameResVersion] code:0, willget:1  checkLocRes:1 hasLocal:1",
        "patcherVersionInfoGetted]  [fhd]1.6.7 --> 1.6.7",
        "setStatus]  [fhd] status 15 --> 7",
        "_setLocalResChecked] 0->1  [fhd]",
    ] {
        log.push_str(&format!("[9028]: [DEBUG] [GameClientAgent::{event}\r\n"));
        assert!(!ready_from_log(&log, 9028), "{event}");
    }
    log.push_str(
        "[9028]: [DEBUG] [GameClientAgent::onGameElementUpdateFinished] all ready, wait for start game  [fhd]",
    );
    assert!(ready_from_log(&log, 9028));
}

#[test]
fn checking_another_quality_pack_does_not_override_the_active_pack() {
    let tag = "[42]: [DEBUG] [GameClientAgent::";
    for (active, other) in [("fhd", "hd"), ("hd", "fhd")] {
        let ready = format!("{tag}onGameElementUpdateFinished] all ready, wait for start game  [{active}]\r\n");
        let checked = format!("{ready}{tag}patcherVersionInfoGetted]  [{other}] --> 1.6.4\r\n");
        assert!(ready_from_log(&checked, 42));
        assert!(!ready_from_log(
            &format!("{checked}{tag}patcherVersionInfoGetted]  [{active}]1.6.7 --> 1.6.8"),
            42,
        ));
        let updating = format!(
            "{ready}{tag}setStatus]  [{other}] status 15 --> 7\r\n{tag}patcherVersionInfoGetted]  [{active}]1.6.7 --> 1.6.7"
        );
        assert!(!ready_from_log(&updating, 42));
    }
}

#[test]
fn only_a_current_unhandled_launcher_prompt_needs_a_visible_window() {
    let prompt = "[10508]: [DEBUG] [GameCustomMessageBoxController::showMessageBox] RTSS";
    assert!(prompt_pending(prompt, 10508));
    assert!(!prompt_pending(prompt, 108));
    assert!(!prompt_pending(
        &format!("{prompt}\r\n[10508]: [DEBUG] [GameClientAgent::launchGame] start game"),
        10508
    ));
    assert!(!prompt_pending(
        "[10508]: [DEBUG] [GameClientAgent::_firstResVersionChecked] button enabled error",
        10508
    ));
}

#[test]
fn scales_client_coordinates_and_rejects_unexpected_layouts() {
    assert_eq!(button_point(1280, 720).unwrap().0, 1120 | (636 << 16));
    assert_eq!(button_point(1920, 1080).unwrap().0, 1680 | (954 << 16));
    assert!(button_point(0, 0).is_none());
    assert!(button_point(1000, 720).is_none());
}
