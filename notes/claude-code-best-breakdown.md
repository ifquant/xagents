# claude-code-best 拆解

## 目标

这份拆解只服务于 `xagents` 的 Rust Phase 1。重点是抽取值得复刻的 runtime 行为链路，而不是复刻 `claude-code-best` 的整个 CLI 表层。

## 值得复刻的部分

### Query Loop

- `src/query.ts` 是最关键的执行主链
- 核心价值不在 UI，而在 query turn 的循环组织方式
- 值得复刻的是“一个回合里消息、工具、compact、持久化如何串起来”

Rust 版对应：

- `runtime` crate 的显式状态机
- `ExecutionEvent` 驱动的回合推进
- `SessionStore` 负责持久化，而不是把 session 逻辑散在执行流里

### Tool Orchestration

- `runTools`、`StreamingToolExecutor`、tool summary 相关代码体现了工具调度是主链的一部分，不是旁支
- 工具调用过程中存在请求、运行、流式反馈、总结等分层

Rust 版对应：

- `tools` crate 暴露统一 `ToolExecutor`
- `runtime` 不直接做工具细节，只消费结构化 `ToolResult`
- 事件层必须能表达 `requested / approved / started / chunk / completed / failed / cancelled`

### Session / Resume

- `sessionStorage`、resume 路径、remote adapter 说明 session 是头等实体
- `toolUseContext.agentId`、query source、resume 逻辑说明 agent 链路和 session 是强相关的

Rust 版对应：

- `session` crate 固定为 `JSONL event log + snapshot`
- `SessionId` 与 `AgentId` 一开始就是稳定类型
- resume 不是 CLI 附加功能，而是 runtime 基本能力

### Compaction Boundary

- `microcompact`、`autocompact`、`buildPostCompactMessages` 体现 compact 是行为链路的一部分
- Rust Phase 1 不实现真正的 compact 算法，但必须预留 hook 和事件边界

Rust 版对应：

- `session` crate 保存 compact hook 位
- `runtime` 保留 compact 触发点与事件位，但不实现真实 summarization

## 不优先复刻的部分

- 完整 TUI / REPL 体验
- 远程会话桥接表层
- 大量 provider 细节
- 终端展示层和复杂交互组件

## 适合 Rust 化的抽象

- `SessionId` / `AgentId` / `TaskId`
- `ExecutionState`
- `ExecutionEvent`
- `ToolCall` / `ToolResult`
- `PermissionPolicy`
- `AgentProfile`
- snapshot / replay

这些适合做成强类型、可序列化、可回放的底层协议。

## 对 `xagents` 的结论

`claude-code-best` 对 `xagents` 的价值主要是：

- 教会我们如何组织 agent turn 主循环
- 教会我们工具调用应该进入事件流，而不是散落成工具函数
- 教会我们 session / resume / compaction 是 runtime 核心，不是后补功能

因此 Rust Phase 1 应优先实现：

- `user input -> coordinator -> worker -> tool -> merge -> session persist`

而不是先追命令兼容或 TUI 外观。
