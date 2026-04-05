# 0005 让 AgentProfile 支持外部加载

## 背景

在前一阶段里，`xagents` 已经有了最小 runtime、CLI、tool execution、session persistence 和 schema 导出。但 `AgentProfile` 仍然只存在于代码构造函数里，这会让“平台 runtime”和“领域 agent 装配”继续绑死在一起。

如果希望后续支持不同 agent 组合，就需要尽早把 profile 变成仓库内可加载的外部配置，而不是每次都修改 Rust 代码。

## 主要目标

这次改动的目标是：

- 让 `AgentProfile` 可以从外部 JSON 文件加载
- 在仓库根新增 `profiles/` 目录
- 提供 `coding-default` 和 `domain-blank` 两个示例 profile
- 让 CLI 的 `run` 支持通过 `--profile` 选择 profile

## 改动概览

这次完成的内容包括：

- 在 `core` 中为 `AgentProfile` 新增：
  - `file_name`
  - `path_in`
  - `load_from_path`
- 在仓库根新增：
  - `profiles/coding-default.json`
  - `profiles/domain-blank.json`
- 在 CLI 中新增：
  - `--profiles-dir`
  - `run --profile <name>`
- 更新 README，补充 profile 装配说明和示例命令

## 关键知识

这里最重要的设计点，是先把 profile 作为“外部装配模型”落下来，而不是一上来做复杂的动态插件系统。这样做有几个好处：

- runtime 保持稳定
- 领域 agent 的差异先集中到 profile 文件
- tools / brains / budget / timeout 的边界更清楚
- 后面做 sub-agent policy 时，不需要先重构 CLI 和 runtime 接口

## 补充知识

1. 把配置路径规则放到 `AgentProfile` 自己身上，例如 `file_name` 和 `path_in`，能避免 CLI、测试和后续 daemon 各自复制一套 profile 文件命名规则。

2. 这种阶段里，先使用 JSON 而不是更复杂的格式有个现实好处：当前已经有 `serde`，落地最快，调试也最直接。等 profile 结构真正稳定后，再考虑更复杂的配置组织方式会更划算。

## 验证

这次通过以下方式验证：

- `cargo test`
  - 核心测试继续通过
  - 新增 `AgentProfile::load_from_path` 相关测试
- `cargo run -p xagents-cli -- --help`
  - 确认 CLI 公开了 profile 相关参数
- README 内容与仓库中的 `profiles/` 目录一致

## 未覆盖项

这次没有做：

- profile 继承或覆盖机制
- 多目录 profile 搜索策略
- profile 热更新
- 真实 brain provider 装配
- sub-agent policy 扩展
