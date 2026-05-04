# 0508 Pending Tool Approval Action Attempts

本次提交把 `PendingToolApprovalHandle` 的 control-request 面继续往前推进一小步：在上一条 unified action availability inspection 的基础上，补上统一的 typed action attempt surface。

## 这次解决的问题

之前 runtime 已经能一次性告诉调用方：

- 当前 pending approval handle 是否还是 current handle
- 当前 request / handle state 是什么
- `Approve` / `Deny` 两个动作当前是否可用

但真正执行时，调用方还是要自己分两步做：

1. 先 inspection availability
2. 再手动调用 `approve_pending_tool_approval_handle(...)` 或 `deny_pending_tool_approval_handle(...)`

这会让 runtime-only caller 继续自己拼控制流，也会让“blocked state 应该怎么回传”分散在调用方。

## 这次改动

在 `crates/runtime/src/lib.rs` 里新增：

- `PendingToolApprovalAction`
- `PendingToolApprovalActionBlocked`
- `PendingToolApprovalActionAttemptResult`
- `attempt_pending_tool_approval_action(...)`

当前统一入口只覆盖现有的两个 control-request action：

- `Approve`
- `Deny`

行为保持很窄：

- 先复用现有的 unified action availability inspection
- 只有 `Available` 才继续进入既有 approve/deny execution path
- 如果当前已经是 `MissingSnapshot / StaleHandle / NotWaiting / Cancelled`，直接返回 typed `Blocked(...)`
- 原有 `approve_pending_tool_approval_handle(...)` / `deny_pending_tool_approval_handle(...)` 保持不变

## 为什么这样收口

这里还不适合直接重设计 transport / protocol。

当前目标只是把 runtime 内部已经存在的 control-request 执行路径，收成一个更统一、更可组合的 same-process action surface。这样后面如果继续往更高层的 control plane 接，可以直接复用：

- 一个 handle
- 一个 availability observation
- 一个 typed attempt 入口

而不是继续靠调用方手动拼 inspection + mutator。

## 测试覆盖

这次补的 targeted runtime tests 覆盖了：

- current handle approve success
- current handle deny success
- missing snapshot blocked
- stale handle blocked
- resolved / not waiting blocked
- cancelled blocked
- 与现有 direct approve/deny API 的 success-path parity

## 验证

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
