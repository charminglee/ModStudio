use super::*;

#[test]
fn skeleton_selection_ignores_attachments_and_rejects_mismatches() {
    let file = |name: &str| SpineFile {
        name: name.into(),
        bytes: vec![],
    };
    for files in [
        vec![file("a.atlas"), file("a.json"), file("texture.png")],
        vec![file("a.json"), file("a.atlas")],
    ] {
        let selected = skeleton_files(files).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].name, "a.json");
    }
    assert!(skeleton_files(vec![file("a.uexp"), file("b.uasset")]).is_err());
    assert!(skeleton_files(vec![file("a.json"), file("b.json")]).is_err());
}

#[test]
fn repeated_exports_are_independent() {
    let dir = tempfile::tempdir().unwrap();
    let file = |b| SpineFile {
        name: "pose.json".into(),
        bytes: vec![b],
    };
    let a = save_spine_files(&[file(1)], dir.path()).unwrap();
    let b = save_spine_files(&[file(2)], dir.path()).unwrap();
    assert_ne!(a, b);
    assert!(save_spine_files(&[file(3), file(4)], dir.path()).is_err());
    for name in ["../outside.json", "bad:name.skel", "", "."] {
        let invalid = SpineFile {
            name: name.to_string(),
            bytes: vec![],
        };
        assert!(save_spine_files(&[invalid], dir.path()).is_err());
    }
    let loaded = load_local_spine(&[a.join("pose.json")]).unwrap();
    assert_eq!(loaded[0].bytes, [1]);
    assert_eq!(loaded[0].name, "pose.json");
    assert_eq!(fs::read(a.join("pose.json")).unwrap(), [1]);
    assert_eq!(fs::read(b.join("pose.json")).unwrap(), [2]);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn native_skeleton_unpack_and_repack_updates_header_sizes() {
    // 构造合法的最小 UE 5.6 SpineSkeletonDataAsset 假样本
    let path_bytes = b"/Game/Test\0";
    let fields = 56 + path_bytes.len();
    let exports = fields + 160;
    let header_len = exports + 64;
    let mut header = vec![0u8; header_len];
    write_u32_le(&mut header, 0, UE_PACKAGE_MAGIC);
    write_u32_le(&mut header, 4, (-9i32) as u32);
    write_u32_le(&mut header, 44, header_len as u32);
    write_u32_le(&mut header, 52, path_bytes.len() as u32);
    header[56..56 + path_bytes.len()].copy_from_slice(path_bytes);
    let tag = b"SpineSkeletonDataAsset\0";
    header[fields + 60..fields + 60 + tag.len()].copy_from_slice(tag);
    write_u32_le(&mut header, fields + 28, 1);
    write_u32_le(&mut header, fields + 32, exports as u32);

    let orig_skel = b"OLD_SKEL";
    let mut body = Vec::new();
    body.extend_from_slice(&0x0507u16.to_le_bytes());
    body.extend_from_slice(&(orig_skel.len() as u32).to_le_bytes());
    body.extend_from_slice(orig_skel);
    body.extend_from_slice(&[0xAA, 0xBB]);
    body.extend_from_slice(&UE_PACKAGE_MAGIC.to_le_bytes());

    let serial_size = (body.len() - 4) as i64;
    write_i64_le(&mut header, exports + 28, serial_size);
    write_i64_le(&mut header, exports + 36, header_len as i64);
    write_i64_le(&mut header, fields + 144, header_len as i64 + serial_size);

    let h_file = SpineFile {
        name: "Demo.uasset".into(),
        bytes: header,
    };
    let b_file = SpineFile {
        name: "Demo.uexp".into(),
        bytes: body,
    };

    let unpacked = unpack_native_skeleton(&h_file, &b_file).unwrap();
    assert_eq!(unpacked.skeleton_bytes, orig_skel);

    let replacement = b"LONGER_NEW_SKELETON_BYTES";
    let [new_h, new_b] = unpacked.write_skeleton(replacement);
    let repacked = unpack_native_skeleton(&new_h, &new_b).unwrap();
    assert_eq!(repacked.skeleton_bytes, replacement);
}

#[test]
fn solves_spine_json_bone_chain() {
    let json = r#"{
            "skeleton": {"spine": "4.2", "width": 200, "height": 300},
            "bones": [
                {"name": "root", "x": 0, "y": 0, "length": 50},
                {"name": "torso", "parent": "root", "x": 50, "y": 0, "rotation": 90, "length": 60}
            ]
        }"#;
    let doc: SpineJsonDocument = serde_json::from_str(json).unwrap();
    let solved = solve_spine_json_pose(&doc, 0.0);
    assert_eq!(solved.len(), 2);
    assert!((solved[1].world_x - 50.0).abs() < 1e-3);
    assert!((solved[1].tip_y + 60.0).abs() < 1e-3);
}
