# 主题、设计令牌与动效

正式 UI 启动时调用 `theme::install_for_last_game`，当前唯一游戏为 NTE。是否恢复上次分类只影响游戏内选择。Gallery 直接枚举 `ThemeManager::registry(cx).ids()`。两个入口都先调用 `gpui::init`，再安装内置主题。

## 三层令牌

1. Kit 内部的 `tokens/primitive.rs` 维护原始色板与基础数值。
2. `theme/nte.rs` 把色板和数值映射到 `Colors`、`Typography`、`Dimensions`、`Elevation`、`MotionTokens`。NTE 沿用暖白纸面、墨黑正文与朱红强调，界面字体为 Microsoft YaHei UI，等宽字体为 Consolas。
3. 注册时解析 `ComponentTokens`。主按钮默认继承 `accent` 和 `on_accent`，主题的 `primary_button` 按字段覆盖。单个按钮的 `token_override` 优先级最高，不改写缓存。

`ThemeDefinition` 的必填字段由 Rust 检查。空标识、空字体、异常尺寸、无效禁用透明度和零循环周期会被拒绝。重复注册不覆盖现有主题。未注册的标识返回 `ThemeError::Unknown`，切换失败保留当前快照。

## 使用与切换

```rust
use modstudio_ui_kit::theme::{NTE, ThemeManager, ThemeRegistry};

ThemeManager::install(ThemeRegistry::builtins(), NTE, cx)?;
let colors = ThemeManager::current(cx).colors;
ThemeManager::switch_to(NTE, window, cx)?;
```

注册表保存已解析快照。渲染直接读当前快照。主题切换期间，`target` 返回目标标识，`current` 提供可见样式。颜色按 RGBA 插值，透明度和阴影共享进度。字体、尺寸、动效参数与分类表在结束帧一起切换。快速改向从上次可见快照继续。切换窗口关闭时直接落到目标。每次采样合并为一次第三方 `Theme::update`。

`Motion::progress` 按真实时间采样，零时长直接落定。NTE 使用 140、240、360 毫秒交互动效，主题过渡 500 毫秒，背景 900 毫秒。循环色每 6 秒一轮，点击波纹 620 毫秒。不要为装饰效果创建固定频率定时器。

## 背景遮罩

`Colors::background_mask` 同时定义颜色和不透明度，NTE 默认使用墨黑色及 50％ 不透明度。切换主题时沿用统一过渡进度。F9 显隐只改变遮罩的可见比例，完整显示时恢复为当前主题值。画廊的主题概览展示此值。

原有 INI 中 `[Preferences]` 下的 `background_mask_opacity` 和 `ui_corner_radius` 不再参与读取，下次正常保存时移除，其他节中的同名键保留。

## 分类样式

`ResolvedTheme::category` 返回可选的 `CategoryPaint`。分类列表重建时解析并缓存。缺省使用标准分类按钮，静态色和渐变色自身不请求帧，循环色只在选中效果可见、窗口激活时请求下一帧。仅用于模组库左侧按钮的边框、发光与波纹。头像选择及分类类型与配色无关。
