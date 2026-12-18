# 主题、设计令牌与动效

正式 UI 启动时通过 `Session::start` 将游戏规则中的 `theme` 与已注册的主题标识匹配。异环默认使用 `NTE`，白银之城默认使用 `SP`。切换游戏时由正式 UI 调用 `ThemeManager::switch_to`，Kit 只处理主题和过渡动画。启动时会跳过主题标识未注册的游戏并记录警告。是否恢复上次分类只影响游戏内选择。Gallery 直接枚举 `ThemeManager::registry(cx).ids()`。两个入口都先调用 `gpui::init`，再安装正式 UI 提供的主题。

## 自动注册

正式 UI 和 Gallery 共用 `crates/modstudio-ui/build.rs`。构建脚本按文件名排序，扫描 `crates/modstudio-ui/src/themes/` 直属的所有 `.rs` 文件，在 Cargo 的 `OUT_DIR` 中生成模块声明和构造函数列表。两个入口都通过 `themes::registry()` 创建空注册表并逐项调用 Kit 的 `register`。

新增主题时，参照 `themes/sp.rs` 创建一个文件，定义唯一的 `ID`，提供 `pub fn definition() -> ThemeDefinition`，并在游戏的 `game.ini` 中设置对应的 `theme`。构建脚本跟踪目录变化，重新编译即可生效。文件名不决定主题标识。Gallery 默认使用 `NTE`。游戏规则与主题分别注册，多款游戏可以复用一个主题，见[注册内置游戏](../../README.md#注册内置游戏)。

## 三层令牌

1. Kit 的 `tokens/primitive.rs` 维护原始色板与基础数值。
2. `themes/nte.rs` 和 `themes/sp.rs` 把色板和数值映射到 `Colors`、`Typography`、`Dimensions`、`Elevation`、`MotionTokens`。SP 使用冷银纸面、靛蓝外壳和钴蓝强调色。NTE 沿用暖白纸面、墨黑正文与朱红强调，界面字体为 Microsoft YaHei UI，等宽字体为 Consolas。详情页的标题行高和统计字级按宽窄窗口分别选择。`Elevation` 区分普通禁用、深底禁用和处理中三种不透明度。多行编辑器从 `Typography` 读取 `mono` 字号和 `editor_line` 行高。
3. 注册时解析 `ComponentTokens`。主按钮默认继承 `accent` 和 `on_accent`，主题的 `primary_button` 按字段覆盖。单个按钮的 `token_override` 优先级最高，不改写缓存。

`ThemeDefinition` 的必填字段由 Rust 检查。空标识、空字体、异常尺寸、越界字重、负圆角、无效投影、无效禁用透明度和零循环周期会被拒绝。重复注册不覆盖现有主题。未注册的标识返回 `ThemeError::Unknown`，切换失败保留当前快照。

正文、说明和分区标题等字级与行高由 `Typography` 分别定义。控件、面板和弹窗从 `Dimensions` 取间距、圆角和边框。修改边框宽度不会改变文字大小。菜单的偏移投影和浮层的双层阴影使用 `Elevation`，阴影的颜色、位置、模糊和扩散在换色时随进度过渡。Gallery 的主题概览可检查文字层级、控件尺寸和圆角。

## 使用与切换

```rust
use crate::themes;
use modstudio_ui_kit::theme::ThemeManager;

ThemeManager::install(themes::registry(), themes::DEFAULT_THEME, cx)?;
let colors = ThemeManager::current(cx).colors;
ThemeManager::switch_to(themes::DEFAULT_THEME, window, cx)?;
```

注册表保存已解析快照。渲染直接读当前快照。主题切换期间，`target` 返回目标标识，`current` 提供可见样式。颜色按 RGBA 插值，透明度和阴影共享进度。字体、尺寸、动效参数与分类表在结束帧一起切换。快速改向从上次可见快照继续。切换窗口关闭时直接落到目标。每次采样合并为一次第三方 `Theme::update`。

`Motion::progress` 按真实时间采样，零时长直接落定。NTE 使用 140、240、360 毫秒交互动效，主题过渡 500 毫秒，背景 900 毫秒。循环色每 6 秒一轮，点击波纹 620 毫秒。不要为装饰效果创建固定频率定时器。

局部读取使用 `ThemeManager::current(cx)`。渲染过程中还要更新实体或创建监听器时，可用 `ThemeManager::snapshot(cx)` 持有当前帧的只读快照。快照共享已解析数据，不要跨帧缓存到页面状态中。

## 过渡与帧调度

从 `ThemeManager::current(cx).motion` 获取语义时长与曲线。交互事件和绘制都用 `cx.background_executor().now()`。正式环境按真实时间推进，测试可推进 GPUI 时钟。没有固定帧率、弹簧或减少动画分支。

- `ScalarTransition::new(0.0)` 保存连续数值。在事件中调用 `set_target(1.0, motion.slide, now)`，重复设置同一目标保持原结束时间。改向从当前值继续。绘制时用 `value(now)` 采样。
- `OneShotTransition::start(now, motion.enter)` 用于单次入场。列表用 `OneShotTransition::staggered(now, motion.stagger)` 和 `item(now, index)`。NTE 长列表前六项最多错开 72 毫秒，其余直接显示。
- `PresenceTransition::new(motion.dialog)` 保留浮层内容。`open` 在退场中可反向，`reopen` 重新入场，`close` 阻止继续操作，`advance` 在退场完成时释放内容。用 `active_mut` 编辑打开的内容，用 `sample` 绘制快照。数据失效可直接 `dismiss`。
- 顶栏和侧栏使用 `NavHighlightState`。自绘的复合控件可用 `InteractionHost` 和 `InteractionMotionBank`，按稳定标识保存悬停和按压。通用按钮、开关和导航项已在内部处理交互。
- 每条活动过渡都要调用 `advance(now)`。用 `|=` 合并结果，避免短路漏掉后续过渡。仅当页面和窗口可见且仍有动画运行时调用 `window.request_animation_frame()`。

Gallery 的“动效预览”使用同一条过渡驱动 `fade`、`slide`、`scale`、`mix_color`。可切换标准、舒缓和强调预设，在播放中反向，核对透明度、像素位移、比例和颜色值。强调曲线允许轻微过冲，颜色和透明度始终限制在有效范围。

## 背景遮罩

`Colors::background_mask` 同时定义颜色和不透明度，NTE 默认使用墨黑色及 50％ 不透明度。切换主题时沿用统一过渡进度。F9 显隐只改变遮罩的可见比例，完整显示时恢复为当前主题值。画廊的主题概览展示此值。

原有 INI 中 `[Preferences]` 下的 `background_mask_opacity` 和 `ui_corner_radius` 不再参与读取，下次正常保存时移除，其他节中的同名键保留。

## 分类样式

`ResolvedTheme::category` 返回可选的 `CategoryPaint`。分类列表重建时解析并缓存。缺省使用标准分类按钮，静态色和渐变色自身不请求帧，循环色只在选中效果可见、窗口激活时请求下一帧。仅用于模组库左侧按钮的边框、发光与波纹。头像选择及分类类型与配色无关。
