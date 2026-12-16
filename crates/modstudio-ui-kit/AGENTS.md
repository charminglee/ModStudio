# 通用组件库

- 先查阅 `docs/ui/architecture.md`、主题文档和对应 Gallery 示例。依赖限于通用 UI 能力，游戏选择、配置、业务服务和资源路径归正式 UI。
- 公共控件用 Builder、稳定标识与强类型状态。优先读已解析的语义和组件令牌。新增组件同步补充 Gallery 示例、中文说明与交互测试。
- 通过适配器同步第三方主题。装饰动画按真实时间采样，结束或不可见时停止请求帧。
- 运行 `cargo test -p modstudio-ui-kit --locked` 并检查 Gallery。
