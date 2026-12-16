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

## CategoryEffect

`category.rs` 展示标准、静态、渐变与循环色。选中按钮提供相对定位和裁剪，把特效放在文本与图标下方。传入的 `Ripple` 以按钮左上角为原点，保存真实点击位置和开始时间。没有配色时沿用标准选中样式。

```rust
use modstudio_ui_kit::category::CategoryEffect;
use modstudio_ui_kit::tokens::CategoryPaint;

let paint = CategoryPaint::Gradient(colors.highlight, colors.accent);
let effect = CategoryEffect::new(paint).ripple(None);
```
