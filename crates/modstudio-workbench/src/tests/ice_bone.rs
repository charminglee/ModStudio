use super::*;

#[test]
fn computes_parent_child_world_transform() {
    let mut root = IceBone::new("root", None, 10.0);
    root.x = 10.0;
    root.y = 5.0;
    root.rotation = 90.0;

    let mut child = IceBone::new("child", Some(0), 5.0);
    child.x = 4.0;
    child.y = 0.0;

    let mut bones = vec![root, child];
    update_skeleton_world_transforms(&mut bones);

    // IceBone 采用 lc = -sin(rot) 的矩阵约定，旋转 90° 后局部 +X 轴指向世界 -Y。
    assert!((bones[1].world_x - 10.0).abs() < 1e-4);
    assert!((bones[1].world_y - 1.0).abs() < 1e-4);
}
