# 组件与示例

ModStudio 通过 `nyui::components` 使用通用组件，通过 `nyui::gpui` 使用窗口、实体和事件类型。页面保存业务状态、输入实体与订阅，渲染时重新组合控件。为列表项、菜单项和嵌套分栏分配稳定标识，避免排序后把焦点或动效交给另一项。

在 ModStudio 仓库根目录执行以下命令，查看相邻 NyUI 仓库中的通用示例。

```powershell
cargo run --manifest-path ../NyUI/Cargo.toml -p nyui-gallery --locked
```

示例源码位于 `../NyUI/crates/nyui-gallery/src/stories/`。产品主题、原生窗口遮挡和模组操作需在 ModStudio 中单独核对，见[主题与动效](themes.md)和[状态管理](state-management.md)。以下代码片段用于页面构建或事件处理，`cx` 与 `window` 由所在的 GPUI 回调提供。

## 按钮与图标

`Button` 默认为中号次要按钮。用 `ButtonVariant` 选择主要、次要、透明、危险或反色样式。深底面板的按钮使用 `Inverse`，保留透明底、反色文字、描边和焦点环。用 `ButtonSize` 选择 `Compact`、`Small` 或 `Medium`。单个按钮有特殊配色需求时，可用 `token_override(ButtonOverride { … })` 覆盖背景或前景。

```rust
use nyui::components::{Button, ButtonVariant};

Button::new("apply")
    .label("应用更改")
    .variant(ButtonVariant::Primary)
    .loading(busy)
    .on_click(cx.listener(|this, _, window, cx| this.apply(window, cx)))
```

- `toggled(active)` 上报切换状态。选中后的普通按钮使用强调描边与浅色高亮，反色按钮沿用反色表面。
- `icon` 在文字前添加图标，`icon_only` 还需提供读屏名称。图标可用 `IconName`、SVG 资源路径或 `Arc<RenderImage>`。应用通过 `CompositeAssets::with_custom` 提供[自定义资源](../../crates/modstudio-ui/src/assets.rs)。
- `spin_icon(true)` 让 SVG 旋转，按钮仍可点击。需要防止重复提交时用 `loading` 或 `disabled`。加载中的文字按钮显示处理中提示，纯图标按钮显示加载图标。除标题栏的六个控制按钮外，不添加悬浮提示。

## 下拉框与右键菜单

`Select` 接收触发按钮和读屏名称，`SelectMenu` 提供选项、当前值和变更回调。选中值由宿主保存。

```rust
use nyui::components::{Button, Select, SelectMenu};

let menu = SelectMenu::single("sort", self.sort, cx.listener(|this, &next, _, cx| {
    this.sort = next;
    cx.notify();
}))
.option("sort-name", "名称", 0)
.option_with_icon("sort-time", "修改时间", 1, "icons/clock.svg");

Select::new(Button::new("sort-trigger").label(["名称", "修改时间"][self.sort]), "排序方式")
    .menu(menu)
```

- 单选的当前项右侧显示圆点，选中后收起。多选用 `SelectMenu::multiple`，回调收到完整的下一组选中值切片。`clearable()` 提供清空入口，需要清空后收起菜单时再设置 `close_on_clear(true)`。见[设置页](../../crates/modstudio-ui/src/features/settings/view.rs)。
- `option_with_icon` 同时支持 SVG 与位图。产品菜单图标为 15 个逻辑像素，图文间距为 8 个逻辑像素。需要自定义触发器时可组合 `anchor`、`focus_handle` 和 `trigger_with`，见[游戏选择器](../../crates/modstudio-ui/src/app/game_picker.rs)。
- 方向键、Home 和 End 移动选项，回车确认，Esc 关闭。通过 `nyui::components::select::has_mounted_select(window_id, cx)` 检查当前窗口的菜单，退场期间仍为真。[原生网页](../../crates/modstudio-ui/src/app/webviews.rs) 据此保持避让。NyUI 的 `on_mouse_navigation` 在捕获阶段处理侧键，返回收起菜单，前进不切页。
- [模组右键菜单](../../crates/modstudio-ui/src/features/library/menus.rs) 使用 `ContextMenu::new(id, position, min_width, content)`，再传入 `.progress(frame.progress, frame.exiting)`。菜单按内容展开，在窗口边缘移位，内容超高时可滚动。[托盘弹窗](../../crates/modstudio-ui/src/app/tray.rs) 使用 `.shadow(false)` 关闭菜单阴影。

## 表单

默认用 `Surface::Panel`。深色弹窗里的输入框和开关传入 `.surface(Surface::Inverse)`。宿主保存 `Entity<InputState>` 或 `Entity<TextareaState>`，分别交给 `TextInput` 和 `TextArea`。订阅 `InputEvent` 处理变更、失焦或回车，文本选择、剪贴板和输入法由底层编辑器处理。

```rust
use nyui::components::{FormField, TextInput, Toggle};
use nyui::gpui::px;

FormField::new("名称", TextInput::new(&state).invalid(invalid))
    .label_width(px(150.))
    .help("输入用于列表展示的名称。");

Toggle::switch("save", "自动保存")
    .checked(enabled)
    .on_change(cx.listener(|this, &value, _, cx| {
        this.enabled = value;
        cx.notify();
    }));
```

`invalid` 只改变输入框外观，校验由宿主完成。`FormField::error` 优先于帮助文字，`stacked` 适合窄列。`Toggle::checkbox` 支持通过 `state` 设置三态，列表复选框可用 `row_reveal` 控制渐显。回调中的下一状态需要由宿主写回。

## 多行编辑器

[高级设置](../../crates/modstudio-ui/src/features/settings/mod.rs) 为每份 INI 文档创建一次 `CodeDocument`，通过 `input()` 订阅变更并加载文本。页面重新绘制时复用同一文档，避免丢失选区和撤销记录。

```rust
use nyui::components::{CodeDocument, CodeEditor, SyntaxKind};
use nyui::gpui::px;

let mut document = CodeDocument::new(window, cx);
document.input().update(cx, |editor, cx| {
    editor.set_value("key=值", window, cx);
});
document.set_highlights([(0..3, SyntaxKind::Property), (4..7, SyntaxKind::String)]);
CodeEditor::new(&mut document, "编辑示例", cx).height(px(92.))
```

加载或编辑后按 UTF-8 字节区间提交高亮。上例中的“值”占三个字节。`SyntaxKind` 支持注释、关键字、属性、字符串、函数、数字与错误。换肤会刷新配色，INI 解析和保存策略由设置页维护。

## 对话框与通知

[业务弹窗](../../crates/modstudio-ui/src/app/modals.rs) 使用 `Dialog::new(id, title).surface(Surface::Inverse).into_panel()`。构造面板前可设置 `subtitle`、`description`、`notice`，按顺序加入 `body` 与 `action`。任务是否允许取消、数据是否仍有效和操作能否执行由业务层判断。

[窗口浮层](../../crates/modstudio-ui/src/app/overlays.rs) 按绘制顺序确定顶层，统一协调焦点、遮罩与退场快照。主壳在挂载所有图层后调用 `nyui::overlay::guard_layers(root, exiting)`，拦截顶层退场期间的键盘、鼠标和滚轮输入。涉及 WebView2 的页面要同步检查遮挡与焦点恢复。

通用弹窗可用 `open_dialog` 替换当前顶层，或用 `push_dialog` 叠加一层。`close_dialog` 主动关闭顶层，`confirm` 仅在用户确认后执行回调。页面内的短提示使用 `InlineNotice`，任务运行且页面可见时可传入 `activity_icon`。

窗口通知由 NyUI 的 `NyOverlayPlugin` 托管。每个窗口有独立的右下角通知栈。

```rust
use nyui::components::{Toast, ToastKind};
use nyui::overlay::show_toast;

show_toast(window, cx, || {
    Toast::new("settings-saved", ToastKind::Success, "已保存设置。")
});
```

- 构建闭包会重复执行，发送通知应放在状态变化点。相同 ID 替换旧通知并重新计时，不同 ID 可以共存。默认时长 4.2 秒，`.duration(None)` 保持显示。
- `dismiss_toast(id, window, cx)` 启动退场，`has_toast(id, window, cx)` 在退场结束前仍为真。`on_dismiss` 在通知移除后执行。
- [主窗口](../../crates/modstudio-ui/src/app/shell.rs) 用固定 ID 更新操作反馈，并校验通知序号。点击 `Toast::action` 后开始退场并立即取走重试操作，旧通知的关闭回调不能移除新反馈。见[模组占用时的重试流程](state-management.md#通知与操作重试)。

## 任务进度和分栏

`ProgressBar` 需要稳定的任务标识和读屏名称。确定进度用 0 到 1 的比例，省略 `value` 显示不定进度。`animated(false)` 可直接显示新值。

```rust
use nyui::components::{ProgressBar, ProgressTone};

let download = ProgressBar::new("download", "下载进度").value(0.35);
let busy = ProgressBar::new("operation", "正在写入").tone(ProgressTone::OnAccent);
```

`SplitPane::horizontal` 和 `SplitPane::vertical` 支持嵌套。`first_size` 指定首栏期望尺寸，`minimums` 设定两侧下限，`first_max` 限制首栏上限。窄窗按比例临时压缩下限，恢复空间后重新应用期望尺寸。

[侧栏布局](../../crates/modstudio-ui/src/app/sidebar.rs) 使用 `edge_divider()` 去掉分栏留白，`reset_size` 指定双击恢复值。`on_resize` 回传首栏尺寸，宿主在尺寸变化时发出事件并保存偏好。

## 导航与角色特效

[主窗口](../../crates/modstudio-ui/src/app/shell.rs) 和顶层浮层通过 NyUI 的 `on_mouse_navigation` 接收侧键，原生 WebView2 子窗口自行处理网页历史。[页面导航](../../crates/modstudio-ui/src/app/navigation.rs) 在切换和回放前用 `NavigationHistory::record` 记录当前位置，保留同一帧内的多次切换。切换游戏时随页面缓存重置历史。

`NavList` 管理普通选中项的滑动高亮。侧栏用 `Surface::Inverse`，图标通过 `IconSource` 传入。角色的特殊配色来自[产品主题](themes.md#分类样式)，只给当前选中的角色加背景层。

```rust
use nyui::components::{HighlightEffect, NavigationItem, Surface};

let item = NavigationItem::new("category-nanali", "娜娜莉")
    .surface(Surface::Inverse)
    .selected(true);
if let Some(paint) = crate::themes::current(cx).category("娜娜莉") {
    item.background_layer(HighlightEffect::new(paint).ripple(ripple))
} else {
    item
}
```

`on_select` 收到点击事件。用 `Ripple::from_click(event, cx)` 保存窗口逻辑坐标和开始时间，键盘激活时取按钮中心。将波纹和角色标识一起保存，避免切换分类后继续显示上一次点击的波纹。实际接线见[模组库](../../crates/modstudio-ui/src/features/library/view.rs)。
