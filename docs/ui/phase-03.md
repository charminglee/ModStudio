# 阶段 03｜布局与应用框架

2026 年 12 月 16 日，分支 `refactor/ui-architecture`。对应阶段 00 的 A、B 和工作台分栏。保留 NTE 视觉，保留本次运行内所有已访问页面。下一阶段由实施方确定顺序，先完成日志页的刷新与跟随回归，再依次迁移设置、模组库与操作、社区与下载、工作台。

## 提交与文件

| 提交 | 主要文件与职责 |
|---|---|
| `7f9a893` | 核心 `config.rs` 去除旧视觉选项。Kit 的 `tokens/semantic.rs`、`theme/mod.rs` 与 `theme/nte.rs` 解析遮罩颜色并参与过渡。Gallery `app.rs` 展示透明度，正式 UI 的 `lib.rs` 使用主题遮罩 |
| `e68b830` | Kit 的 `lib.rs` 导出 `split.rs`，Gallery 的 `app.rs`、`stories/mod.rs` 和 `stories/split.rs` 提供水平与垂直嵌套、实时预览和重置示例。用法见[组件文档](components.md) |
| `e816bff`、`943f9d2` | 核心 `config/layout.rs` 与 `config.rs` 增加版本化的分栏状态、冲突保护与写入重试。正式 UI 的 `views/workbench.rs`、`workbench_assets.rs`、`workbench_spine.rs` 接入松手保存，`settings.rs` 增加恢复默认布局 |
| `7a135e8`、`73a5d88` | `lib.rs` 保留程序入口与 Windows 操作，`app/mod.rs` 创建主壳，`app/header.rs` 共用六项导航，`app/navigation.rs` 分派操作意图，原 `overlays.rs` 迁至 `app/overlays.rs`，`app/shell.rs` 负责合成与帧请求。`app/session.rs` 管理游戏、运行时及配置，`theme.rs` 交出启动映射。模组操作、模组库、社区及详情、设置、工作台三个子功能改从会话获取共享数据 |
| `42cf683`、`b3290e4` | 主壳与工作台、社区按可见范围调度。新增 `app/pages.rs`、`features/mod.rs`，原 `views/logs.rs` 迁入 `features/logs/mod.rs` 与 `history.rs`，更新 `views/mod.rs`。生命周期见[状态管理](state-management.md) |

## 配置与交互

- 新增 `[SplitPane]`，字段为 `version=1`、`assets_tree_width=320` 和 `spine_bones_width=280`。单位为逻辑像素。首栏最小值分别为 200、256，读取上限为 7680。版本无效时恢复两栏，单项无效时只恢复该项。窄窗口只临时压缩，重新放大后使用原偏好。
- 在“设置”中的“工作台”恢复两栏。仅清除 `[Preferences]` 中的 `ui_corner_radius` 与 `background_mask_opacity`。旧文件在正常保存时清理，保留同名的其他区段键、未知字段和注释。NTE 的 `background_mask` 默认不透明度为 50％。
- GPUI 测试覆盖水平、垂直与嵌套拖动，松手回调一次，260×120 小容器恢复，工作台 540 像素偏好在窄窗口和切换页面后恢复。另在工作区临时 INI 实测拖动过程中仍为 320，松手后为 384，骨骼栏仍为 371。点击恢复后两栏变回默认值，额外字段不变。Windows 文件锁测试验证失败时保留原配置并清理临时文件。
- 真实视图测试覆盖六页点击、焦点回收、F9、F12、标题栏恢复显示、窗口缩放、浮层输入拦截与下载确认队列。离页、最小化状态和标签切换时，非活动页面的动画不再请求帧。日志页反复进入三次，保留文本、级别、跟随开关和输入实例，追加一次只收到一次刷新，隐藏时为零。
- 工作区格式检查、锁定依赖的编译、全部目标 Clippy 严格检查与测试通过。92 项测试通过，失败与忽略为 0。其中正式 UI 31、Kit 13、Gallery 3、核心 8、社区 6、模组 15、工作台 15、渲染 1。独立 Kit 测试通过。以 `MODSTUDIO_GALLERY_SMOKE=1` 运行 Gallery，首帧后正常退出。Windows 离屏图检查 1120×760 和 840×540 下的分栏示例。

## 后续检查

首次按需创建已经在日志页验证，其他功能的状态对象在各自迁移时移入缓存。仅注册 NTE，尚无第二个正式游戏可用于跨游戏业务测试。当前检查使用隔离配置，未启动背景服务。操作系统实际窗口拖动、原生焦点、在线服务和真实业务数据另列入后续验收。
