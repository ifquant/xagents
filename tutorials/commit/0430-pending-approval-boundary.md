# 0430 - Pending Approval Boundary

## 背景

`claude-code-best` 的工具审批不是把“需要人确认”当成一次普通失败。工具执行会先停在 permission decision，用户批准后才继续调用工具；拒绝则进入拒绝结果或恢复路径。

`xagents` 之前虽然有 `ExecutionState::WaitingForApproval`，但 runtime 里并没有真实停住：`ToolCallRequested` 后会马上 `Allow` 或 `Deny`，`auto_allow=false` 也会直接变成 deny。

这次先补 Phase 7 的第一片：pending approval boundary。

## 改动

新增 `PendingToolApproval`，记录：

- `trace_id`
- `task_step_id`
- `ToolCall`

`ApprovalDecision` 新增 `Pending { reason }`。`StaticPermissionGate` 现在区分三种情况：

- tool 在 `tool_allowlist` 和 permission `allowlist`，且 `auto_allow=true`：`Allow`
- tool 在两个 allowlist 内，但 `auto_allow=false`：`Pending`
- tool 不在 allowlist / profile 配置不允许：`Deny`

runtime 遇到 `Pending` 时会：

- 保留已经写入的 `ToolCallRequested`
- 写入 state 为 `WaitingForApproval` 的 snapshot
- 在 snapshot 中保存 `pending_approval`
- 返回 `SessionHandle.state=WaitingForApproval`
- 不写 `ToolCallApproved`、`ToolCallStarted`、worker `TurnCompleted` 或 `SessionCompleted`

## Resume 语义

pending approval 不能只靠 snapshot state 判断。因为 compact 之后 active window 可能不包含最早的 request，snapshot 也可能是旧版本。

因此 session resume 会从完整事件流恢复 pending：

- 看到 `ToolCallRequested` 就记为 pending
- 看到同一个 `call_id` 的 `ToolCallApproved` / `ToolCallDenied` / `ToolCallStarted` / `ToolCallCompleted` / `ToolCallFailed` 就清掉
- 即使 compaction active window 已经跳过 request，`ResumedContext.pending_tool_approval` 仍能恢复

这和 `claude-code-best` 从 transcript 里找“未匹配 tool_use/tool_result”的思路一致。

## 暂不包含

本提交还没有实现 approve / deny API。

原因是 approval 后继续执行同一个 tool call 需要复用 worker tool execution、merge、follow-up、active queue 和 replan 逻辑。直接在这轮复制一大段 worker loop 风险太高。下一片应该先抽出可复用的 pending tool resolution 路径，再接：

- approve pending tool call
- deny pending tool call 后进入现有 `PermissionDeniedObservation` replan path

## 验证

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib pending_tool_approval
cargo test -p xagents-runtime --lib static_permission_gate
cargo test -p xagents-runtime --lib tool_call_without_auto_allow_persists_waiting_for_approval
cargo fmt --check
```
