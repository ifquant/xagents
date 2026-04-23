# Terminal Cancel Guard Coverage

本提交继续收紧 cancel / interrupt 主线，但不改变运行时行为。

Phase 12 已经让 `cancel_session(...)` 拒绝 terminal session，避免把已经完成、失败或超时的历史结果事后改写成 `Cancelled`。当时的回归测试只覆盖了 completed session。本提交把测试扩展到三个终态：

- `Completed`
- `Failed`
- `TimedOut`

## 为什么这是主线工作

`claude-code-best` 的 interrupt 边界强调运行中断和历史终态要分清楚。`Cancelled` 表示用户中断一个仍可中断的 session；它不应该成为“后来覆盖历史结果”的通用状态。

如果 failed 或 timed-out session 可以再被 cancel 改写，那么 replay / resume / trace summary 会失去原始执行结果，后续继续对齐 query loop 时也会更难判断真实 outcome。

## 本次改动

将 runtime 测试从 `cancel_session_rejects_completed_session` 扩展为 `cancel_session_rejects_terminal_sessions`：

- completed case 使用成功 shell 命令。
- failed case 使用权限拒绝路径，确保 session 已进入 `Failed`。
- timed-out case 使用 0 秒 timeout，确保 session 已进入 `TimedOut`。
- 三类 session 再调用 `cancel_session(...)` 都必须返回 `cannot cancel terminal session`。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session_rejects_terminal_sessions
```

## 后续

本提交只补测试覆盖。真正的 running task registry / external cancellation token 仍应作为独立 phase 推进。
