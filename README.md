# ModStudio

ModStudio 是基于 Rust 和 GPUI（`gpui-kit`）的 Windows 桌面模组管理器。可在顶栏切换游戏，适配规则见[游戏切换与适配](#游戏切换与适配)。当前异环支持模组全生命周期管理、GameBanana 与 AyakaMods 双社区浏览下载、UE 5.6 资源浏览器（含离线 `model-viewer` 3D 预览）、模组项目烘焙校验与 Spine 2D 骨骼编辑。

## 目录结构

- `src/main.rs`：主程序入口（Win32 单实例锁唤醒、日志初始化、Release 无黑窗 GUI 子系统）。
- `crates/modstudio-core/`：无损 INI 读写、配置模型、路径解析、全局日志总线、缓存清理、窗口状态持久化与 `SmartBackground` 命名管道客户端。
- `crates/modstudio-mods/`：模组库扫描、分类分组、原子安装／卸载／互斥／整合包子模组控制、`_P` 三件套联动改名、7-Zip 导入导出、跨盘迁移与纯 Rust UE 5.6 IO Store 封包器。
- `crates/modstudio-community/`：GameBanana API v11、本地图片缓存、白名单 HTML AST 富文本解析、有道大模型 SSE 翻译与 Win32 DPAPI 凭据存储。
- `crates/modstudio-workbench/`：CUE4Parse 资源索引与四合一预览、快照对比、蓝图／JSON 词法高亮、UE 5.6 模组项目构建校验、UE Spine 二进制读写与 `IceBone` 骨骼求解。
- `crates/modstudio-render/`：`wgpu` 2D 离屏渲染管线。
- `crates/modstudio-ui/`：GPUI 主窗口、游戏会话、产品主题、业务页面及背景与 WebView2 宿主。
- `crates/modstudio-ui-kit/`：通用控件、主题令牌、布局和动效。
- `crates/modstudio-ui-gallery/`：独立组件画廊，使用示例数据和正式应用的主题。
- `assets/`：内置游戏规则和标志（`games/`）、角色分类头像（`category-bg/`）、离线 3D 预览引擎（`model-viewer/`）与应用图标（`icons/`）。
- `LICENSES/`：第三方工具与开源组件许可声明。
- `release.cmd`：一键构建并整理绿色便携发布包的根目录脚本。

## 开发与构建

界面开发从 [UI 架构](docs/ui/architecture.md)进入，按改动查阅[状态管理](docs/ui/state-management.md)、[组件示例](docs/ui/components.md)和[主题与动效](docs/ui/themes.md)。

在 Windows 上安装支持 Rust 2024 的 MSVC 工具链，并将 `SmartBackground` 仓库放在本仓库旁边。编译时需要 `../SmartBackground/crates/smart-background-protocol`，管道测试使用内存流，无需启动服务。WebView 页面需要 WebView2 运行时。

构建脚本需要 PowerShell 7.2 及以上版本和带有 `rust-lld.exe` 的 Windows MSVC 工具链。项目的构建产物统一输出到 `build/`，便携发布目录为 `release/`。

```powershell
.\build.ps1                    # 编译主程序
.\build.ps1 Run                # 调试运行
.\build.ps1 Gallery            # 运行组件画廊，也可以使用 gallery.cmd
.\build.ps1 Test               # 工作区测试
.\build.ps1 Release            # 只编译 Release，不打包、不启动
.\build.ps1 Status             # 显示目录大小
.\build.ps1 CleanTemp -DryRun  # 预览过期临时项
.\build.ps1 CleanTemp          # 只清理过期临时项
.\build.ps1 Clean -DryRun      # 预览常规清理
.\build.ps1 Clean              # 清理工作区开发产物及过期临时项
.\build.ps1 CleanAll -DryRun   # 预览完整清理，去掉 -DryRun 后执行
```

开发和测试共享增量缓存，工作区默认保留堆栈行号，第三方依赖关闭调试信息。需要查看项目变量时可临时设置 `$env:CARGO_PROFILE_DEV_DEBUG = "full"`，调试结束后使用 `Remove-Item Env:CARGO_PROFILE_DEV_DEBUG` 恢复。切换配置会生成另一组缓存。

构建入口每六小时检查一次缓存，工具链版本变化时提前检查。按文件长度求和，硬链接可能重复计入。达到 25 GiB 时提示，达到 35 GiB 或工具链变化时清理工作区开发产物，达到 45 GiB 时清理整个 Debug 缓存。Release 缓存单独超过 8 GiB 时优先清理。检查发生在构建前，属于软上限。检测到 Cargo、rustc 或构建目录中的应用仍在运行时，自动清理延后。

`.tmp/` 按顶层文件或目录清理，常规清理要求整项连续 48 小时没有修改。完整清理会移除全部 Cargo 产物和不受保护的临时项，包括未满 48 小时的文件。放入 `.keep` 可保护所在顶层目录。含 Git 仓库、补丁、索引、链接或被占用文件的临时项会跳过。清理范围不含 `release/`、`libs/` 和 Cargo 全局缓存。

直接运行 Cargo 命令不会触发脚本维护。提交前运行以下检查。

```powershell
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --workspace --locked
pwsh -NoProfile -File tests/build.ps1
```

单元测试统一放在各包的 `src/tests/` 下，目录与业务模块对应。例如 `src/app/shell.rs` 通过 `#[cfg(test)]` 和 `#[path = "../tests/app/shell/mod.rs"]` 声明 `mod tests;`，保留对所在模块私有成员的访问。只使用公开接口的集成测试放在各包的 `tests/` 下。

首次打包前，先在项目根目录准备 `libs/`。外部工具保存在本机，不随 Git 仓库分发。

- 从旧版 `NTEModManager` 的 `libs/` 按原目录结构复制 `cue4parse/win-x64/`、`cue4parse/Mappings/`、`packager/NteMorphTargetPatch.exe`、`repak/` 和 `retoc/`。保留完整的运行时依赖，发布脚本会跳过 PDB 文件。
- 如需随包提供 7-Zip，将安装目录中的 `7z.exe`、`7z.dll`、`License.txt` 和 `readme.txt` 一起复制到 `libs/7zip/`。

构建 Release 绿色便携版（含 `modstudio.exe`、`assets/`、`libs/` 与 `LICENSES/`）：

```cmd
release.cmd
release.cmd --no-run --no-pause
```

`release.cmd` 优先使用显式指定的 `MODSTUDIO_LIBS_SRC`。未指定时，依次检查 `libs/` 和 `../ModManager/libs/`，优先选取完整目录。默认发布成功后启动主程序，传入 `--no-run` 可关闭启动，`--no-pause` 可关闭失败暂停。打包时复用未变化的文件，在临时目录检查完成后替换旧目录。复制失败或新包检查不通过时保留已有的完整版本。可用 `release.cmd --check [发布目录]` 单独检查现有包，默认检查 `release/`，缺项时返回非零退出码。该命令只核对文件，不编译或启动程序。

运行时按 `MODSTUDIO_LIBS_SRC`、程序同级 `libs/`、`resources/libs/` 查找工具。调试版还会检查当前工作目录与相邻的 `ModManager`。资源解析依赖 `cue4parse/win-x64/` 运行时、映射和 `retoc/oo2core_9_win64.dll`。封包依赖 `packager/NteMorphTargetPatch.exe`、`repak/repak.exe`、`retoc/retoc.exe`。导入和导出压缩包需要 7-Zip，可以设置 `NTE_7ZIP_PATH` 指向可执行文件，或使用程序同级、`libs/7zip/`、系统搜索路径及常见安装目录中的 7-Zip。

## 与 SmartBackground 协同

在设置中指定背景服务程序（INI 的 `[BgService] exe_path`）后，ModStudio 托管所启动的服务进程，使用协议默认管道 `\\.\pipe\smart-background` 连接。更换路径时重连，清空路径后停止托管并使用暖白底色。

## 游戏切换与适配

点击「启动」左侧的 Logo 打开菜单，选中另一款游戏后，主题和可用功能随之更新。按钮显示游戏标志，菜单显示游戏图标和名称，右侧实心圆点表示当前游戏。也可以按方向键选择，按回车确认，按 Esc 关闭。切换不会启动游戏。

内置异环和白银之城。切换到目标游戏后，在「设置 → 通用 → 游戏安装目录」选择安装根目录。异环选择包含 `NTELauncher.exe` 的目录。每款游戏分别保存自己的安装目录和模组备份目录。未填写的适配规则对应的操作不可用。

| 配置文件 | 用途 |
| --- | --- |
| `~/.mod_studio/config.ini` | 全局设置，含 `[Preferences]` 下的 `last_game`、背景服务、通用偏好、帧率显示和分栏布局。所有游戏在高级设置中编辑同一份文件。 |
| `~/.mod_studio/games/<id>/game.ini` | 该游戏的适配规则、本机路径、工作台密钥和分类设置。首次启动时补齐缺失的内置模板。 |

切换游戏时，全局配置只更新 `last_game`。缺少 `config.ini` 时，程序直接创建默认配置。各款游戏的设置只从对应的 `game.ini` 读取。游戏文件可能包含本机路径和密钥，分享规则时请使用空白模板。

### 注册内置游戏

在 [assets/games](assets/games) 下新建 `<id>/game.ini`，重新编译即可注册。目录名是游戏标识，只能使用小写英文字母、数字、连字符和下划线。构建脚本自动收集各直属目录的规则和可选的顶栏标志 `logo.png`、游戏切换菜单图标 `icon.png`。异环排在首位，其余游戏按标识排序。

例如，创建 `assets/games/demo/game.ini`，填写以下内容即可在切换菜单中看到「示例游戏」。可复用已有主题，新增配色见[主题自动注册](docs/ui/themes.md#自动注册)。

```ini
[Game]
version=1
name=示例游戏
theme=SP
```

- 标志放在 `assets/games/demo/logo.png`。优先使用用户目录中有效的同名文件，没有可用标志时显示手柄图标。
- 分类头像放在 `assets/category-bg/demo/<分类名>.png`。只有异环会回退到旧版公共头像目录。
- 启动时只补齐缺失的 `game.ini`。验证模板修改时，可将 `MODSTUDIO_USER_DATA` 指向空的测试目录，避免影响现有配置。

仅在本机添加游戏时，将 `game.ini` 和可选的 `logo.png` 放入 `~/.mod_studio/games/<id>/` 后重启即可。

### 适配规则

可参考[异环规则](assets/games/nte/game.ini)或[白银之城规则](assets/games/sp/game.ini)。规则用 UTF-8 编码，列表以英文逗号分隔。

- `[Game]` 里填 `version=1`、名称和已注册的主题标识（如 `NTE` 或 `SP`）。名称用于切换菜单、读屏和日志。
- 在「设置」→「通用」中为当前游戏配置安装目录（`game_directory`）、启动器（`launcher`）、模组安装目录（`mods`）、资源目录（`paks`）和模组备份目录（`backups_directory`）。`[Paths]` 中的路径均为独立的绝对路径。加载旧配置时，程序会按原安装目录展开启动器、模组安装目录和资源目录的相对路径。此后移动游戏时，请分别更新受影响的路径。
- 在「设置」→「模组」的「工作台」分组中配置属性映射文件（`workbench_mapping`）和工作台导出目录（`workbench_exports`）。映射文件留空时使用默认映射。程序在各游戏的 `game.ini` 中自动记录上次资源导出目录（`last_asset_export_directory`）。资源导出优先打开上次成功导出的目录，目录不可用时使用工作台导出目录。Spine 导出使用工作台导出目录。旧版全局导出路径在加载异环时迁入异环配置。
- `[Mods]` 和 `[Process]` 定义模组格式、包文件后缀和运行进程。当前支持 `ue_iostore`。安装前需配置进程名或名称片段，并为游戏选择独立的备份目录。
- `[Categories]` 中的 `names` 按显示顺序列出分类，`exclusive_install_exempt_groups` 和 `last_category` 分别保存豁免组和上次选择。
- `[Community]` 分别使用 GameBanana 的游戏编号和 AyakaMods 的站内路径。任一留空只关闭对应入口。
- `[Workbench]` 定义工程名、引擎、封包版本、修补方式和默认映射文件名。游戏密钥由 `aes_key` 单独保存。现有打包工具支持 `UE5_6`、`V11`，修补方式可选 `nte` 或 `none`。

## 数据目录说明

默认数据根目录为 `~/.mod_studio/`。需要隔离测试数据时，可通过 `MODSTUDIO_USER_DATA` 指定独立根目录，以下路径均相对于该目录。

- 全局配置、窗口状态和加密的有道凭据分别保存在 `config.ini`、`window-state.json` 和 `youdao-translation.dpapi`。
- 每款游戏的 `games/<id>/` 下保存 `game.ini`、工作台绑定目录 `workbench-projects/` 和下载标记 `gamebanana-download-marks.json`。
- 日志保存在 `logs/ModStudio.log`，WebView2 用户数据保存在 `webview2/`，资源、图片和翻译缓存保存在 `cache/`。
- 社区临时下载保存在 `.downloading/`。按任务隔离，完成后复制到所属游戏的最新备份目录并导入。成功后清理下载文件，导入失败时保留完整压缩包。
