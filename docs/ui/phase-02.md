# 阶段 02｜通用组件与画廊

2026 年 12 月 16 日，分支 `refactor/ui-architecture`。基于[阶段 01](phase-01.md)的 NTE 主题，扩展[组件 API](components.md)。本阶段的工作区检查、交互测试与两种窗口尺寸的画面复核通过，尚未进行 Windows 输入法人工操作和完整业务验收。

## 实现范围

| 提交 | 本阶段改动 |
|---|---|
| `8285cc4`、`55f90b6` | Kit 的 `button.rs` 支持图标和读屏名称，`motion.rs` 共用交互过渡，`form.rs` 实现受控开关、复选框、输入与表单。Gallery 的 `main.rs` 加载完整图标集，`stories/form.rs` 展示表单 |
| `b9ca869` | 正式 UI 的 `views/settings.rs`、`views/modals.rs` 与 `views/mod_library.rs` 复用表单控件。`lib.rs`、`graphics.rs` 清理旧焦点和开关绘制。`overlays.rs` 增加真实视图的回归用例 |
| `4acf958`、`d24650e` | Kit 的 `feedback.rs` 和同名 Story 提供对话框与通知。正式 UI 的 `views/modals.rs` 迁移十类业务对话框，`lib.rs` 接入通知，`graphics.rs` 与 `theme.rs` 移除旧绘制和冗余色值 |
| `3d1ecb1`、`22d6c7c` | Kit 的 `navigation.rs` 共用导航，`tokens/semantic.rs`、`theme/mod.rs` 与 `theme/nte.rs` 统一控件尺寸、颜色及焦点环。Gallery 的 `app.rs`、`stories/mod.rs` 和 `stories/category.rs` 使用真实导航。正式 UI 的 `views/sidebar.rs` 保留指示器、滚动和定位，模组库、工作台与设置负责业务选择。`motion.rs` 移除闲置交互状态 |

## 检查结果

- `cargo fmt --all -- --check`、`cargo check --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 均通过。
- `cargo test --workspace --locked` 通过 82 项，失败与忽略均为 0。Kit 12 项、Gallery 2 项、UI 26 项、核心 5 项、社区 6 项、模组 15 项、工作台 15 项、渲染 1 项。单独执行 `cargo test -p modstudio-ui-kit --locked` 通过。
- `MODSTUDIO_GALLERY_SMOKE=1` 下执行 `cargo run -p modstudio-ui-gallery --locked`，真实窗口首帧后自动退出。测试没有启动背景服务。
- 使用 GPUI 测试窗口验证鼠标、回车、空格、焦点、禁用、加载、内边距聚焦、全选、复制、粘贴中文、剪切与退格。修正键盘焦点边框引起的 2 像素偏移。导航波纹的鼠标落点与键盘中心坐标均通过断言。
- 业务测试验证导入时删除压缩包的反向映射及名称留存，清缓存行与方框各切换一次且锁定时无操作，点击批选边缘不进入详情。重命名焦点、弹窗退场、队列与筛选等既有用例通过。
- 在 Windows 使用 GPUI 离屏导图复核 1120×760 和 840×540 两组画面，包含主题、按钮、四种分类状态、两种表单状态与四种反馈状态。修复清空图标缺失、对话框圆角外溢和小窗口操作区超出首屏。测试窗口另以 420×360 验证超长内容下的实际点击和边界。

## 阶段 03 已确认事项

- 保留本次运行内所有已访问页面，隐藏时暂停非必要工作。下载和安装继续执行。
- 删除旧圆角和遮罩透明度配置，遮罩由主题控制。其他配置沿用。新增分栏字段，版本、范围或尺寸无效时安全回退，独立验证配置迁移。
- 输入法候选窗、真实模组安装和下载、WebView2 遮挡与多屏缩放留待业务和原生集成验收。
