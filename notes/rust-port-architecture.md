# Rust Port Architecture

## 最小闭环

Rust Phase 1 固定只实现 `xagents` 的这一条链路：

1. CLI 接收用户任务
2. 创建 `SessionId`、`TaskId`
3. `Coordinator` 决定是否调用 `Worker`
4. `Worker` 发起 `ToolCall`
5. `PermissionGate` 决定 allow / deny
6. `ToolExecutor` 执行工具
7. `Coordinator` 归并结果
8. `SessionStore` 持久化 event log 和 snapshot
9. CLI 输出最终结果
10. `resume` 可回放历史事件并恢复快照

## Crate 边界

### `core`

定义所有跨 crate 稳定类型：

- IDs
- events
- states
- messages
- tool call/result
- budgets
- agent profiles

### `runtime`

定义：

- `AgentRuntime`
- `PermissionGate`
- `SessionHandle`
- 显式状态机驱动

### `tools`

定义：

- `ToolExecutor`
- shell / filesystem / search / web(stub)

### `session`

定义：

- `SessionStore`
- `FileSessionStore`
- `JSONL + snapshot`

### `brains`

只定义接口：

- `ModelProvider`
- `KnowledgeProvider`
- `ActionProvider`

### `protocol`

导出 schema：

- `ExecutionEvent`
- `ToolCall`
- `ToolResult`
- `SessionSnapshot`

### `cli`

实现：

- `run`
- `resume`
- `--trace`
- `--state-dir`

## 关键不变量

- 所有状态变化都通过 `ExecutionEvent` 落盘
- 所有工具执行都经过 `PermissionGate`
- worker spawn depth 不超过 `ExecutionBudget.max_spawn_depth`
- session 恢复只能依赖 `events/*.jsonl` 和 `snapshots/*/*.json`
- domain agent 只通过 `AgentProfile` 装配，不污染 runtime

## Phase 1 不做的事情

- 真正的 compact / summarize 算法
- 真实多外脑
- 网络 daemon / RPC
- 完整 Claude Code 命令体验
- 复杂 TUI

## Phase 1 完成标准

- `cargo test` 通过
- CLI 能跑一条最小任务链路
- session 文件可恢复
- 事件 schema 可导出
- 具备 coding profile 和空白 domain profile
