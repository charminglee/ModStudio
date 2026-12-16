use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use gpui::App;
use modstudio_core::logger::AppLogger;
use modstudio_ui_kit::theme::ThemeManager;
use modstudio_workbench::tools::locate_model_viewer_assets_dir;
use uuid::Uuid;
use wry::http::Response;

struct Model {
    path: String,
    metadata: String,
    bytes: Vec<u8>,
}

#[derive(Clone, Default)]
pub(super) struct ModelStore(Arc<Mutex<Option<Arc<Model>>>>);

impl ModelStore {
    pub(super) fn publish(&self, name: &str, bytes: Vec<u8>) -> String {
        let path = format!("/preview/{}.glb", Uuid::new_v4().simple());
        let url = format!("http://modstudio.localhost{path}");
        let metadata = serde_json::json!({"url":url,"name":name}).to_string();
        let script = format!("window.__setModStudioModel?.({metadata});");
        *self.0.lock().unwrap_or_else(|err| err.into_inner()) = Some(Arc::new(Model {
            path,
            metadata,
            bytes,
        }));
        script
    }
}

pub(super) struct ModelProtocol {
    store: ModelStore,
    assets: PathBuf,
    html: String,
}

impl ModelProtocol {
    pub(super) fn new(store: ModelStore, cx: &App) -> Result<Self> {
        let assets = locate_model_viewer_assets_dir()
            .context("缺少离线模型预览资源，请检查 model-viewer 目录。")?;
        let theme = ThemeManager::current(cx);
        let colors = theme.colors;
        let css = |color: gpui::Hsla| format!("#{:08x}", u32::from(color.to_rgb()));
        let html = include_str!("model.html")
            .replace("{{panel}}", &css(colors.inverse_panel))
            .replace("{{text}}", &css(colors.canvas))
            .replace("{{muted}}", &css(colors.inverse_text_muted))
            .replace("{{hud}}", &css(colors.inverse.opacity(0.78)))
            .replace("{{border}}", &css(colors.rule.opacity(0.28)))
            .replace(
                "{{radius}}",
                &f32::from(theme.dimensions.control_radius).to_string(),
            );
        Ok(Self {
            store,
            assets,
            html,
        })
    }

    pub(super) fn response(&self, path: &str) -> Response<Cow<'static, [u8]>> {
        let asset = match path {
            "/" | "/index.html" => {
                return build_response("text/html; charset=utf-8", self.html.as_bytes().to_vec());
            }
            "/model-viewer.min.js" => Some((
                "application/javascript; charset=utf-8",
                "model-viewer.min.js",
            )),
            "/light.hdr" => Some(("application/octet-stream", "workbench-model-light.hdr")),
            "/sky.jpg" => Some(("image/jpeg", "workbench-model-sky.jpg")),
            _ => None,
        };
        if let Some((mime, file)) = asset {
            let location = self.assets.join(file);
            let result = fs::read(&location).or_else(|error| {
                if !matches!(error.raw_os_error(), Some(32 | 33))
                    && !matches!(
                        error.kind(),
                        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                    )
                {
                    return Err(error);
                }
                std::thread::sleep(Duration::from_millis(80));
                fs::read(&location)
            });
            match result {
                Ok(bytes) => return build_response(mime, bytes),
                Err(error) => {
                    AppLogger::global().error(format!("读取模型预览资源「{file}」失败：{error}"))
                }
            }
        }
        // 只在读取当前快照时持锁。大模型的响应副本在后台生成，下一次选择不必等待。
        let latest = self
            .store
            .0
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone();
        if path == "/latest.json" {
            let json = latest
                .as_ref()
                .map_or("null", |model| model.metadata.as_str());
            return build_response("application/json; charset=utf-8", json.as_bytes().to_vec());
        }
        if let Some(model) = latest
            && path == model.path
        {
            return build_response("model/gltf-binary", model.bytes.clone());
        }
        Response::builder()
            .status(404)
            .body(Cow::Owned(Vec::new()))
            .expect("构造离线预览响应失败")
    }
}

fn build_response(content_type: &str, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .header("Content-Type", content_type)
        .header("Cache-Control", "no-store")
        .body(Cow::Owned(body))
        .expect("构造离线协议响应失败")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_latest_model_and_its_name_can_be_retrieved() {
        let protocol = ModelProtocol {
            store: ModelStore::default(),
            assets: PathBuf::new(),
            html: String::new(),
        };
        let latest = || {
            let response = protocol.response("/latest.json");
            serde_json::from_slice::<serde_json::Value>(response.body()).unwrap()
        };
        assert!(latest().is_null());
        let name = "模型「A」\n\"";
        let script = protocol.store.publish(name, vec![1, 2, 3]);
        let first = latest();
        assert_eq!(first["name"], name);
        assert!(script.contains(&first.to_string()));
        let first_path = first["url"]
            .as_str()
            .unwrap()
            .strip_prefix("http://modstudio.localhost")
            .unwrap();
        assert_eq!(protocol.response(first_path).body().as_ref(), [1, 2, 3]);
        protocol.store.publish("B", vec![4, 5]);
        assert_eq!(protocol.response(first_path).status(), 404);
        let second = latest();
        assert_eq!(second["name"], "B");
        let second_path = second["url"]
            .as_str()
            .unwrap()
            .strip_prefix("http://modstudio.localhost")
            .unwrap();
        assert_eq!(protocol.response(second_path).body().as_ref(), [4, 5]);
    }
}
