# 0435 - Block Continue After Cancel

## 背景

上一提交新增了 `SessionCancelled` 和 `AgentRuntime::cancel_session(...)`，让用户级取消成为 typed session boundary。

但如果取消后的 session 仍然可以通过普通 `continue_session(...)` 重新进入 runtime 主循环，那么 cancel 只是一个可见状态，不是真正的执行边界。

## 改动

本提交在 `AgentRuntime::continue_session(...)` 开头检查最新 snapshot：

- 如果 snapshot state 是 `ExecutionState::Cancelled`，直接返回错误。
- 其它状态不改变行为。

这意味着 completed / failed / timed-out session 的既有 continue 语义仍然保留；本轮只把 cancelled 定义成硬终态。

## 为什么不做 reopen

如果以后要从 cancelled session 恢复，应新增显式语义，例如：

- reopen cancelled session
- fork from cancelled session
- resume from before-cancel checkpoint

这些都不是普通 continue。普通 continue 应该表达“在当前 session 边界继续”，而 cancelled 明确表示这个边界已经被用户终止。

## 测试

新增 runtime 回归：

- 先完成一个正常 session。
- 调用 `cancel_session(...)`。
- 再调用 `continue_session(...)`。
- 断言返回 `cannot continue cancelled session`。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib continue_session_rejects_cancelled_session
cargo test -p xagents-runtime --lib cancel_session
cargo test -p xagents-runtime --lib
cargo fmt --check
```
