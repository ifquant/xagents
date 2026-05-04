# 0507 Pending Tool Approval Action Availability

这次提交把上一轮已经开始上收的 session-level control 面，再往相邻的 control-request 方向推进了一步，但仍然保持 runtime-only 和只读。

目标是：对于一个 `PendingToolApprovalHandle`，调用方现在可以一次性看到：

- 当前 request / current-handle state
- `Approve` 是否可用
- `Deny` 是否可用

而不需要自己组合：

- `inspect_pending_tool_approval_handle_matrix(...)`
- `inspect_pending_tool_approval_handle(...)`
- 甚至去试探 `approve_*` / `deny_*`

## 新增 surface

这次新增的是：

- `PendingToolApprovalActionAvailability`
- `PendingToolApprovalActionAvailabilityInspection`
- `inspect_pending_tool_approval_action_availability(...)`

实现上故意没有再发明第二套观察逻辑，而是直接建立在现有：

- `inspect_pending_tool_approval_handle_matrix(...)`

之上。

也就是说，这次返回的结果里，当前 request/current-handle state 还是沿用原来的 matrix family；只是在同一个 observation 结果上，额外投影了两个 action 的 availability。

## 当前 typed availability 语义

现在 `Approve` 和 `Deny` 这两个 action 的 availability 还是一致的，因此先共用一套 typed answer：

- `Available`
- `BlockedByMissingSnapshot`
- `BlockedByStaleHandle`
- `BlockedByNotWaiting`
- `BlockedByCancelled`

这样 caller 能很清楚地区分：

1. 当前 handle 仍然是 current waiting handle，可以继续 approve/deny
2. 只是 event-only，没有 snapshot，当前不能直接 resolve
3. handle 已 stale
4. session 已经不再 waiting
5. session 已经 cancelled

## 为什么这一步有价值

前面的 runtime surface 已经分别具备：

- pending-handle matrix
- pending-handle resolution inspection
- pending-handle approve / deny helper

但从 caller 角度看，仍然缺一个更直接的问题回答：

- “这个 pending handle 现在还能不能批准？”
- “还能不能拒绝？”

这次补完以后，caller 先不用碰 action attempt 或底层 resolve helper，就能在单次 observation 里拿到稳定答案。

## 测试覆盖

这次补的 targeted tests 锁了 6 类情况：

1. current handle
   - state 是 `Current`
   - `approve` / `deny` 都是 `Available`

2. missing snapshot
   - state 是 `MissingSnapshot`
   - `approve` / `deny` 都被 `BlockedByMissingSnapshot`

3. stale handle
   - state 是 `StaleHandle`
   - `approve` / `deny` 都被 `BlockedByStaleHandle`

4. resolved not waiting
   - state 是 `NotWaiting`
   - `approve` / `deny` 都被 `BlockedByNotWaiting`

5. cancelled
   - state 是 `Cancelled`
   - `approve` / `deny` 都被 `BlockedByCancelled`

6. single-observation consistency
   - inspection 先观察到 current waiting handle
   - 随后 session 被 cancel
   - 最终返回仍保持当次 snapshot 的 `Current + Available`

## 没有改的内容

这一步没有改：

- approve/deny 执行 API
- request-id / call-id resolution 语义
- CLI / core / session / tools / protocol
- bridge / transport

## 验证命令

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
