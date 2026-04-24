## 背景

上一提交把 pending approval inspection 收口成了 `PendingToolApprovalHandle`，这样调用方拿到 inspection 结果后，就能直接沿着同一个 handle 走 approve / deny。

代码审查随后指出一个回归：`SessionRecord::resumed_context()` 本来就支持“只有 event log、没有 snapshot”时恢复 pending approval，但新的 handle 结构把 `task_id` 设成了必填，导致 runtime inspection 在这种 event-only 场景里直接报错。

## 主要目标

修补 `PendingToolApprovalHandle` 的 event-only 恢复能力，保证：

- 有 snapshot 时，继续返回对应的 `task_id`
- 只有 event log 时，也能正常返回 `Waiting(...)`
- 不为了补齐字段而伪造一个不存在的 `task_id`

## 改动概览

- 把 `PendingToolApprovalHandle.task_id` 从必填改成 `Option<TaskId>`
- `inspect_pending_tool_approval(...)` 在有 snapshot 时填 `Some(task_id)`，没有 snapshot 时返回 `None`
- 新增 runtime 回归测试，覆盖 event-only pending approval inspection

## 关键知识

“能从 event log 恢复语义”不等于“能恢复所有元数据”。这次 `PendingToolApproval` 本身可以从 `ToolCallRequested` 恢复出来，但 `task_id` 是 snapshot/runtime 层带出来的，不在事件里。所以正确做法不是硬补一个值，而是把 API 改成承认这个字段有时缺失。

## 补充知识

做 review-fix 时，一个常见陷阱是只盯当前 crate 的 happy path 测试。这里的问题其实来自 `session` crate 已经承诺的恢复语义，而 `runtime` 新 API 无意间把它打断了。遇到这类 public API 收口，最好反查一下下层已有的“无 snapshot / legacy / compacted”边界测试。

另一个经验是：对控制面 handle 来说，`session_id + call identity` 才是这一步真正的稳定边界；`task_id` 只是附带诊断信息，不能反过来主导 API 是否可用。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有引入新的独立 `request_id`
- 这次没有改 CLI approve / deny 入口
- 这次没有把 waiting approval 改成 retained live ownership
