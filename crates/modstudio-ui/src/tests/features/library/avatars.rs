use super::*;

#[test]
fn game_specific_avatars_precede_legacy_nte_directories() {
    let roots = [PathBuf::from("first"), PathBuf::from("second")];
    let dirs = avatar_dirs("nte", roots.iter().cloned());
    assert_eq!(dirs[0], roots[0].join("category-bg/nte"));
    assert_eq!(dirs[1], roots[1].join("category-bg/nte"));
    assert_eq!(dirs[2], roots[0].join("category-bg"));
    assert_eq!(dirs[3], roots[0].join("img/bg"));
    for id in ["sp", "another-game"] {
        assert_eq!(
            avatar_dirs(id, roots.iter().cloned()),
            roots
                .each_ref()
                .map(|root| root.join("category-bg").join(id))
        );
    }
}
