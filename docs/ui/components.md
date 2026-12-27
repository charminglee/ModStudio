# 组件与示例

先运行 `cargo run -p modstudio-ui-gallery --locked`，查看真实 Builder 的渲染结果。示例源文件位于 `crates/modstudio-ui-gallery/src/stories/`。组合控件的父层负责分配稳定标识，回调由宿主绑定。

## Button

`button.rs` 展示主要、次要、危险、深底四种外观和小、中两种尺寸。默认次要、中号。深底浮层内使用 `ButtonVariant::Inverse`，保留透明底、浅色文字、描边和键盘焦点环。启用时支持鼠标、回车和空格，禁用和加载时不绑定点击回调。加载期间显示“处理中…”。外观差异优先使用语义变体，特殊背景或前景才使用 `ButtonOverride`。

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

`disclosure("按钮状态矩阵", expanded)` 用于展开按钮。由宿主维护展开状态，控件报告读屏名称和展开状态，附带的图标放在文字后方。

`toggled(active)` 用于状态切换型开关按钮（纯图标或图文均适用），自动上报读屏切换状态。关闭态采用常规纸面底色、次要前景与标准边框，开启态使用主题的浅强调底色（`highlight`）、深强调前景（`on_highlight`）和加粗 1 像素的主题强调描边（`accent`），同时补偿水平内边距以保持切换尺寸稳定，与实心主要按钮保持清晰分层。

## 下拉框

`dropdown.rs` 的 `Dropdown` 在 `Button` 上增加展开状态和方向箭头。传入按钮、读屏名称和菜单，按钮的尺寸、外观、禁用和加载状态仍然生效。宿主持有选中值，在回调里更新数据并通知界面重绘。每个菜单和选项都需要稳定标识。

- `DropdownMenu::single` 以右侧的实心圆点标记当前项。选中后回调收到该项的值，菜单收起。
- `DropdownMenu::multiple` 以右侧的勾标记已选项。点击可连续增选或取消，回调收到完整的下一组选中值。加上 `clearable()` 后，点击“清除”会清空并收起。
- 单选和多选均可用 `option_with_icon(id, label, value, path)` 在文字左侧显示 SVG 图标，也可用 `option_with_image(id, label, value, image)` 显示已解码的 `Arc<RenderImage>` 位图。两种图标与右键菜单共用 15 像素的尺寸，图文间距为主题的 `gap`。同一菜单可混用不同类型的选项，使用 `option` 时不留图标空位。
- 两种菜单的文字都靠左，右侧保留等宽的标记区。长文字省略，读屏保留全名。Gallery 的“下拉框”可试用排序方式和附加列。

```rust
use modstudio_ui_kit::button::Button;
use modstudio_ui_kit::dropdown::{Dropdown, DropdownMenu};

let menu = DropdownMenu::single("sort", self.sort, cx.listener(|this, &next, _, cx| {
    this.sort = next;
    cx.notify();
}))
.option("sort-name", "名称", 0)
.option_with_icon("sort-time", "修改时间", 1, "icons/clock.svg");

Dropdown::new(Button::new("sort-trigger").label(["名称", "修改时间"][self.sort]), "排序方式")
    .menu(menu)
```

右键菜单使用 `ContextMenu::new(id, position, min_width, content)`，传入稳定标识、点击位置、最小宽度和菜单内容。有进退场动效时调用 `transition(&frame)`。菜单默认显示阴影，托盘等独立弹窗可用 `shadow(false)` 关闭阴影。组件按内容展开，窗口空间不足时自动移位并限制高度，超出部分可滚动。Gallery 的“下拉框”页面可右键试用。

所有下拉框统一通过 `Dropdown::menu` 渲染，由 Kit 托管开关状态、主题 `popover` 进退场动效、选项悬停过渡、全屏遮罩拦截、自动翻转定位、键盘导航与焦点恢复。需要右对齐、绑定外部焦点句柄或自定义按钮内容（如游戏切换按钮的徽标）时，可链式使用 `anchor`、`focus_handle` 和 `trigger_with`。宿主需要判断原生视图遮挡或响应返回侧键时，可调用 `has_mounted_dropdown` 与 `dismiss_dropdown`。

## 图标按钮

`Button::icon` 在文字前添加 SVG，`icon_only` 使用方形按钮，并要求传入读屏名称。资源由宿主注册。自定义内容区中的可聚焦控件通过 `Dimensions::focus_ring` 绘制焦点环，深色区域使用主题的 `canvas` 色。纯图标按钮在加载时显示省略号，禁用和加载都不响应激活。组件不生成悬浮提示。`spin_icon(true)` 使用主题的旋转周期，仅适用于图标，仍允许点击。需要防重时使用 `loading` 或 `disabled`。

```rust
Button::new("reset-field").icon_only("icons/trash.svg", "清空名称")
```

## 表单

`form.rs` 的“常规”“禁用”“错误”切换共用输入实体。浅色区域采用默认的 `ControlSurface::Panel`，深色弹窗设为 `ControlSurface::Inverse`。

- `TextInput::new(&state)` 复用宿主的 `Entity<InputState>`，由原生输入实现处理光标、选择、剪贴板和输入法。宿主订阅 `InputEvent` 处理更改、失焦和回车。`leading_icon` 可在输入区域前显示搜索等图标，点击它同样聚焦输入框。`invalid` 仅标记错误外观，校验由宿主执行。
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

## 多行编辑器

表单示例中的 `CodeEditor` 和高级设置使用同一组件。宿主只创建一次 `CodeDocument`，通过 `input()` 订阅 `InputEvent`、读取选区或设置整段文字。编辑器不自动换行，支持行号、键盘操作和禁用状态。

```rust
use modstudio_ui_kit::editor::{CodeDocument, CodeEditor, Syntax};

let mut document = CodeDocument::new(window, cx);
document.input().update(cx, |editor, cx| {
    editor.set_value("key=值", window, cx);
});
document.set_highlights(vec![(0..3, Syntax::Property), (4..7, Syntax::String)]);
CodeEditor::new(&mut document, "编辑示例", cx)
    .height(px(92.0))
    .disabled(false)
```

程序载入和用户编辑后，宿主按新文本的 UTF-8 字节区间提交高亮并通知视图更新。分类支持注释、关键字、属性、字符串和错误。换色时复用同一批区间，按当前主题更新样式，保留输入实体、选区与撤销记录。INI 语法和保存策略留在设置页。

## 对话框和通知

`feedback.rs` 在画廊展示常规、处理中、失败和长文本。可点取消、保存、重试和重新预览。正式界面的对话框遮罩、焦点约束与业务任务由应用框架持有。

- `Dialog` 按顺序加入 `body` 和 `action`，可选的 `subtitle` 显示在标题下方、分隔线上方，`description` 和 `notice` 分别显示在正文开头和末尾。长内容可在对话框内滚动，操作区留在底部。业务层决定哪些操作禁用或加载。面板点击不冒泡到外层遮罩。
- `InlineNotice` 在内容区内呈现单行状态。长文本按宽度省略，读屏名称保留原文。宿主可在可见且任务运行时传入 `activity_icon`，任务结束或页面隐藏时移除图标。Gallery 的“对话框与通知”示例覆盖等待、失败和长文本。
- `Toast` 接受 `ToastKind::Success` 或 `ToastKind::Error`。通过 `icon` 传入已注册的图标。Kit 用当前主题的 `toast` 和 `accent_pop` 播放卡片滑入、图标弹入及卡片淡出动画，动画完成后停止请求帧。
- 绑定 `on_dismiss` 后，点击、键盘激活或计时满 4.2 秒都会开始退场。鼠标移入通知或其操作按钮时清零并暂停计时，移出后重新计满 4.2 秒。重绘保留计时进度。同一位置再次显示相同文案时，传入新的 `revision`，悬停期间替换通知仍保持暂停。
- `Toast::action` 接受按钮和业务回调。点击后立即执行业务回调，Kit 阻止事件冒泡并在退场期间禁用按钮。退场完成后，Kit 调用一次 `on_dismiss`，宿主再移除对应通知。参见[模组占用时的重试流程](state-management.md#通知与操作重试)。

```rust
use modstudio_ui_kit::feedback::{Dialog, InlineNotice, Toast, ToastKind};

Dialog::new("confirm-settings", "保存设置")
    .description("新设置将在本次会话中立即生效。")
    .body("关闭前保存当前更改吗？")
    .action(Button::new("save").label("保存").loading(busy));

InlineNotice::new("progress", "正在保存设置……")
    .activity_icon("icons/loader-circle.svg");

Toast::new("saved", ToastKind::Success, "已保存设置。")
    .icon("icons/circle-check.svg")
    .on_dismiss(cx.listener(|this, _, _, cx| {
        this.toast = None;
        cx.notify();
    }));
```

## ProgressBar

`modstudio_ui_kit::progress::ProgressBar` 使用任务标识和读屏名称。完成比例取 0 到 1，首次显示直接对齐，后续更新按主题时长过渡。比例未知时省略 `value`。常规样式用于下载列表，`on_accent()` 用于强调色顶栏。隐藏、滚出视口或过渡结束后不主动请求帧。Gallery 的“对话框与通知”可切换确定进度和处理中状态。

```rust
let track = ProgressBar::new("download", "下载进度").value(0.35);
let busy = ProgressBar::new("operation", "正在写入").on_accent();
```

## SplitPane

`split.rs` 展示嵌套水平和垂直分栏。控件复用 GPUI 的 `ResizablePanelGroup` 处理拖拽。第一个面板按逻辑像素指定期望尺寸，缺省平分，两侧最小值均不含分隔线留白。窗口过小时，按两侧最小尺寸的比例临时压缩，窗口恢复后重新应用期望值。

`first_max` 限制首栏尺寸。已有边框的面板可用 `edge_divider` 去除分栏留白，边界两侧各 4 个逻辑像素可拖动，双击通过 `on_resize` 报告传入的默认尺寸。画廊的目录栏展示贴边模式，右侧预览和属性展示普通分栏。

`on_resize` 在松手时报告第一个面板的尺寸，宿主监听后更新偏好并通知视图。恢复默认布局时传回默认尺寸。动画、缩放和窗口变化均不写配置。嵌套时为每一层使用稳定标识。

```rust
use modstudio_ui_kit::split::SplitPane;

SplitPane::horizontal("workspace", tree, preview)
    .first_size(px(320.0))
    .minimums(px(200.0), px(300.0))
    .on_resize(cx.listener(|this, &width, _, cx| {
        this.split.left = width;
        cx.notify();
    }))
```

## NavigationItem

画廊目录使用编号型图标，“分类特效”显示标准、静态、渐变与循环四种选中项。正式侧栏可传入 `NavigationIcon::Svg` 或 `NavigationIcon::Avatar` 与数量。用稳定业务标识作为元素 ID，避免排序后移交错误的悬停状态。

`on_select` 收到相对按钮左上角的坐标，回车和空格默认为中心。禁用项不参与键盘导航。外层使用滑动指示器时，先用 `standard_selection` 取得标准选中项标识，借助 `on_bounds` 记录位置，仅在指示器可见时设 `external_highlight(true)`。指定专属配色的分类只在选中时绘制特效。

```rust
use modstudio_ui_kit::navigation::{NavigationIcon, NavigationItem};

NavigationItem::new("general", "通用")
    .icon(NavigationIcon::Svg("icons/settings.svg"))
    .selected(true)
    .disabled(false)
```

## CategoryEffect

`category.rs` 展示标准、静态、渐变与循环色。选中按钮提供相对定位和裁剪，把特效放在文本与图标下方。传入的 `Ripple` 以按钮左上角为原点，保存真实点击位置和开始时间。没有配色时沿用标准选中样式。

```rust
use modstudio_ui_kit::category::CategoryEffect;
use modstudio_ui_kit::tokens::CategoryPaint;

let paint = CategoryPaint::Gradient(colors.highlight, colors.accent);
let effect = CategoryEffect::new(paint).ripple(None);
```
