# ModStudio UI 架构重构方案

> 已在独立分支完成阶段 01～06 的代码迁移。当前实现与测试范围见[开发入口](ui/architecture.md)、[最终验收](ui/phase-06.md)和[交付清单](ui/交付清单.md)。技术栈为 Rust 与 GPUI。下文示例用于说明目标，实际接口见[组件文档](ui/components.md)。

## 01. 重构目标与约束

采用架构重构与全新设计系统同步建设的方案。解除对 NTEMM 原视觉的逐像素复刻约束，允许重新设计页面结构、视觉与交互；原则上保留已有业务功能。面向未来跨游戏、跨引擎的 Mod 管理场景，重点解决组件重复、主题不一致、根状态膨胀、页面耦合及 AI 开发规范缺失。

### 现状基线

此前仓库审阅显示：现有 `modstudio-ui/src/lib.rs` 集中管理大量页面状态、动画和 WebView；`theme.rs` 管理固定颜色、角色配色及 GPUI Kit 主题同步；`views/settings.rs`、`views/community.rs`、`views/modals.rs` 等重复实现按钮、表单和弹窗样式。现有业务包括模组管理、GameBanana/AyakaMods 社区、UE 资源浏览、模型预览、Spine、WebView2 与动态背景。此前读取的依赖版本为 gpui-kit 0.13.0、gpui-webview 0.13.0，Rust edition 2024；实施前以当前分支 Cargo.toml/Cargo.lock 为准。

### 已确认决策总表

| 领域 | 决策 |
|---|---|
| 目标 | 架构重构 + 全新设计系统 |
| 正式 UI 架构 | 双 Crate，另设独立 Gallery 工具 |
| 组件实现 | 原生 GPUI 与 GPUI Kit 混合 |
| Token | Primitive / Semantic / Component 三层 |
| 主题 | Rust 代码定义、游戏独立主题、实时切换及过渡。首期仅建立 NTE 主题，视觉沿用现有主题 |
| 分类专属配色 | 游戏主题可为任意分类定义静态色、渐变色或动态循环色，仅作用于模组库左侧分类按钮 |
| 启动 | 默认打开上次使用的游戏，当前视为 NTE |
| 明暗模式、自定义强调色 | 不支持独立模式或自定义强调色 |
| 组件 API | Builder API、受控样式覆盖 |
| 布局 | 可组合布局、可调整分栏及持久化。分栏在原 INI 中新增版本化字段，删除旧圆角与遮罩透明度配置，背景遮罩改由主题定义 |
| 页面组织 | Feature-based |
| 状态、事件、缓存 | 混合状态、分层通信。本次运行保留所有已访问页面，隐藏时暂停非必要工作 |
| 动画 | 统一抽象层、标准交互动画、自适应刷新率、按需渲染 |
| 启动按钮 | 用户确认保留前台城市剪影常驻滚动，失焦、界面隐藏或窗口不可见时暂停，恢复后续播 |
| 减少动画、弹簧动画 | 不支持 |
| Gallery | 独立 Crate、主题切换、属性调试、代码示例 |
| Gallery 排除项 | 多主题并排比较、内置性能调试 |
| 测试 | 单元、集成、组件交互、人工视觉检查 |
| 文档 | 中文设计系统文档及 AGENTS.md |
| 实施 | 一次性重构、架构与设计同步、独立分支、阶段验收、清理旧架构 |

## 02. Cargo Workspace 与模块划分

正式应用由 `modstudio-ui` 和 `modstudio-ui-kit` 组成；`modstudio-ui-gallery` 仅作为开发工具。保留现有业务 Crate 职责，不进行无关重构。

```text
ModStudio/
├── Cargo.toml
├── Cargo.lock
├── AGENTS.md
├── docs/ui/
│   ├── architecture.md
│   ├── design-tokens.md
│   ├── themes.md
│   ├── components.md
│   ├── layouts.md
│   ├── state-management.md
│   ├── motion.md
│   ├── testing.md
│   ├── migration.md
│   └── development-guidelines.md
└── crates/
    ├── modstudio-core/
    ├── modstudio-mods/
    ├── modstudio-community/
    ├── modstudio-workbench/
    ├── modstudio-render/
    ├── modstudio-ui/
    │   ├── Cargo.toml
    │   ├── AGENTS.md
    │   └── src/
    │       ├── lib.rs
    │       ├── app/
    │       │   ├── mod.rs
    │       │   ├── shell.rs
    │       │   ├── navigation.rs
    │       │   ├── state.rs
    │       │   └── intent.rs
    │       ├── features/
    │       │   ├── mod_library/
    │       │   ├── community/
    │       │   ├── settings/
    │       │   ├── logs/
    │       │   └── workbench/
    │       │       ├── panels/
    │       │       └── components/
    │       ├── shared/
    │       ├── overlays/
    │       └── integrations/
    │           ├── webview/
    │           ├── preview/
    │           └── background/
    ├── modstudio-ui-kit/
    │   ├── Cargo.toml
    │   ├── AGENTS.md
    │   └── src/
    │       ├── lib.rs
    │       ├── prelude.rs
    │       ├── tokens/
    │       │   ├── primitive/
    │       │   ├── semantic/
    │       │   └── component/
    │       ├── theme/
    │       │   ├── definition.rs
    │       │   ├── registry.rs
    │       │   ├── manager.rs
    │       │   ├── transition.rs
    │       │   └── presets/
    │       ├── components/
    │       │   ├── primitives/
    │       │   ├── composites/
    │       │   ├── navigation/
    │       │   └── feedback/
    │       ├── layouts/
    │       ├── motion/
    │       └── adapters/gpui_kit/
    └── modstudio-ui-gallery/
        ├── Cargo.toml
        └── src/
            ├── main.rs
            ├── app.rs
            ├── registry.rs
            ├── navigation.rs
            ├── inspector/
            └── stories/
                ├── foundation/
                ├── components/
                └── layouts/
```

目录树为目标建议，按需创建，不生成空模块。实际 workspace 路径以仓库为准。

```mermaid
graph TD
    UI[modstudio-ui] --> KIT[modstudio-ui-kit]
    G[modstudio-ui-gallery] --> KIT
    UI --> B[现有业务 Crate]
    KIT --> GPUI
    KIT --> GK[GPUI Kit]
    UI --> W[WebView 与渲染集成]
```

依赖规则：Kit 禁止依赖任何 ModStudio 业务 Crate；Gallery 禁止依赖正式 UI 或业务服务；正式应用禁止依赖 Gallery。业务组件留在 UI，通用组件留在 Kit。统一 workspace 依赖版本与构建缓存，避免额外 target 目录。

## 03. 组件实现策略

简单、高频、视觉敏感组件优先原生 GPUI；复杂输入、列表、富文本等优先评估 GPUI Kit 的成熟实现。所有公共组件使用 ModStudio 自有 API，业务层不得直接依赖第三方组件实现细节。GPUI 原生布局和事件机制仍可使用。

| 候选实现 | 组件 |
|---|---|
| 原生优先 | Button、IconButton、Badge、Checkbox、Switch、Radio、Card、Progress、Tabs、Tooltip、Dialog |
| 封装优先 | TextInput、TextArea、Select、Table、VirtualList、RichText |

以上划分是建议，需验证焦点、IME、键盘操作、虚拟化及主题能力后确定。Adapter 负责第三方主题映射和行为适配；不得建立第二套独立主题来源。无需以移除 GPUI Kit 为目标。

## 04. Design Token 设计规范

三层解析关系：Primitive → Semantic → Component → 实例显式覆盖。Primitive 定义基础色板、数值；Semantic 表达用途；Component 定义组件特有样式并默认继承 Semantic。只在确有差异时增加 Component Token。

| 类别 | 语义示例 |
|---|---|
| Color | surface、text_primary、border、accent、danger、success、warning、focus |
| Typography | body、caption、heading、mono、字重及行高 |
| Spacing / Sizing | gap、padding、control_height、icon_size |
| Radius / Border | control_radius、panel_radius、border_width |
| Shadow / Elevation / Opacity | overlay_shadow、disabled_opacity、层级语义 |
| Motion | duration、easing |

```rust
// 目标结构示意
pub struct ResolvedTheme {
    pub colors: SemanticColors,
    pub typography: TypographyTokens,
    pub spacing: SpacingTokens,
    pub motion: MotionTokens,
    pub components: ComponentTokens,
}
```

强类型 Rust 结构；主题注册或切换时解析并缓存，渲染阶段直接读取，不进行字符串查找。业务页面不得直接引用 Primitive 色板或硬编码标准视觉值；业务内容本身的颜色、资源尺寸等不属于此禁令。主题完整性、覆盖优先级及缺失值回退需要测试。具体色板、字号、间距和圆角在 Gallery 中设计确认，不沿用旧值作为强制标准。

## 05. 主题系统与主题切换

使用 Rust 代码定义独立游戏主题。每个主题可独立定义颜色、字体、间距、圆角、阴影、组件样式及动画。无单独明暗模式或自定义强调色；主题本身可以采用任意明暗外观。无需外部主题文件加载器。

- `ThemeDefinition`：主题定义；`ThemeRegistry`：注册与查询；`ThemeManager`：当前主题及切换；`ResolvedTheme`：已解析快照；`ThemeTransition`：过渡状态。
- 首期仅建立 NTE 主题，不另设 Default 主题。保留主题注册、实时切换和过渡能力。
- 启动时由业务 UI 恢复上次打开的游戏，当前将上次打开的游戏视为 NTE，直接应用 NTE 主题。游戏恢复与游戏内的“恢复上次分类”设置相互独立。
- 游戏 ID 到主题 ID 的映射由业务 UI 管理；Kit 不识别业务 GameId。Gallery 直接选择已注册主题。
- 切换时保留页面状态、焦点和滚动位置；不重建整棵 Entity 树。
- 可插值属性如颜色、透明度、支持的阴影使用共享进度；字体、布局尺寸等离散属性在明确边界切换，避免每帧重新布局。快速连续切换从当前可见状态开始，避免跳变。
- GPUI Kit Adapter 同步已解析主题；若第三方逐帧同步不可行，先验证替代方案并记录视觉差异，不擅自取消主题动画要求。

```rust
// 示意：业务映射与主题切换
let theme_id = game_theme_mapping.resolve(active_game);
theme_manager.switch_to(theme_id, cx);
```

主题切换与动态背景是不同职责。背景可共享过渡时间语义，游戏图片、角色资源与业务选择留在 UI。

### 分类专属配色

- **适用对象**　每个游戏主题可为任意分类定义专属配色，也可完全省略。NTE 角色配色属于 NTE 主题。业务 UI 管理分类与选择状态，通用组件接收解析后的样式，不依赖角色信息，也不根据有无配色判断分类类型。
- **作用范围**　专属配色仅用于模组库左侧分类按钮的边框、发光和点击波纹。切换分类不改变页面标题、模组卡片、其他导航、弹窗或全局强调色。
- **表现形式**　支持静态色、渐变色和动态循环色，由游戏主题选择。保留 NTE 现有角色的四色循环发光能力。没有专属配色的分类使用当前游戏主题的标准分类按钮样式。
- **帧调度**　静态色和渐变色本身不持续请求帧。动态循环色复用统一动画调度，仅在效果可见时更新。按钮离开可视区域、页面隐藏或效果结束后停止相应帧请求。

## 06. 通用组件库与组件 API

组件分层：L1 Foundation（Token、主题、动画）；L2 Primitive（按钮、输入等）；L3 Composite（SearchBar、FormField、FilterBar、EmptyState、Card）；L4 Feature（ModCard、GameCard、AssetPreview、ModDetails）。L1–L3 属于 Kit，L4 属于 UI；依赖只能向下。

```rust
Button::new("install-mod")
    .label("安装模组")
    .icon(Icon::Download)
    .variant(ButtonVariant::Primary)
    .size(ButtonSize::Medium)
    .disabled(false)
    .on_click(cx.listener(Self::install_mod))
```

公共 Builder 提供合理默认值，使用强类型 Variant、Size 和状态属性；内部可使用 Props 结构，但不建立第二套公共 API。无状态组件优先 IntoElement/RenderOnce；持续状态组件使用 Entity<T> + Render。稳定元素 ID 由调用者或组件作用域提供。

受控覆盖允许宽度、flex、外边距等布局属性及公开的语义 Variant/Size/State；不直接暴露任意背景、字体、圆角、阴影覆盖。特殊场景通过显式强类型 Token Override，优先引用主题语义值，并记录理由。

```rust
Button::new("special")
    .label("执行")
    .token_override(ButtonTokenOverride {
        background: Some(custom_color),
        ..Default::default()
    })
```

组件目录候选：primitives（button、icon_button、checkbox、radio、switch、input、select、badge、separator、progress）；composites（card、search_bar、form_field、filter_bar、empty_state）；navigation（tabs、breadcrumb、navigation_item）；feedback（dialog、toast、tooltip、spinner）。按迁移需求实现，不一次性制造未使用组件。

所有适用组件定义 Default、Hover、Pressed、Focus、Disabled、Loading、Selected、Error 状态；禁用状态不得触发操作；加载状态按语义防止重复提交。输入组件保留 IME、选择、剪贴板和键盘导航。组件不执行具体业务，使用回调向父层传递意图。新增公共组件必须有 Gallery Story、中文说明和适用测试。

## 07. 布局系统与页面组织

App Shell 属于业务 UI，负责标题栏、导航、内容区域、全局浮层及窗口协调；具体视觉结构在设计阶段确定。Kit 提供可组合布局，不强制所有页面使用同一模板，也不重写 GPUI Flex 引擎。

候选布局：HStack、VStack、Grid、Stack、Container、PageLayout、PageHeader、Toolbar、SplitPane、ScrollArea、Section、Spacer。仅封装确有复用价值的布局。

```rust
PageLayout::new("workbench")
    .toolbar(workbench_toolbar)
    .content(SplitPane::horizontal()
        .child(asset_browser)
        .child(model_viewport)
        .child(property_panel))
```

SplitPane 支持水平、垂直、嵌套分栏、拖拽、最小尺寸、尺寸持久化及恢复默认布局。不实现完整 Docking System。建议 Kit 只提供可序列化布局状态与变更回调，业务 UI 负责配置存储。使用稳定布局 ID、版本号和比例/尺寸；恢复时校验范围、窗口大小与版本，损坏配置回退默认值。拖拽期间实时更新，结束后或防抖保存，避免每帧写盘。

Feature-based：每个功能按需拥有 `mod.rs`、`view.rs`、`state.rs`、`actions.rs`、`components/`。工作台可再按资源、项目、Spine 等子功能拆分。跨功能共享代码放 shared，但不得成为无职责的杂物目录。

## 08. 状态管理与事件通信

混合式状态管理：共享状态集中、业务状态独立、局部状态就近持有。禁止根 App 持有全部页面字段，禁止多份可变业务数据成为竞争的数据源。

| 层级 | 职责 |
|---|---|
| Global | 主题、当前游戏、配置、共享服务句柄 |
| App Shell | 导航、窗口、全局浮层、页面缓存 |
| Feature Entity | 筛选、选择、搜索结果、工作台会话 |
| Component | 输入光标、展开状态、拖拽等 |
| Domain Service | 模组数据、安装卸载任务等业务真相 |

| 通信 | 机制 |
|---|---|
| 父子组件 | Callback / Listener |
| Feature 更新 | Entity Update / 方法 |
| 状态通知 | Observe |
| 跨 Entity | 强类型 GPUI Event |
| 全局导航与操作 | App Intent |
| 业务与异步 | Service API / Task / Executor |

```rust
pub enum AppIntent {
    Navigate(Route),
    SelectGame(GameId),
    OpenModDetails(ModId),
    ShowToast(ToastMessage),
}
```

不建立全局 Event Bus。异步任务区分 UI 生命周期与业务生命周期；页面销毁时取消不再需要的查询，忽略过期结果，安装任务等必须继续的操作由业务服务持有。订阅与任务句柄应有明确释放责任，避免循环引用和重复订阅。

已确认缓存策略。App Shell 常驻，所有已访问页面在本次运行内保留。WebView 独立管理，弹窗关闭后释放。缓存页面不可见时暂停非必要渲染、轮询与动画。切换游戏时按游戏作用域隔离或清理旧状态，避免显示错误游戏数据。验证隐藏页面的暂停与恢复，监控缓存占用。

## 09. 动画系统与渲染性能

建立 Motion Token → GPUI 动画抽象 → Fade/Slide/Scale/Color 等预设 → 组件与业务消费者。复用 GPUI 原生帧调度，不自建独立渲染循环。支持标准交互动画，不支持减少动画模式及弹簧物理动画。

| 场景 | 候选时长 |
|---|---:|
| Hover / Pressed | 100 ms |
| Checkbox / Tooltip | 150 ms |
| Switch / Dropdown / Sidebar / Page | 200 ms |
| Dialog / Toast | 250 ms |
| Theme | 500 ms |
| Background | 900 ms |

建议 MotionDuration 提供 Instant、Fast、Normal、Slow、Theme、Ambient 等语义，Easing 提供 Linear、EaseIn、EaseOut、EaseInOut、Standard、Emphasized。实际参数由主题定义；上表不是最终视觉参数。动画按真实时间计算，支持中断及重新定向，不依赖固定帧数；结束后停止自身帧请求。

渲染适配显示器刷新率、按需渲染，不固定 60 FPS。60/120/144 Hz 对应理论帧预算约 16.67/8.33/6.94 ms，仅作为测量参考，不承诺所有硬件达到该性能。局部 Entity 更新、虚拟列表、派生数据缓存、图片缓存、后台文件扫描与解析；避免每帧排序、解码、解析 Token。不可见模型预览和 WebView 按资源生命周期暂停或隐藏，保留必要业务任务。特别验证 WebView2 原生窗口层级、遮挡、焦点、弹窗及 DPI 缩放。

性能验收采用相同机器、数据集、窗口尺寸及构建配置对比重构前后，记录空闲帧请求、CPU、GPU、交互帧耗时及大列表滚动。用户授权按基线确定门槛。新旧版交替测五组，滚动和换色回调间隔各自的 P95 比值中位数不超过 1.10，静置时根视图主动请求为零。保留的前台剪影场景更新另计，详见[性能对比](ui/phase-05.md)。Gallery 不内置性能工具。

## 10. 组件展示与测试机制

独立 `modstudio-ui-gallery`，通过 `cargo run -p modstudio-ui-gallery` 启动。必须直接使用真实 Kit 组件，禁止模拟一套视觉实现。支持组件目录、主题实时切换、属性 Inspector、状态矩阵、Token 浏览、Rust 代码示例；建议增加事件日志、动画与布局预览。不实现多主题并排比较、内置性能调试工具。

每个 Story 描述组件用途、Variant、Size、状态、可编辑属性、事件和真实可用的 Builder 示例。属性调整后即时更新预览与代码示例；主题切换保留合理的调试状态。所有公开通用组件均应注册 Story。

标准测试体系：

| 类型 | 覆盖内容 |
|---|---|
| 单元 | Token 解析、覆盖优先级、主题注册、动画插值、分栏约束、状态转换 |
| 集成 | 主题切换、Adapter、事件通信、配置恢复、缓存生命周期 |
| 组件交互 | 点击、禁用、加载、输入、IME、焦点、键盘、拖拽 |
| 人工视觉 | Gallery 中逐主题检查状态、布局、字体、溢出及动画 |
| 人工业务回归 | 模组安装卸载、社区、工作台、预览、WebView、背景 |

不要求自动截图回归或自动化端到端测试。GPUI 交互测试能力及 Windows GPU/CI 环境需先验证；无法自动覆盖的项目记录原因及人工步骤，不得虚报通过。

### 中文文档与 AI 规范

根 AGENTS.md 记录全局规则，Kit/UI 下的 AGENTS.md 记录局部规则；设计系统文档使用简体中文，API 和文件名使用英文。文档必须与实际代码同步。

建议写入 AGENTS.md 的强制规则：

1. 开发前阅读相关架构文档、现有组件 API 与 Gallery Story，优先复用。
2. 不在业务页面复制通用组件或硬编码标准视觉样式；使用 Semantic/Component Token。
3. 不绕过 Builder API、主题管理器与第三方 Adapter。
4. 不向 Kit 引入业务依赖，不将业务状态放进通用组件。
5. 新增组件同步更新 Story、中文文档和测试；示例必须与实际 API 一致。
6. 不因 UI 重构删除已有业务能力；业务接口变更必须说明必要性。
7. 不擅自扩大范围或引入新依赖；遇到未确认视觉决策或技术阻塞时记录并请求确认。
8. 每阶段报告变更、测试命令、实际结果、风险与未完成项，不声称未执行的检查已通过。

## 11. 迁移计划与验收标准

### 11.1 实施策略

已确认一次性重构（Big Bang），在独立 Git 分支集中替换旧 UI；架构与视觉设计同步。允许分阶段提交与验证，不要求中间阶段旧应用完整可用，也不建立长期新旧 UI 兼容架构。主分支保留现有可用版本，最终通过全部验收后统一合并。必要的短期迁移辅助代码必须在最终阶段删除。分支名称为 `refactor/ui-architecture`，创建前检查工作区及用户未提交修改，不覆盖用户工作。

### 11.2 分阶段任务与门禁

| 阶段 | 任务 | 阶段验收 |
|---|---|---|
| 00 基线与验证 | 审计现有页面、业务功能、依赖、样式与状态；记录性能；验证 GPUI/Kit API、交互测试及 WebView | 功能清单、基线、技术验证记录、风险清单 |
| 01 基础设施 | 建立 Kit、Gallery workspace 成员；三层 Token、主题注册/解析/切换、Adapter、基础 Motion；同步设计 NTE 主题 | Kit 编译；Token/主题测试；Gallery 主题原型可运行 |
| 02 组件与 Gallery | 高频组件、Builder、受控覆盖、属性 Inspector、代码示例、状态矩阵 | 组件测试；逐主题人工检查；公共 API 文档 |
| 03 布局与应用框架 | App Shell、导航、浮层、可组合布局、SplitPane、持久化；建立 Feature Entity、Intent、缓存机制 | 布局与状态测试；窗口、拖拽、配置恢复检查 |
| 04 页面重建 | 设置、模组管理、社区、日志、工作台等按功能重建；同步视觉设计 | 每个 Feature 功能清单与交互验收；不要求旧 UI 并行运行 |
| 05 集成与动画 | 接入 WebView2、模型预览、Spine、资源浏览、动态背景；完成统一动画与性能优化 | Windows 实机验证、业务回归、性能对比 |
| 06 清理与发布门禁 | 删除旧 views、重复样式、旧状态及临时兼容层；补齐文档、测试与 Gallery | 完整 workspace 检查、最终验收清单、合并评审 |

阶段依赖顺序为建议；设置页面可作为首个设计系统验证对象，随后 App Shell/Sidebar、Dialog/Toast、Mod Library、Community、Logs、Workbench、WebView/Preview、Background。App Shell 和状态基础设施先于完整页面重建；动画基础在阶段 01 建立，不推迟到最终优化。每阶段记录通过的适用检查；若 workspace 暂不可构建，明确记录并运行可独立验证的目标，最终不得带着未解决的构建失败合并。

### 11.3 旧代码迁移映射

| 现有代码 | 目标处理 |
|---|---|
| lib.rs / ModStudioApp | 拆分 App Shell、Feature Entity、服务与集成 |
| theme.rs | 迁入 Token、Theme Manager、Adapter；分类专属配色归对应游戏主题，游戏选择与主题映射留 UI |
| motion.rs | 提取通用插值、缓动与预设到 Kit |
| views/settings.rs | settings Feature；复用表单与输入组件 |
| views/mod_library.rs | mod_library Feature；保留派生缓存并验证虚拟化 |
| views/community.rs | community Feature；管理异步查询与取消 |
| views/sidebar.rs | App Shell 导航与通用 NavigationItem |
| views/modals.rs | overlays 与通用 Dialog |
| views/workbench*.rs | workbench 子功能与分栏面板 |
| views/logs.rs、rich_text.rs | 日志 Feature 与适当的通用富文本封装 |
| mod_actions.rs | 按 Feature/业务服务职责拆分 |
| hosted_webview.rs | 保留有效实现，迁至 integrations/webview |
| background.rs | 保留动态背景能力，接入统一 Motion |
| graphics.rs、assets.rs | 按通用资源与业务资源划分 |

复用有效业务与原生集成实现，不以删除代码行数衡量成功。迁移配置时保留业务数据；分栏配置采用版本化与安全回退。除已确认移除的旧圆角与遮罩透明度字段外，沿用原设置和窗口状态，保留未知配置。

### 11.4 检查命令

```bash
git switch -c refactor/ui-architecture
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p modstudio-ui-kit
cargo run -p modstudio-ui-gallery
```

各阶段的具体命令与结果见[开发入口](ui/architecture.md)。平台相关目标需在满足 Windows、GPU、WebView2 及项目依赖的环境中验证；若已有历史 lint 问题，记录基线与处理方案，不静默降低标准。共享 workspace target 与锁文件，不为 Gallery 单独复制依赖构建缓存。

### 11.5 最终验收清单

下列勾选仅表示[阶段 06 记录](ui/phase-06.md)所列范围已验证。实机环境、未操作的外部业务和缺少第二个游戏的限制单独保留。页面实际迁移顺序为日志、设置、模组库与操作、社区与下载、工作台。

**架构**

- [x] Kit 无业务依赖，Gallery 与正式 UI 相互独立，无循环依赖。
- [x] Feature-based 目录、混合状态及分层通信落地，根状态不再集中持有所有页面字段。
- [x] 无长期兼容层、重复旧组件及失效旧主题入口。

**设计系统**

- [x] 三层 Token、强类型解析与缓存、受控覆盖优先级正确。
- [x] 启动时打开上次使用的游戏并应用对应主题，当前直接进入 NTE。
- [x] 游戏独立主题实时切换及过渡正常，GPUI Kit 与自建组件视觉一致。
- [x] 用角色与非角色分类验证三种配色及无专属配色时的标准样式。切换分类仅改变左侧对应按钮的专属配色，隐藏后停止相关动画帧请求。
- [x] Builder API 统一，标准视觉值由 Kit 提供，键盘、焦点、禁用与加载行为正确。
- [x] 可组合布局与分栏拖拽、最小尺寸、持久化及默认恢复正常。

**功能**

- [x] 对照阶段 00 功能清单，已核对的路径未发现非预期业务缺失。
- [x] 模组安装、卸载、管理与筛选正常，社区搜索与加载正常。
- [x] 工作台项目、UE 资源浏览、模型预览、Spine、日志正常。
- [x] WebView2 显示、焦点、遮挡、弹窗、网页缩放及合成动态背景验证通过。
- [ ] 物理显示器之间移动时复核 DPI 与原生窗口位置。
- [x] 切换页面保留应有状态，必要业务任务继续，旧请求结果不覆盖新选择。
- [ ] 具备第二个正式游戏后复核游戏间的数据与任务隔离。

**性能**

- [x] 空闲时无 Kit 引起的持续无效帧请求，隐藏页面暂停非必要渲染。
- [x] 大列表适当虚拟化，耗时任务不阻塞 UI，主题与交互动画无明显卡顿。
- [x] 同条件基线对比无未经批准的显著性能退化，记录测量数据。

**工具与质量**

- [x] Gallery 独立启动，真实组件完整展示，支持主题切换、属性调试与代码示例。
- [x] 单元、集成和组件交互测试通过，视觉与业务回归记录已区分实测和未测范围。
- [x] 中文文档、AGENTS.md、实际 API 与 Story 同步。
- [x] 最终 workspace 编译、格式、lint、测试检查通过。
- [ ] 所有合并阻塞已关闭或经用户明确批准。

### 11.6 验证事项与决策边界

| 项目 | 处理方式 |
|---|---|
| GPUI/GPUI Kit 具体 API 与版本兼容 | 阶段 00 最小验证，调整实现而非擅自修改已确认目标 |
| 主题逐帧同步、原生帧调度、高刷新率 | 实机测量与验证 |
| WebView2 airspace、GPU、DPI、隐藏生命周期 | Windows 实机回归 |
| GPUI 组件交互测试设施 | 验证支持范围，记录人工补充项 |
| 最终视觉色板、字体、圆角、布局及动画数值 | 按用户确定的现有 NTE 方向开发，实际参数与示例见[主题文档](ui/themes.md) |
| 缓存与旧配置兼容 | 按第 01 节确认的策略实施，阶段 03 验证恢复与隐藏行为 |
| 性能量化门槛、具体迁移顺序 | 已授权自行评估，见[阶段 04](ui/phase-04.md)和[阶段 05](ui/phase-05.md) |

### 11.7 Codex 执行入口

以本文已确认决策为约束，先读取当前仓库、AGENTS.md、Cargo 配置及相关源码，完成阶段 00 审计和最小技术验证，再提交阶段任务清单。不得将本文示意 API 当作现有接口，不得直接执行未经核实的第三方调用。按阶段实施并提交可审查变更，报告真实检查结果；遇到架构冲突、业务能力变化或未确认视觉设计时先说明并请求确认。最终仅在验收完成后统一替换旧架构并提出合并建议，不自动推送或合并未经授权的分支。

---

本文记录目标和决策，当前实现与验收范围以分阶段记录为准。
