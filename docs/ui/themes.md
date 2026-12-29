# 主题、设计令牌与动效

[Session::start](../../crates/modstudio-ui/src/app/session.rs) 启动时用游戏规则中的 `theme` 查找主题。异环使用 `NTE`，白银之城使用 `SP`。未注册主题的游戏会被跳过并记录警告。没有可用规则时，空配置使用 `themes::DEFAULT_THEME`。

正式应用负责游戏选择和配置。会话按当前游戏调用一次 `nyui::init`，随后才创建窗口。切换游戏时，[游戏选择器](../../crates/modstudio-ui/src/app/game_picker.rs) 在完成业务校验后调用 `ThemeManager::switch_to`。是否恢复上次分类只影响游戏内选择。

## 自动注册

[构建脚本](../../crates/modstudio-ui/build.rs) 按文件名排序，扫描 `crates/modstudio-ui/src/themes/` 直属的 Rust 文件，跳过共用的 `tokens.rs`。脚本在 Cargo 的 `OUT_DIR` 生成模块声明与构造函数列表。[themes::registry](../../crates/modstudio-ui/src/themes.rs) 逐项向 NyUI 注册主题。

新增游戏主题时按以下顺序操作。

1. 参照 [sp.rs](../../crates/modstudio-ui/src/themes/sp.rs) 添加主题文件，提供 `pub fn definition() -> ThemeDefinition`。在文件中定义产品色板、动效和角色配色。
2. 用 `ResolvedTheme::build` 接收 `ThemeBuilder::light("主题标识")`，同步通用令牌并挂载 `ModStudioThemeExt`。标识必须唯一，文件名只影响扫描顺序。所有正式主题都需要产品扩展，页面通过它读取当前样式。
3. 在对应游戏的 `game.ini` 中设置同名的 `theme`，重新编译。多款游戏可复用同一主题，见[注册内置游戏](../../README.md#注册内置游戏)。

注册表拒绝重复标识、空字体、无效尺寸与阴影、越界的禁用透明度和零循环周期。切换到未知标识会返回 `ThemeError::Unknown`，当前主题保持不变。

## 产品色板与通用令牌

[异环](../../crates/modstudio-ui/src/themes/nte.rs) 使用暖白纸面、墨黑正文与朱红强调色。[白银之城](../../crates/modstudio-ui/src/themes/sp.rs) 使用冷银纸面、靛蓝外壳、钴蓝强调色与金色焦点环。两套主题共用 [tokens.rs](../../crates/modstudio-ui/src/themes/tokens.rs) 中的字号、行高、间距和圆角，界面字体为 Microsoft YaHei UI，等宽字体为 Consolas。

| 调整目标 | 修改位置 | 同步检查 |
| --- | --- | --- |
| 表格、抽屉、媒体背景和品牌装饰 | 在 `product_colors!` 声明颜色，在各主题中赋值 | 宏自动将新增颜色纳入逐帧插值 |
| 按钮、菜单、表单、弹窗和编辑器 | 在 `ResolvedTheme::build` 映射 NyUI 的 `colors`、`syntax`、`typography` 和 `metrics` | 主按钮使用 `accent` 与 `on_accent`，反色弹窗使用实色的 `inverse_panel`，侧栏保留半透明的产品 `inverse_surface` |
| 详情页文字和统计数字 | 在 `Typography` 与 `TYPOGRAPHY` 配置字级、行高和字重 | 同时核对宽窗与窄窗，编辑器另用 `mono` 和 `editor_line` |
| 禁用、忙碌与阴影 | 在主题中配置 `Elevation` 和 `busy_opacity` | 区分普通禁用、深底禁用与处理中状态。菜单与双层浮窗阴影随主题过渡 |

## 使用与切换

下面的代码在已有会话中切换主题。通用令牌从 NyUI 获取，页面使用 `themes::current` 读取同一帧的产品样式。

```rust
use nyui::theme::{ThemeId, ThemeManager};
use crate::themes;

ThemeManager::switch_to(&ThemeId::from("SP"), cx)?;
let target = ThemeManager::target(cx);
let controls = ThemeManager::current(cx);
let page = themes::current(cx);
```

`target` 是切换目标，两个 `current` 都返回当前可见的只读快照。快照可在本帧创建监听器或更新实体时继续使用，不要跨帧缓存。两套主题双向切换均为 500 毫秒。颜色按 RGBA 插值，透明度、选区、滚动条和阴影同步更新。字体、尺寸、动效参数和分类配色表在结束时切换。中途改向从上次可见帧继续。

NyUI 选取一个可见窗口驱动换肤。驱动窗口关闭或隐藏时，其他可见窗口接手。没有可见窗口、启用减少动画或时长为零时直接应用目标。

## 过渡与帧调度

产品动效由 [motion.rs](../../crates/modstudio-ui/src/motion.rs) 和 [interaction.rs](../../crates/modstudio-ui/src/motion/interaction.rs) 组织，计时、缓动和错峰延迟使用 NyUI 导出的 GPUI Base 能力。交互事件与绘制都从 `cx.background_executor().now()` 取时。测试可以推进 GPUI 时钟。

- 用 `themes::current(cx).motion` 读取产品参数。NTE 的快、常规、慢速过渡分别为 140、240、360 毫秒，SP 分别为 160、280、420 毫秒。
- `ScalarTransition::set_target` 从当前值改向，重复设置同一目标会保留结束时间。绘制时通过 `value(now)` 采样。
- `OneShotTransition::start` 用于单次入场。列表使用 `staggered` 和 `item(now, index)`。前六项错峰，NTE 最多延迟 72 毫秒，SP 最多延迟 84 毫秒，其余直接显示。
- `PresenceTransition` 保留业务浮层的退场内容。用 `active_mut` 编辑打开的内容，`sample` 绘制快照。`close` 后停止交互，`advance` 在退场完成后释放内容。`open` 可在退场中改向，`reopen` 重新入场，数据失效可用 `dismiss` 立即清空。
- 顶栏用实际测量的选中矩形驱动高亮，侧栏使用 `NavList`。自绘控件通过 `InteractionHost` 和 `InteractionMotionBank` 按稳定标识记录悬停和按压。对需要推进的多个状态用 `|=` 合并 `advance(now)`，避免短路漏掉后续状态。页面和窗口可见且仍有动画时才申请下一帧。

## 背景遮罩

`Colors::background_mask` 同时定义颜色和透明度。NTE 默认墨黑、50％ 不透明度，SP 默认午夜靛蓝、48％ 不透明度。F9 只改变可见比例。旧配置中 `[Preferences]` 下的 `background_mask_opacity` 与 `ui_corner_radius` 在正常保存时移除，其他节的同名键保留。

## 分类样式

[模组库侧栏](../../crates/modstudio-ui/src/features/library/view.rs) 用 `ResolvedTheme::category(name)` 查找 `HighlightPaint`。选中且有配色的角色才挂载 `HighlightEffect`，其余使用标准选中样式。配色只控制角色按钮的描边、发光和波纹，头像与分类类型独立处理。

NTE 的 20 个角色每 6 秒循环一轮，波纹持续 620 毫秒。SP 的 4 个角色每 7 秒循环一轮，波纹持续 680 毫秒。点击后用 `Ripple::from_click` 记录窗口坐标和开始时间。开启减少动画时会保留静态描边并跳过波纹。

## 验证

在仓库根目录运行 `cargo test -p modstudio-ui --locked`。其中 [主题测试](../../crates/modstudio-ui/src/tests/themes.rs) 核对角色配色、菜单尺寸、按钮颜色、双向换肤中间帧和 500 毫秒结束帧。通用控件示例与正式应用的检查范围见[组件与示例](components.md)和[架构说明](architecture.md)。
