# ModStudio（NTE 模组管理器）

适用于 Neverness To Everness 的纯 Rust 原生 Windows 桌面模组管理器，前端基于 GPUI（`gpui-kit`）构建。支持模组全生命周期管理、GameBanana 与 AyakaMods 双社区浏览下载、UE 5.6 资源浏览器（含离线 `model-viewer` 3D 预览）、模组项目烘焙校验与 Spine 2D 骨骼编辑。

## 目录结构

- `src/main.rs`：主程序入口（Win32 单实例锁唤醒、日志初始化、Release 无黑窗 GUI 子系统）。
- `crates/modstudio-core/`：无损 INI 读写、配置模型、路径解析、全局日志总线、缓存清理、窗口状态持久化与 `SmartBackground` 命名管道客户端。
- `crates/modstudio-mods/`：模组库扫描、分类分组、原子安装／卸载／互斥／整合包子模组控制、`_P` 三件套联动改名、7-Zip 导入导出、跨盘迁移与纯 Rust UE 5.6 IO Store 封包器。
- `crates/modstudio-community/`：GameBanana API v11、本地图片缓存、白名单 HTML AST 富文本解析、有道大模型 SSE 翻译与 Win32 DPAPI 凭据存储。
- `crates/modstudio-workbench/`：CUE4Parse 资源索引与四合一预览、快照对比、蓝图／JSON 词法高亮、UE 5.6 模组项目构建校验、UE Spine 二进制读写与 `IceBone` 骨骼求解。
- `crates/modstudio-render/`：`wgpu` 2D 离屏渲染管线。
- `crates/modstudio-ui/`：GPUI 桌面主壳、900ms 策略 A 交叉淡化背景、WebView2 托管（AyakaMods 与离线 3D 预览）及全部业务页面视图。
- `assets/`：角色分类头像（`category-bg/`）、离线 3D 预览引擎（`model-viewer/`）与应用图标（`icons/`）。
- `LICENSES/`：第三方工具与开源组件许可声明。
- `release.cmd`：一键构建并整理绿色便携发布包的根目录脚本。

## 开发与构建

在 Windows 上安装支持 Rust 2024 的 MSVC 工具链，并将 `SmartBackground` 仓库放在本仓库旁边。编译时需要 `../SmartBackground/crates/smart-background-protocol`，管道测试使用内存流，无需启动服务。WebView 页面需要 WebView2 运行时。

编译产物统一输出至 `build/`，绿色便携发布包输出至 `release/`。

```powershell
# 静态检查与单元测试
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

# 日常调试运行
cargo run
```

构建 Release 绿色便携版（含 `modstudio.exe`、`assets/`、`libs/` 与 `LICENSES/`）：

```cmd
release.cmd
```

`release.cmd` 优先使用显式指定的 `MODSTUDIO_LIBS_SRC`。未指定时，依次检查 `libs/` 和 `../ModManager/libs/`，优先选取完整目录。发布时列出缺项及影响。可用 `release.cmd --check [发布目录]` 单独检查现有包，默认检查 `release/`，缺项时返回非零退出码。该命令只核对文件，不编译或启动程序。

运行时按 `MODSTUDIO_LIBS_SRC`、程序同级 `libs/`、`resources/libs/` 查找工具。调试版还会检查当前工作目录与相邻的 `ModManager`。资源解析依赖 `cue4parse/win-x64/` 运行时、映射和 `retoc/oo2core_9_win64.dll`。封包依赖 `packager/NteMorphTargetPatch.exe`、`repak/repak.exe`、`retoc/retoc.exe`。导入和导出压缩包需要 7-Zip，可以设置 `NTE_7ZIP_PATH` 指向可执行文件，或使用程序同级、`libs/7zip/`、系统搜索路径及常见安装目录中的 7-Zip。

## 与 SmartBackground 协同

在设置中指定背景服务程序（INI 的 `[BgService] exe_path`）后，ModStudio 托管所启动的服务进程，使用协议默认管道 `\\.\pipe\smart-background` 连接。更换路径时重连，清空路径后停止托管并使用暖白底色。

## 数据目录说明

- 主配置文件：`~/.ntemm/NteModManager.ini`（支持环境变量 `NTEMM_CONFIG` 覆盖，与旧版键名兼容）。
- 运行日志：`~/.ntemm/logs/NteModManager.log`（设置 `NTEMM_USER_DATA` 时自动隔离至 `<NTEMM_USER_DATA>/logs/`）。
- 窗口状态、项目本地绑定与有道 DPAPI 凭据：`~/.ntemm/modstudio/`（支持环境变量 `NTEMM_USER_DATA` 隔离）。
- 磁盘缓存：`~/.ntemm/cache/`。
- 社区临时下载：`~/.mod_studio/.downloading/`。按任务隔离，完成后复制到最新备份目录并导入。成功后清理下载文件，导入失败时保留完整压缩包。
