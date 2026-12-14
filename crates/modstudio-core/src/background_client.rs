//! SmartBackground Windows 命名管道消费客户端与策略 A 本地无损解码。

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use image::metadata::Orientation;
use image::{ImageDecoder, ImageReader};
use smart_background_protocol::async_io::{read_frame, write_frame};
use smart_background_protocol::{
    BackgroundRect, ClientMsg, DEFAULT_PIPE_NAME, PROTOCOL_VERSION, ServerEvent, ViewportSize,
};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};

/// 客户端消费的已解码背景帧（BGRA 像素布局可直接提交给 GPUI `RenderImage`）。
#[derive(Debug, Clone)]
pub struct DecodedBackgroundFrame {
    pub generation: u64,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub crop: BackgroundRect,
    /// BGRA8 像素缓冲（按 EXIF 转正后的尺寸排列）。
    pub bgra_pixels: Vec<u8>,
    pub debug_overlay_png: Option<Vec<u8>>,
    pub debug_status: String,
}

/// 背景消费客户端输出给 UI 层的状态事件。
#[derive(Debug, Clone)]
pub enum BackgroundClientEvent {
    Connected {
        model_ready: bool,
        image_count: usize,
    },
    Disconnected,
    Frame(DecodedBackgroundFrame),
    Cleared,
}

/// 控制句柄，供 UI 线程非阻塞投递背景指令。
#[derive(Clone)]
pub struct BackgroundClientHandle {
    cmd_tx: mpsc::Sender<ClientMsg>,
}

impl BackgroundClientHandle {
    pub fn next_background(&self) {
        let _ = self.cmd_tx.try_send(ClientMsg::NextBackground);
    }

    pub fn update_viewport(&self, width: u32, height: u32) {
        let _ = self
            .cmd_tx
            .try_send(ClientMsg::UpdateViewport(ViewportSize { width, height }));
    }

    pub fn set_debug_overlay(&self, enabled: bool) {
        let _ = self.cmd_tx.try_send(ClientMsg::SetDebugOverlay { enabled });
    }

    pub fn set_suspended(&self, suspended: bool) {
        let _ = self.cmd_tx.try_send(ClientMsg::SetSuspended { suspended });
    }
}

/// 启动后台命名管道消费协程（断连自动指数退避重连，静默降级不阻塞主界面）。
pub fn spawn_background_client(
    pipe_name: Option<String>,
    initial_viewport: ViewportSize,
) -> (
    BackgroundClientHandle,
    mpsc::Receiver<BackgroundClientEvent>,
) {
    let pipe = pipe_name
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_PIPE_NAME.to_string());
    let (cmd_tx, mut cmd_rx) = mpsc::channel::<ClientMsg>(32);
    let (event_tx, event_rx) = mpsc::channel::<BackgroundClientEvent>(16);

    tokio::spawn(async move {
        let mut viewport = initial_viewport.normalized();
        let mut debug_enabled = false;
        let mut suspended = false;
        let mut backoff = Duration::from_millis(400);

        loop {
            match ClientOptions::new().open(&pipe) {
                Ok(client) => {
                    backoff = Duration::from_millis(400);
                    info!("已连接到 SmartBackground 命名管道：{pipe}");
                    let (mut reader, mut writer) = tokio::io::split(client);

                    if let Err(error) = write_frame(
                        &mut writer,
                        &ClientMsg::Hello {
                            protocol_version: PROTOCOL_VERSION,
                            viewport,
                            debug: debug_enabled,
                        },
                    )
                    .await
                    {
                        debug!("发送背景握手失败：{error}");
                        let _ = event_tx.send(BackgroundClientEvent::Disconnected).await;
                        tokio::time::sleep(backoff).await;
                        continue;
                    }

                    if suspended {
                        let _ =
                            write_frame(&mut writer, &ClientMsg::SetSuspended { suspended: true })
                                .await;
                    }

                    let mut last_path: Option<PathBuf> = None;
                    let mut last_decoded: Option<(u32, u32, Vec<u8>)> = None;

                    loop {
                        tokio::select! {
                            maybe_cmd = cmd_rx.recv() => {
                                let Some(cmd) = maybe_cmd else { return };
                                match &cmd {
                                    ClientMsg::UpdateViewport(size) => viewport = size.normalized(),
                                    ClientMsg::SetDebugOverlay { enabled } => debug_enabled = *enabled,
                                    ClientMsg::SetSuspended { suspended: flag } => suspended = *flag,
                                    _ => {}
                                }
                                if let Err(error) = write_frame(&mut writer, &cmd).await {
                                    debug!("发送背景控制指令失败：{error}");
                                    break;
                                }
                            }
                            frame = read_frame::<_, ServerEvent>(&mut reader) => {
                                match frame {
                                    Ok(Some(ServerEvent::Welcome { protocol_version, model_ready, image_count })) => {
                                        if protocol_version != PROTOCOL_VERSION {
                                            warn!("SmartBackground 协议版本不匹配：{protocol_version}");
                                            break;
                                        }
                                        let _ = event_tx.send(BackgroundClientEvent::Connected { model_ready, image_count }).await;
                                    }
                                    Ok(Some(ServerEvent::BackgroundUpdated {
                                        generation,
                                        path,
                                        image_size: _,
                                        crop,
                                        debug_overlay_png,
                                        debug_status,
                                    })) => {
                                        let decoded = if last_path.as_ref() == Some(&path) {
                                            last_decoded.clone()
                                        } else {
                                            let path_clone = path.clone();
                                            match tokio::task::spawn_blocking(move || decode_oriented_bgra(&path_clone)).await {
                                                Ok(Ok(result)) => {
                                                    last_path = Some(path.clone());
                                                    last_decoded = Some(result.clone());
                                                    Some(result)
                                                }
                                                Ok(Err(error)) => {
                                                    warn!("本地解码背景图失败：{}：{error:#}", path.display());
                                                    None
                                                }
                                                Err(error) => {
                                                    warn!("背景解码任务失败：{error}");
                                                    None
                                                }
                                            }
                                        };
                                        if let Some((width, height, bgra_pixels)) = decoded {
                                            let _ = event_tx.send(BackgroundClientEvent::Frame(DecodedBackgroundFrame {
                                                generation,
                                                path,
                                                width,
                                                height,
                                                crop,
                                                bgra_pixels,
                                                debug_overlay_png,
                                                debug_status,
                                            })).await;
                                        }
                                    }
                                    Ok(Some(ServerEvent::Cleared)) => {
                                        last_path = None;
                                        last_decoded = None;
                                        let _ = event_tx.send(BackgroundClientEvent::Cleared).await;
                                    }
                                    Ok(Some(ServerEvent::Error { message })) => {
                                        warn!("SmartBackground 返回错误：{message}");
                                        break;
                                    }
                                    Ok(None) => {
                                        debug!("SmartBackground 命名管道已关闭");
                                        break;
                                    }
                                    Err(error) => {
                                        debug!("读取 SmartBackground 事件失败：{error}");
                                        break;
                                    }
                                }
                            }
                        }
                    }

                    let _ = event_tx.send(BackgroundClientEvent::Disconnected).await;
                }
                Err(_) => {
                    // 服务未启动属于正常静默降级状态，按指数退避重试。
                }
            }

            tokio::select! {
                _ = tokio::time::sleep(backoff) => {
                    backoff = (backoff * 2).min(Duration::from_secs(5));
                }
                maybe_cmd = cmd_rx.recv() => {
                    let Some(cmd) = maybe_cmd else { return };
                    match cmd {
                        ClientMsg::UpdateViewport(size) => viewport = size.normalized(),
                        ClientMsg::SetDebugOverlay { enabled } => debug_enabled = enabled,
                        ClientMsg::SetSuspended { suspended: flag } => suspended = flag,
                        _ => {}
                    }
                }
            }
        }
    });

    (BackgroundClientHandle { cmd_tx }, event_rx)
}

/// 策略 A 本地无损解码：应用 EXIF 方向并转换为 GPUI `RenderImage` 原生 BGRA8 像素布局。
pub fn decode_oriented_bgra(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let reader = ImageReader::open(path)
        .with_context(|| format!("打开图片失败：{}", path.display()))?
        .with_guessed_format()
        .with_context(|| format!("识别图片格式失败：{}", path.display()))?;
    let mut decoder = reader
        .into_decoder()
        .with_context(|| format!("创建图片解码器失败：{}", path.display()))?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut dynamic = image::DynamicImage::from_decoder(decoder)
        .with_context(|| format!("解码图片像素失败：{}", path.display()))?;
    dynamic.apply_orientation(orientation);
    let rgba = dynamic.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    let mut bgra = rgba.into_raw();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok((width, height, bgra))
}
