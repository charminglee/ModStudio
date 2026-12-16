# 组件与示例

先运行 `cargo run -p modstudio-ui-gallery`，查看真实 Builder 的渲染结果。示例源文件位于 `crates/modstudio-ui-gallery/src/stories/`。组合控件的父层负责分配稳定标识，回调由宿主绑定。

## Button

`button.rs` 展示主要、次要、危险三种外观和小、中两种尺寸。默认次要、中号。启用时支持鼠标、回车和空格，禁用和加载时不绑定点击回调。加载期间显示“处理中…”。外观差异优先使用语义变体，特殊背景或前景才使用 `ButtonOverride`。

```rust
use modstudio_ui_kit::button::{Button, ButtonSize, ButtonVariant};

Button::new("apply")
    .label("应用更改")
    .variant(ButtonVariant::Primary)
    .size(ButtonSize::Medium)
    .disabled(false)
    .loading(false)
    .on_click(|_, _, cx| cx.stop_propagation())
```

## 图标按钮

`Button::icon` 在文字前添加 SVG，`icon_only` 使用方形按钮，并要求传入读屏名称。资源由宿主注册。纯图标按钮在加载时显示省略号，禁用和加载都不响应激活。组件不生成悬浮提示。

```rust
Button::new("reset-field").icon_only("icons/trash.svg", "清空名称")
```

## 表单

`form.rs` 的“常规”“禁用”“错误”切换共用输入实体。浅色区域采用默认的 `ControlSurface::Panel`，深色弹窗设为 `ControlSurface::Inverse`。

- `TextInput::new(&state)` 复用宿主的 `Entity<InputState>`，由原生输入实现处理光标、选择、剪贴板和输入法。宿主订阅 `InputEvent` 处理更改、失焦和回车。`invalid` 仅标记错误外观，校验由宿主执行。
- `FormField` 协调标题、说明和控件。左列默认占用剩余宽度，右侧需要拉伸时用 `label_width` 固定左列。错误文字优先于常规说明。
- `Toggle` 使用受控值，`on_change` 发出下一状态。使用鼠标、回车或空格激活。禁用时忽略操作，启用时阻止点击冒泡到父行。列表复选框用 `row_reveal` 传入行渐显进度，保留完整点击范围和键盘焦点提示。刻度、滑块和输入焦点过渡仅在变化时请求动画帧。

```rust
use modstudio_ui_kit::form::{FormField, TextInput, Toggle, ToggleKind};

FormField::new("名称", TextInput::new(&state).invalid(invalid))
    .label_width(px(150.0))
    .help("切换示例后保留输入。");

Toggle::new("save", ToggleKind::Switch, "自动保存")
    .checked(enabled)
    .on_change(cx.listener(|this, &value, _, cx| {
        this.form.enabled = value;
        cx.notify();
    }));
```

## CategoryEffect

`category.rs` 展示标准、静态、渐变与循环色。选中按钮提供相对定位和裁剪，把特效放在文本与图标下方。传入的 `Ripple` 以按钮左上角为原点，保存真实点击位置和开始时间。没有配色时沿用标准选中样式。

```rust
use modstudio_ui_kit::category::CategoryEffect;
use modstudio_ui_kit::tokens::CategoryPaint;

let paint = CategoryPaint::Gradient(colors.highlight, colors.accent);
let effect = CategoryEffect::new(paint).ripple(None);
```
