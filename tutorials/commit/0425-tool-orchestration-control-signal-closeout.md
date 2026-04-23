# 0425 - Tool Orchestration 控制信号收口

## 背景

Phase 3 的问题不是“工具调用有没有事件”，而是“工具调用完成后，runtime 和 planner 还需不需要一个新的 typed 控制信号”。

这次收口后的结论是：不需要新增字段。现有的生命周期事件链已经足够表达工具执行过程，`PlannerObservation::ExternalResult` 和 `PlannerObservation::ToolFailure` 也已经把 runtime/planner 真正要消费的信息传递出去了。

## 主要目标

- 证明工具成功时，生命周期事件链已经完整。
- 证明工具失败时，typed failure 观察已经能驱动重规划。
- 固化 Phase 3 的决策收口与回归保护。
- 保持 Phase 3 结论：不为控制信号再扩 schema。
- 把这条结论写回主线计划，避免后续重复讨论。

## 改动概览

- 在 `crates/runtime/src/lib.rs` 收紧 `tool_success_can_trigger_replanning_follow_up_turn`。
  - 生命周期断言绑定到真实 follow-up tool call。
  - 还会检查 `CoordinatorObservationRecorded` 中的 `PlannerObservation::ExternalResult`，并确认 `tool_name` 和 `result_summary` 都是 typed 内容。
- 在 `crates/runtime/src/lib.rs` 收紧 `tool_failure_can_trigger_replanning_when_critic_is_disabled`。
  - 仍然检查 `ToolCallFailed` 的 `ToolErrorKind::ExecutionFailed`。
  - 还会检查 `CoordinatorObservationRecorded` 中的 `PlannerObservation::ToolFailure`，并确认 `failure_kind`、`tool_name`、`error_kind` 和 `error_message`。
- 在 `crates/session/src/lib.rs` 通过 `SessionRecord -> planning_trace -> nodes()` 验证 `trace_event_description_includes_typed_tool_lifecycle_fields`。
  - 这个测试验证 trace 节点里会展示 `ToolCallCompleted` / `ToolCallFailed` 的 typed 字段。
- 在 `notes/claude-code-best-mainline-plan.md` 把 Phase 3 checklist 全部标记完成。

## 关键知识

这次的关键不是“再造一个控制信号”，而是确认现有信号已经是正确的边界：

- 生命周期事件负责记录工具执行过程本身。
- `PlannerObservation::ExternalResult` 负责把工具成功结果送回 planner。
- `PlannerObservation::ToolFailure` 负责把工具失败原因送回 planner。

所以 Phase 3 的正确动作不是扩展 schema，而是用测试证明这些 typed 入口已经足够支撑行为。

## 补充知识

`describe_trace_event` 的测试不是纯展示测试。它实际上在保护 trace/query 层对 typed 事件的可读性，避免后续把生命周期信息退化成只剩字符串拼接。

同样地，runtime 里的事件链测试也不是只看最后是不是重新规划，而是确认每个关键事件都确实落进了事件流。这样以后如果有人想把工具执行重新收缩成“一个成功/失败结果”，测试会直接报警。

## 验证

```bash
cargo test -p xagents-runtime --lib tool_success_can_trigger_replanning_follow_up_turn
cargo test -p xagents-runtime --lib tool_failure_can_trigger_replanning_when_critic_is_disabled
cargo test -p xagents-session --lib trace_event_description_includes_typed_tool_lifecycle_fields
cargo fmt --check
```

## 未覆盖项

- 没有新增新的 typed 控制信号字段。
- 没有扩展 `protocol/schema` 的 group-by 或查询维度。
- 没有修改 `.gitignore`，也没有碰其他人的未提交改动。
