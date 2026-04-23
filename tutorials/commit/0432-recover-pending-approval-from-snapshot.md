# 0432 - Recover Pending Approval From Snapshot

## 背景

Phase 8 的目标是让 compaction boundary 之后的 resume 不丢 runtime 继续执行所需的上下文。

上一阶段已经把 pending tool approval 做成真实 runtime 状态：session 可以停在 `WaitingForApproval`，后续通过 approve / deny API 继续处理同一个 tool call。但这里还有一个边界问题：`SessionSnapshot` 已经保存了 `pending_approval`，而 `ResumedContext` 主要从事件流重建 pending approval。

如果未来 active window 或 compacted storage 只保留 snapshot 中的 pending boundary，而缺少原始 `ToolCallRequested` 事件，resume 就可能看不到仍在等待人工批准的 tool call。

## 改动

本提交让 `SessionRecord::resumed_context()` 通过新的 `pending_tool_approval_for_resume()` 恢复 pending approval：

- 优先沿用完整事件流重建结果。
- 如果事件流没有 pending，则读取最新 `SessionSnapshot.pending_approval`。
- 如果 snapshot 之后已经出现同一 `call_id` 的 approved / denied / started / completed / failed 事件，则不恢复旧 pending。

这个顺序是保守的：事件流仍然是最权威的事实来源，snapshot 只作为 compact/truncated boundary 的 fallback。

## 为什么不新增 contract

这次不需要新增 core 类型。`PendingToolApproval` 和 `SessionSnapshot.pending_approval` 已经存在，缺口只是在 session resume 逻辑没有消费这个字段。

因此这属于 Phase 8 的 boundary reconstruction，而不是 protocol/schema 扩展。

## 测试

新增两个 session 回归测试：

- snapshot 中有 pending approval，但事件流没有 `ToolCallRequested` 时，`resumed_context()` 仍能恢复 pending tool call。
- snapshot 中有旧 pending approval，但 snapshot 之后已有 `ToolCallApproved` 时，不会把旧 pending 复活。

这两个测试共同约束了 fallback 的安全边界。

## 后续

本提交只修 pending approval 边界。另一个 Phase 8 缺口仍然保留：`tool_findings` / `delegation_history` 目前更多是 prompt 文本与 summary 信息，后续需要至少一个结构化 resumed runtime consumer。

## 验证

```bash
cargo fmt
cargo test -p xagents-session --lib pending_tool_approval
cargo test -p xagents-session --lib snapshot_pending
cargo test -p xagents-session --lib
cargo fmt --check
```
