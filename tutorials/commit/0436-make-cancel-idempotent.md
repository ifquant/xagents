# 0436 - Make Cancel Idempotent

## 背景

前两步已经建立了 cancel 主线边界：

- `SessionCancelled` 是 typed event。
- cancelled session 不能再通过普通 `continue_session(...)` 重新进入 runtime。

但外部控制面可能重复发送 cancel。例如 UI 双击、远程控制重试、消息投递重复，都可能让同一个 session 收到第二次 cancel。

如果每次 cancel 都追加事件和 snapshot，事件流会被重复终止事件污染，后续 trace / replay 也难以判断哪一次才是真正的用户 interrupt。

## 改动

本提交让 `AgentRuntime::cancel_session(...)` 幂等：

- 如果最新 snapshot 已经是 `ExecutionState::Cancelled`，直接返回 existing cancelled handle。
- 不追加新的 `SessionCancelled`。
- 不写新的 snapshot。
- 保留第一次 cancel 的 `final_output` 和 reason。

这让 cancel 从“追加一个取消事件”变成“把 session 转到 cancelled 终态”。

## 为什么保留第一次原因

第一次 cancel 是真正改变 session 状态的边界。后续重复 cancel 更像控制面重放，不应该覆盖原始用户动作。

如果未来需要记录重复控制消息，应新增独立 telemetry，而不是污染 runtime event log。

## 测试

新增 runtime 回归：

- 正常完成一个 session。
- 第一次 `cancel_session(...)` 写入 cancelled。
- 记录事件数量。
- 第二次 `cancel_session(...)` 返回相同 final output。
- 断言事件数量不变。
- 断言事件流中只有一个 `SessionCancelled`。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session_is_idempotent
cargo test -p xagents-runtime --lib cancel_session
cargo test -p xagents-runtime --lib
cargo fmt --check
```
