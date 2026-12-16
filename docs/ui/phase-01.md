# 阶段 01｜主题基础设施与独立画廊

2026 年 12 月 16 日，在 `refactor/ui-architecture` 分支完成。基于 `4699d45` 与[阶段 00 审计](phase-00-audit.md)，NTE 沿用现有主题。工作区共用根锁文件、GPUI Kit 0.13.0 和 `build/`，没有新增第三方包。

## 本阶段交付

| 提交 | 文件与职责 |
|---|---|
| `b73409a` | 根 `Cargo.toml`、`Cargo.lock` 注册 Kit。`crates/modstudio-ui-kit/Cargo.toml` 与 `src/lib.rs` 定义包及入口，`tokens/` 放置三层令牌，`theme/` 实现定义、注册、NTE 预设和切换，`adapter.rs` 同步第三方主题，`motion.rs` 处理真实时长和插值 |
| `1ca3f52` | 正式 UI 引入 Kit。`theme.rs`、`lib.rs` 和 `overlays.rs` 共用启动设置。`views/mod_library.rs` 缓存分类样式，`views/sidebar.rs`、`views/settings.rs`、`views/workbench.rs` 更新侧栏接口。`graphics.rs`、`motion.rs` 移除旧特效和时长，Kit 的 `category.rs` 负责可见时绘制 |
| `a6cfd58` | 根清单和锁文件注册 Gallery。Kit 的 `button.rs` 提供按钮，Gallery 的 `Cargo.toml`、`src/main.rs`、`app.rs` 和 `stories/` 提供独立入口、导航、主题概览、按钮调试和分类示例 |

## 检查记录

- `cargo tree --locked` 核对三个包。Kit 直接依赖仅有 gpui-kit。Gallery 直接依赖 gpui-kit、modstudio-ui-kit。正式程序依赖树无 Gallery。
- `cargo fmt --all -- --check`、`cargo check --workspace --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings` 均通过。初次分步编译遇到测试模块尚未写入、闭包多余的可变绑定，已修正并复测。
- `cargo test --workspace --locked` 通过 75 项，其中 Kit 9 项、Gallery 1 项、UI 23 项、核心 5 项、社区 6 项、模组 15 项、工作台 15 项、渲染 1 项。另运行 `cargo test -p modstudio-ui-kit --locked`。未启动背景服务。
- `cargo run -p modstudio-ui-gallery --locked` 配合环境变量 `MODSTUDIO_GALLERY_SMOKE=1` 打开窗口并在下一帧退出。正常使用时不设置该变量。
- 本机临时验证程序在两个 Windows 窗口加载相同 Gallery 源码，通过 GPUI 的 `render_to_image` 导出 1120×760、840×540 两组图。检查字体、主题概览、按钮矩阵、分类渐变和循环色边框。调整留白后，默认窗口可完整展示时长，较小窗口保留纵向滚动。临时程序仅开放示例选项用于选取画面。
- 同一程序在两个已打开的窗口中交替调用适配器，预热 200 次，再分别测量 1000 次。修改主色、底色和主按钮，断言读回值。只写颜色时中位数 19.4 微秒，P95 为 31.9 微秒。同时写入字体、字号和圆角时为 19.4 和 31.6 微秒。差距很小。此处仅测直接调用，未计后续布局、合成和呈现。保留离散属性在最后一帧更新的策略。
- GPUI 测试窗口验证合成主题的反向切换、焦点、输入、键盘和停帧。分类特效测试验证滚出视口停帧、部分可见续帧与波纹结束。按钮验证鼠标、空格、回车、禁用及加载。画廊验证属性调整和切页保留状态。

## 后续验收

本阶段没有重建所有页面。旧页面仍有固定颜色和旧交互动效。正式主题仅有 NTE，第二套数据仅存在于测试中。跨游戏实测、Windows 中文输入法候选窗、WebView2、正式业务操作和整机性能复测留给后续阶段。依据[实施方案](../ModStudio%20UI%20重构计划.md)，后续按组件、布局和框架、功能页面、原生联调、清理顺序验收。
