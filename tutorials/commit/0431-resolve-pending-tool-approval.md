# 0431 - Resolve Pending Tool Approval

## 背景

上一提交已经能把 allowlisted 但未自动批准的工具调用停在 `WaitingForApproval`，并能从 session 事件流恢复 `PendingToolApproval`。

这一提交补完 Phase 7 的主行为：显式批准或拒绝 pending tool call。

## API

runtime 新增两个入口：

- `approve_pending_tool_call(session_id, call_id, profile)`
- `deny_pending_tool_call(session_id, call_id, reason, profile)`

两个 API 都要求传入 `call_id`。虽然当前每个 session 只恢复一个 pending approval，但显式 `call_id` 可以防止旧 UI 按钮或过期外部控制消息误操作新的 pending call。

## Approve 路径

批准时 runtime 会：

- 从完整 session 事件流恢复 pending call
- 校验传入的 `call_id`
- 追加 `ToolCallApproved`
- 继续执行同一个 `ToolCall`
- 写入 `ToolCallStarted`、stdout chunk、`ToolCallCompleted` / `ToolCallFailed`
- 成功时继续写入 `MessageMerged`
- 写入 worker `TurnCompleted`
- finalize session

测试会确认没有产生第二个 `ToolCallRequested`，也就是说 approve 不是重新发起一次任务，而是继续同一个 pending call。

## Deny 路径

拒绝时 runtime 会：

- 校验 pending `call_id`
- 追加 `ToolCallDenied`
- 构造现有的 `PermissionDeniedObservation`
- 复用 planner 的 permission-denied replan 分支
- 写入 `CoordinatorObservationRecorded` 和 `CoordinatorPlanned`

这一点很重要：denial 不是 tool execution failure，也不是重新开始任务，而是进入已有 control-plane replan 语义。

## 边界

本提交仍然不增加 CLI 命令。原因是 Phase 7 当前先固定 runtime/session 行为，CLI 或远程控制入口应该只作为后续配套层消费这些 API。

本提交也没有扩 trace query/group-by。pending approval 是 runtime 控制边界，不是新的分析面笛卡尔积。

## 验证

```bash
cargo test -p xagents-runtime --lib pending_tool_call
cargo test -p xagents-runtime --lib denial_resume_replans_from_pending_boundary
cargo test -p xagents-session --lib resume_context_drops
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo test
cargo fmt --check
```
