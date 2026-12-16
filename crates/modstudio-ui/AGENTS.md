# 正式界面

- 开发前查看 `docs/ui/architecture.md`、对应功能的阶段 00 清单、Kit API 和 Gallery 示例。
- 游戏选择与主题映射归正式 UI。分类配色只影响模组库左侧分类按钮的边框、发光和波纹。
- 通用控件与标准视觉值优先复用 Kit，原生资源和业务状态留在所属功能。保持配置、任务和用户数据，迁移前后核对功能清单。
- 运行 `cargo test -p modstudio-ui --locked`。测试禁止启动背景服务。
