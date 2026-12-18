# ModStudio UI 架构

ModStudio 的 Windows 界面基于 Rust 和 GPUI。正式应用和组件画廊分别启动，共用 Kit 的控件和动效，也使用同一套产品主题。正式应用负责选择游戏、读写配置和调用业务服务。画廊用示例数据展示控件，可以单独运行。

## 三个包的边界

| 包 | 主要职责 | 源码入口 |
| --- | --- | --- |
| [modstudio-ui](../../crates/modstudio-ui/src/lib.rs) | 从主程序接收 Tokio 运行时，初始化会话、主题和窗口，协调页面与系统资源 | `app/`、`features/`、`integrations/` |
| [modstudio-ui-kit](../../crates/modstudio-ui-kit/src/lib.rs) | 提供主题注册与解析、GPUI 主题适配、交互动效和通用组件。直接依赖只有 `gpui-kit` | `tokens/`、`theme/`、`adapter.rs`、`motion/` 和各组件模块 |
| [modstudio-ui-gallery](../../crates/modstudio-ui-gallery/src/main.rs) | 独立运行组件示例，检查主题、交互状态与布局。直接依赖只有 Kit 和 `gpui-kit` | `app.rs`、`stories/` |

两个入口没有相互引用的 Cargo 依赖。Gallery 通过 `#[path]` 编入正式 UI 的 [themes.rs](../../crates/modstudio-ui/src/themes.rs)，并复用[主题构建脚本](../../crates/modstudio-ui/build.rs)。因此产品主题定义只能使用两个入口都能访问的类型。游戏标识、配置路径和业务服务留在正式应用。

## 从启动到页面交互

1. [主程序](../../src/main.rs)调用 `run_app`。窗口入口恢复尺寸，初始化 GPUI，再由 [Session::start](../../crates/modstudio-ui/src/app/session.rs) 校验游戏规则、恢复上次选择并安装对应主题。内置异环与白银之城分别使用 `NTE` 和 `SP`。
2. `ModStudioApp` 持有窗口状态。[导航](../../crates/modstudio-ui/src/app/navigation.rs)把点击和快捷键转换成 `AppIntent`。六个入口对应五个功能模块，GameBanana 和 AyakaMods 共用社区模块。工作台和两个社区入口分别检查当前游戏的适配条件。
3. [页面缓存](../../crates/modstudio-ui/src/app/pages.rs)保留已访问的页面实体和订阅。[窗口主壳](../../crates/modstudio-ui/src/app/shell.rs)挂载当前页并绘制全局反馈。切页、隐藏窗口和切换游戏对缓存的影响见[状态管理](state-management.md)。
4. 页面通过强类型事件请求跨页操作。例如模组库发出 `LibraryEvent`，窗口协调忙碌状态和模组任务，再把结果反馈给页面或通知。按钮只报告点击，重试时的游戏与路径校验由[模组操作模块](../../crates/modstudio-ui/src/features/library/actions.rs)执行。

## 按改动定位源码

以下路径相对于 [modstudio-ui/src](../../crates/modstudio-ui/src)。

| 改动 | 优先查看 | 需要一起核对 |
| --- | --- | --- |
| 游戏选择、窗口布局、快捷键 | `app/game_picker.rs`、`header.rs`、`navigation.rs`、`sidebar.rs`，均在 `app/` 下 | 离页前提交、入口可用性、焦点恢复、分栏尺寸保存 |
| 模组库、设置、日志 | `features/library/`、`features/settings/`、`features/logs/` | 重扫后滚动位置、配置冲突、日志筛选和隐藏时的订阅 |
| 社区和工作台 | `features/community/`、`features/workbench/` | 下载归属、过期预览、离页后继续执行的任务 |
| 弹窗、遮挡和原生网页 | `app/modals.rs`、`app/overlays.rs`、`app/webviews.rs`、`integrations/webview/` | 顶层输入、退场拦截、原生窗口显隐与焦点 |
| 背景与启动器 | `app/background.rs`、`integrations/background.rs`、`integrations/launcher/` | 纹理复用、隐藏暂停、游戏规则与本机路径 |

通用控件放入 Kit，用稳定标识和回调连接宿主，并同步更新[组件示例](components.md)与 Gallery。标准视觉值从主题读取，产品配色在 `themes/` 定义。新增主题见[主题与动效](themes.md)，新增游戏规则见[游戏切换与适配](../../README.md#游戏切换与适配)。

## 验证方式

- **自动测试**。在仓库根目录执行 `cargo test --workspace --locked`。背景协议用内存流和合成数据验证，测试期间禁止启动背景服务。
- **画廊与离屏检查**。运行 `.\build.ps1 Gallery`，切换两套主题，核对默认、禁用、加载和窄窗状态。需要像素对照时用 GPUI 的 `render_to_image` 记录尺寸和状态。画廊首帧烟测只检查启动。
- **正式应用回归**。按改动选取上表对应路径，使用隔离配置与样本。跨游戏操作需核对原游戏的任务归属和目标游戏的页面状态。输入法候选窗、物理屏幕缩放和 WebView2 焦点需要在 Windows 实机检查。

设计取舍见[重构决策记录](../ModStudio%20UI%20重构计划.md)，当时的验证范围与性能基线见[交付清单](交付清单.md)。后续改动应分别记录自动测试、离屏检查和实际业务操作的结果。
