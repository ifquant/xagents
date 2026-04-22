# 背景

前面几片已经把 `planner_context_packet`、`session_compaction`、`session_snapshot`、`tool_call`、`tool_result` 补成了字段级 schema 契约测试。

但 schema bundle 里还有一个更大的协议对象没有收口：`ExecutionEvent`。它不是普通 struct，而是一个承载大量运行时事件的枚举；如果只检查它“存在”，其实拦不住某个关键事件分支内部字段悄悄漂掉。

# 主要目标

补一条窄测试，锁住 `ExecutionEvent` schema 里几组最关键的事件级字段，尤其覆盖：

- planner observation 事件
- stop-aware task queue 事件
- tool completion 事件

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0329-cover-execution-event-schema-key-fields.md`

新增测试 `execution_event_schema_exposes_planning_and_tool_fields()`，按 `ExecutionEvent` 导出 schema 的真实结构做断言。

因为它是枚举，顶层 schema 用的是 `oneOf`，所以测试会先在各个 variant schema 里定位具体分支，再检查分支内部 `properties`。

这次锁住的字段分三组：

- `CoordinatorObservationRecorded`
  - `observation`
  - `control_plane_budget`
  - `non_consuming_resumed`
- `TaskQueueRecorded`
  - `queue_update_action`
  - `resume_confirmation_source`
  - `resume_stop_reason`
- `ToolCallCompleted`
  - `call_id`
  - `result`

# 关键知识

`ExecutionEvent` 这类枚举协议对象，测试方法和普通 struct 不一样。

普通 struct 往往直接在顶层 `properties` 里找字段；枚举则通常会导出成：

- 顶层 `oneOf`
- 每个分支是一个 variant object
- variant object 里再包一层该分支自己的 `properties`

如果测试还按 struct 的思路直接查顶层 `properties`，就会测偏。

# 补充知识

这次挑的不是所有事件，而是三类“最容易影响行为判断和回放消费”的事件：

- `CoordinatorObservationRecorded` 决定 planner 观察输入是否还完整
- `TaskQueueRecorded` 决定 stop-aware resumed routing 的 typed metadata 是否还能被外部消费
- `ToolCallCompleted` 决定工具执行完成结果能否被稳定回放和分析

这种字段级 hardening 的重点不是覆盖数量，而是优先锁住真正带协议语义的面。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
```

# 未覆盖项

这次没有继续把 `ExecutionEvent` 的所有 variant 全部补齐，只先锁住 planning、stop-aware queue、tool completion 这三类高价值事件。
