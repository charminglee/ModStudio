//! 移植自 libs/icebones/IceBone.ts 的 2D 骨骼层级世界变换矩阵求解。

/// 2D 骨骼节点（局部变换 → 2×3 世界仿射矩阵）。
#[derive(Debug, Clone)]
pub struct IceBone {
    pub name: String,
    pub parent_index: Option<usize>,
    pub length: f32,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub world_x: f32,
    pub world_y: f32,
}

impl IceBone {
    pub fn new(name: impl Into<String>, parent_index: Option<usize>, length: f32) -> Self {
        Self {
            name: name.into(),
            parent_index,
            length,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            world_x: 0.0,
            world_y: 0.0,
        }
    }

    /// 结合父骨骼世界变换更新当前骨骼的世界仿射矩阵。
    pub fn update_world_transform(&mut self, parent: Option<&IceBone>) {
        let rad = self.rotation.to_radians();
        let (sin, cos) = rad.sin_cos();
        let la = cos * self.scale_x;
        let lb = sin * self.scale_x;
        let lc = -sin * self.scale_y;
        let ld = cos * self.scale_y;

        if let Some(p) = parent {
            self.a = p.a * la + p.b * lc;
            self.b = p.a * lb + p.b * ld;
            self.c = p.c * la + p.d * lc;
            self.d = p.c * lb + p.d * ld;
            self.world_x = p.a * self.x + p.b * self.y + p.world_x;
            self.world_y = p.c * self.x + p.d * self.y + p.world_y;
        } else {
            self.a = la;
            self.b = lb;
            self.c = lc;
            self.d = ld;
            self.world_x = self.x;
            self.world_y = self.y;
        }
    }
}

/// 按拓扑顺序批量求解整棵骨骼树的世界矩阵。
pub fn update_skeleton_world_transforms(bones: &mut [IceBone]) {
    for index in 0..bones.len() {
        let parent_copy = bones[index]
            .parent_index
            .and_then(|parent_idx| bones.get(parent_idx).cloned());
        bones[index].update_world_transform(parent_copy.as_ref());
    }
}

#[cfg(test)]
mod tests {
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
}
