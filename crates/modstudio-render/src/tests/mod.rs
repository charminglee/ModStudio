use super::*;

#[test]
fn renders_vermilion_triangle_to_bgra_frame() {
    let mut renderer = SpineOffscreenRenderer::new().expect("wgpu 离屏初始化失败");
    let vertices = [
        SpineVertex {
            pos: [0.0, 0.7],
            color: [0.808, 0.243, 0.208, 1.0],
        },
        SpineVertex {
            pos: [-0.7, -0.7],
            color: [0.808, 0.243, 0.208, 1.0],
        },
        SpineVertex {
            pos: [0.7, -0.7],
            color: [0.808, 0.243, 0.208, 1.0],
        },
    ];
    let started = std::time::Instant::now();
    let frame = renderer
        .render_triangles(320, 180, &vertices)
        .expect("离屏渲染失败");
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(frame.bgra_pixels.len(), 320 * 180 * 4);

    let texture = renderer.target.as_ref().unwrap().texture.clone();
    let again = renderer
        .render_triangles(320, 180, &vertices.repeat(3))
        .unwrap();
    assert_eq!(frame.bgra_pixels, again.bgra_pixels);
    assert_eq!(texture, renderer.target.as_ref().unwrap().texture);
    let resized = renderer.render_triangles(17, 25, &[]).unwrap();
    assert_eq!(resized.bgra_pixels.len(), 17 * 25 * 4);
    assert_ne!(texture, renderer.target.as_ref().unwrap().texture);
    // 检查画布中心像素确为朱红色（BGRA 布局：R > B）。
    let center_offset = ((90 * 320) + 160) * 4;
    let b = frame.bgra_pixels[center_offset];
    let g = frame.bgra_pixels[center_offset + 1];
    let r = frame.bgra_pixels[center_offset + 2];
    assert!(r > 180 && r > b && g < 100, "中心像素 BGRA=({b},{g},{r})");
    println!(
        "wgpu 2D 离屏渲染验证通过（适配器：{}，单帧耗时：{:.2}ms）",
        renderer.adapter_name(),
        elapsed_ms
    );
}
