# 0002 Rust Phase 1 Runtime 骨架落地

## 背景

`xagents` 的第一阶段目标，不是先复刻完整的 `Claude Code` CLI 外观，而是先把 Rust 版 multi-agent runtime 的最小闭环落下来。为此，这次工作同时做了两类事情：

- 把参考研究结论固化成文档，避免边写边改方向
- 把 `core/runtime/tools/session/brains/protocol/cli` 七个 crate 的最小实现搭起来

这样后续继续扩 Phase 2 之前，至少已经有一个能编译、能测试、能跑通工具调用与 session 落盘的底座。

## 主要目标

这次改动的主要目标是：

- 在 `xagents/` 内建立 Rust workspace
- 用最小实现跑通 `user input -> coordinator -> worker -> tool -> merge -> session persist`
- 把第一阶段的公共接口和类型边界固定下来
- 提供 `cargo test` 可验证的基线

## 改动概览

这次新增了以下几部分：

- 根 workspace：`Cargo.toml`、`.gitignore`
- 研究文档：
  - `notes/claude-code-best-breakdown.md`
  - `notes/openclaw-breakdown.md`
  - `notes/rust-port-architecture.md`
- Rust crates：
  - `crates/core`
  - `crates/runtime`
  - `crates/tools`
  - `crates/session`
  - `crates/brains`
  - `crates/protocol`
  - `crates/cli`

具体完成的能力包括：

- `core` 中定义了 IDs、agent 角色、tool call/result、permission policy、budget、profile、execution event、snapshot
- `runtime` 中实现了最小状态机、permission gate、coordinator/worker 链路和 session 持久化调用
- `tools` 中实现了 `shell`、`filesystem`、`search` 和一个 `web` stub
- `session` 中实现了 `events/<session-id>.jsonl` 与 `snapshots/<session-id>/<seq>.json`
- `brains` 中只定义了三层 provider trait 和 placeholder provider
- `protocol` 中导出了 event/tool/snapshot schema
- `cli` 中提供了 `run`、`resume`、`schema` 三个最小入口

## 关键知识

这次实现里最重要的设计点，是把“事件流”当成运行时的主轴，而不是把逻辑散在 CLI 和工具调用之间。

这里的关键不变量有几个：

- 所有状态变化都应该能映射到 `ExecutionEvent`
- 所有工具执行都必须经过 `PermissionGate`
- 所有 session 恢复都只依赖 event log 和 snapshot
- domain agent 不应该直接改 runtime，而应通过 `AgentProfile` 装配

这会让 Phase 2 以后增加子 agent、compact、brain adapters 时，不需要推翻底层结构。

另一个关键点是参考源的分工：

- `claude-code-best` 提供 query loop、tool orchestration、session/resume 的主链启发
- `openclaw` 提供协议、身份边界、权限与扩展分层的工程启发
- `claw-code` 不参与架构主决策

## 补充知识

1. Rust 里如果你想让运行时后续支持 replay 和恢复，最稳的做法通常不是“把状态对象直接序列化一坨”，而是先定义稳定事件，再让 snapshot 只是事件流的加速缓存。这样调试、测试和兼容性都会更清楚。

2. 做多 agent runtime 时，`AgentProfile` 这种“装配模型”要尽早出现。它能把工具白名单、brain 绑定、budget、timeout、结果约束放在一个稳定对象里，避免后面把领域逻辑写死到 coordinator 或 worker 中。

## 验证

这次主要通过以下方式验证：

- `cargo test`
  - 结果全部通过
- 单元和集成测试覆盖了：
  - `ExecutionState` 状态迁移
  - `ExecutionEvent` 序列化 / 反序列化
  - session append / snapshot / resume
  - permission deny
  - budget exhausted
  - spawn depth limit
  - timeout
  - 完整 shell 工具链路

## 未覆盖项

这次还没有做这些事情：

- 没有实现真正的 compact / summarize
- 没有实现真实 brain adapter
- 没有做 daemon / RPC / GUI
- 没有追求 Claude Code 风格命令兼容或 TUI 兼容
- 没有创建 git commit；这里只补上本轮工作应有的教程文件
