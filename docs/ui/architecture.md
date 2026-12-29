# ModStudio UI 架构

ModStudio 从相邻仓库的 `../NyUI/crates/nyui` 引入组件库，通过 `nyui::gpui` 访问 GPUI。`gpui-webview` 与 NyUI 共用同一套 GPUI 内核。编译前保持两个仓库并排放置。

## 包的边界

| 包 | 主要职责 | 源码入口 |
| --- | --- | --- |
| [modstudio-ui](../../crates/modstudio-ui/src/lib.rs) | 管理会话、游戏主题、页面、窗口和系统资源 | `app/`、`features/`、`integrations/`、`themes/` |
| [nyui](../../../NyUI/crates/nyui/src/lib.rs) | 主题注册与过渡、基础交互、控件、弹窗与通知 | `theme/`、`components/`、`motion.rs`、`overlay/` |
| [nyui-gallery](../../../NyUI/crates/nyui-gallery/src/main.rs) | 使用内置主题和样本数据预览通用组件 | `app.rs`、`stories/` |

[主题构建脚本](../../crates/modstudio-ui/build.rs) 为正式应用生成游戏主题清单。[ModStudioThemeExt](../../crates/modstudio-ui/src/themes.rs) 保管产品配色、分类特效和布局数据。NyUI 负责窗口之间的主题同步。`CompositeAssets` 优先查找产品自定义资源，未命中时查询内置图标。

## 从启动到页面交互

1. [主程序](../../src/main.rs)调用 `run_app`。交给 [Session::start](../../crates/modstudio-ui/src/app/session.rs) 校验游戏规则、恢复上次选择并用对应主题初始化 NyUI，然后恢复窗口尺寸。内置异环与白银之城分别使用 `NTE` 和 `SP`。
2. `ModStudioApp` 持有窗口状态。[导航](../../crates/modstudio-ui/src/app/navigation.rs)把点击和快捷键转换成 `AppIntent`。六个入口对应五个功能模块，GameBanana 和 AyakaMods 共用社区模块。工作台和两个社区入口分别检查当前游戏的适配条件。
3. [页面缓存](../../crates/modstudio-ui/src/app/pages.rs)保留已访问的页面实体和订阅。[窗口主壳](../../crates/modstudio-ui/src/app/shell.rs)挂载当前页并绘制全局反馈。切页、隐藏窗口和切换游戏对缓存的影响见[状态管理](state-management.md)。
4. 页面通过强类型事件请求跨页操作。例如模组库发出 `LibraryEvent`，窗口协调忙碌状态和模组任务，再把结果反馈给页面或通知。按钮只报告点击，重试时的游戏与路径校验由[模组操作模块](../../crates/modstudio-ui/src/features/library/actions.rs)执行。

## Windows 窗口与托盘

主程序按数据目录生成单实例锁名称。重复启动时，通过 `nyui::windows_shell::instance` 通知同名托盘消息窗。若托盘不可用，尝试恢复标题为「Mod Studio」的窗口。

[窗口位置](../../crates/modstudio-ui/src/app/window_placement.rs)保留原来的显示器标识、相对位置和客户区宽高。还原时使用 `plan_restore` 与 `with_client_size()`，交给 NyUI 按目标屏幕的实际边框校准。最大化时继续保存上次普通窗口的客户区大小。

[托盘](../../crates/modstudio-ui/src/app/tray.rs)保留隐藏、释放主窗口、恢复页面和退出的业务逻辑。NyUI 管理图标、资源管理器重建通知、菜单定位与首帧去边框。主窗口释放后消息窗继续接收唤醒。应用自绘的六个标题栏按钮继续处理背景、全屏、界面显隐和关闭到托盘。

## 按改动定位源码

以下路径相对于 [modstudio-ui/src](../../crates/modstudio-ui/src)。

| 改动 | 优先查看 | 需要一起核对 |
| --- | --- | --- |
| 游戏选择、窗口布局、快捷键 | `app/game_picker.rs`、`header.rs`、`navigation.rs`、`sidebar.rs`，均在 `app/` 下 | 离页前提交、入口可用性、焦点恢复、分栏尺寸保存 |
| 模组库、设置、日志 | `features/library/`、`features/settings/`、`features/logs/` | 重扫后滚动位置、配置冲突、日志筛选和隐藏时的订阅 |
| 社区和工作台 | `features/community/`、`features/workbench/` | 下载归属、过期预览、离页后继续执行的任务 |
| 弹窗、遮挡和原生网页 | `app/modals.rs`、`app/overlays.rs`、`app/webviews.rs`、`integrations/webview/` | 顶层输入、退场拦截、原生窗口显隐与焦点 |
| 背景与启动器 | `app/background.rs`、`integrations/background.rs`、`integrations/launcher/` | 纹理复用、隐藏暂停、游戏规则与本机路径 |

通用控件放入 NyUI，用稳定标识和回调连接宿主，并同步更新[组件示例](components.md)与 NyUI Gallery。标准视觉值从主题读取，产品配色在 `themes/` 定义。新增主题见[主题与动效](themes.md)，新增游戏规则见[游戏切换与适配](../../README.md#游戏切换与适配)。

## 验证方式

- **自动测试**。在仓库根目录执行 `cargo test --workspace --locked`。背景协议用内存流和合成数据验证，测试期间禁止启动背景服务。
- **画廊与离屏检查**。运行 `.\build.ps1 Gallery` 预览 NyUI 默认主题的控件。产品换肤、输入与菜单在 `cargo test -p modstudio-ui --locked` 中使用正式页面和隔离数据验证。需要像素对照时用 GPUI 的 `render_to_image` 记录尺寸和状态。画廊首帧烟测只检查启动。
- **正式应用回归**。按改动选取上表对应路径，使用隔离配置与样本。跨游戏操作需核对原游戏的任务归属和目标游戏的页面状态。输入法候选窗、物理屏幕缩放和 WebView2 焦点需要在 Windows 实机检查。
