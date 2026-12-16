# UI 开发入口

正式 UI 负责游戏、导航、业务状态、持久化与原生宿主。通用设计系统位于 `crates/modstudio-ui-kit`。开发工具 `crates/modstudio-ui-gallery` 通过 `cargo run -p modstudio-ui-gallery` 启动，只加载 Kit 与 GPUI，不连接业务服务。

- [主题与令牌](themes.md)介绍注册、缓存、切换和动效。
- [组件与示例](components.md)说明 Builder、受控状态及验证方法。
- [阶段 00](phase-00-audit.md)记录原有功能、性能及风险。[阶段 01](phase-01.md)记录主题基础设施验收。[阶段 02](phase-02.md)记录组件迁移、交互测试和视觉检查。
- [阶段 03](phase-03.md)记录主窗口、导航、分栏和配置验收。[状态管理](state-management.md)介绍页面与会话的职责和生命周期。
- [阶段 04](phase-04.md)记录日志、设置、模组库、社区和工作台的页面验收与实机业务回归。
- [阶段 05](phase-05.md)记录原生窗口、背景、滚动与主题切换的实测和性能门槛。
- [阶段 06](phase-06.md)按[重构计划](../ModStudio%20UI%20重构计划.md)逐项核对结果。改动路径和用途见[交付清单](交付清单.md)。

Kit 不引用正式 UI、业务包或游戏标识类型。Gallery 与正式 UI 是两个独立的消费者。通用控件通过回调向宿主表达操作意图。业务层持有真实数据、资源路径和持久化任务。
