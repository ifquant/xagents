# 0438 - Guard Cancelled Approval Boundary

## 背景

pending approval 是 human-in-the-loop 工具执行边界。cancel 以后，旧 UI 按钮或远程控制消息仍可能尝试 approve / deny 之前的 tool call。

此前这类请求最终会落到 pending lookup，并返回类似 `no pending tool approval` 的错误。这个错误不够准确：真正原因不是没有 pending，而是 session 已经被取消。

## 改动

本提交在 pending approval lookup 入口加入 cancelled guard：

- 如果最新 snapshot 是 `ExecutionState::Cancelled`，直接返回 `session is cancelled`。
- `approve_pending_tool_call(...)` 和 `deny_pending_tool_call(...)` 都复用这个入口。

这样 cancel 后的外部控制消息会得到明确反馈。

## 测试

新增/调整 runtime 回归：

- cancel 一个 pending approval session。
- 再 approve 时返回 `session is cancelled`。
- 再 deny 时同样返回 `session is cancelled`。

## 边界

本提交不新增 API，也不改变 pending approval 的事件结构。它只是收紧 control-plane 错误语义。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session_clears_pending_tool_approval
cargo test -p xagents-runtime --lib cancelled_pending_tool_denial_is_rejected_explicitly
cargo test -p xagents-runtime --lib
cargo fmt --check
```
