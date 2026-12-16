use super::*;

#[tokio::test]
async fn control_messages_preserve_partial_frames() {
    use tokio::io::AsyncWriteExt;
    let bytes = smart_background_protocol::encode_frame(&ServerEvent::Welcome {
        protocol_version: PROTOCOL_VERSION,
        model_ready: true,
        image_count: 27,
    })
    .unwrap();
    for split in 1..bytes.len() {
        let (reader, mut writer) = tokio::io::duplex(256);
        let (tx, mut rx) = mpsc::channel(4);
        let incoming = receive_frames(reader, &tx);
        tokio::pin!(incoming);
        writer.write_all(&bytes[..split]).await.unwrap();
        tokio::select! {
            biased;
            _ = &mut incoming => panic!("提前结束"),
            _ = std::future::ready(()) => {}
        }
        writer.write_all(&bytes[split..]).await.unwrap();
        write_frame(&mut writer, &ServerEvent::Cleared)
            .await
            .unwrap();
        drop(writer);
        incoming.await.unwrap();
        assert!(matches!(
            rx.try_recv(),
            Ok(BackgroundClientEvent::Connected {
                image_count: 27,
                ..
            })
        ));
        assert!(matches!(rx.try_recv(), Ok(BackgroundClientEvent::Cleared)));
        assert!(rx.try_recv().is_err());
    }
}

#[tokio::test]
async fn crop_updates_reuse_only_frames_delivered_on_this_connection() {
    let (reader, mut writer) = tokio::io::duplex(4096);
    let (tx, mut rx) = mpsc::channel(4);
    let task = tokio::spawn(async move { receive_frames(reader, &tx).await });
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/ui/gamebanana.png");
    let frame = |generation, x| ServerEvent::BackgroundUpdated {
        generation,
        path: path.clone(),
        image_size: (1, 1),
        crop: BackgroundRect {
            x,
            y: 0,
            width: 1,
            height: 1,
        },
        debug_overlay_png: None,
        debug_status: String::new(),
    };
    for (id, x, expect_pixels) in [(3, 0, true), (3, 1, false), (4, 2, true), (4, 3, true)] {
        if x == 3 {
            write_frame(&mut writer, &ServerEvent::Cleared)
                .await
                .unwrap();
            assert!(matches!(
                rx.recv().await,
                Some(BackgroundClientEvent::Cleared)
            ));
        }
        write_frame(&mut writer, &frame(id, x)).await.unwrap();
        let Some(BackgroundClientEvent::Frame(update)) =
            tokio::time::timeout(Duration::from_secs(5), rx.recv())
                .await
                .unwrap()
        else {
            panic!("没有收到背景帧")
        };
        assert_eq!(update.generation, id);
        assert_eq!(update.crop.x, x);
        assert!(update.width > 0 && update.height > 0);
        assert_eq!(update.bgra_pixels.is_some(), expect_pixels);
    }
    drop(writer);
    task.await.unwrap().unwrap();
}
