# Continue After Timeout Re-entry

本提交补的是 query / turn loop 的 re-entry 回归测试。

上一阶段已经验证 runtime timeout 会让 shell 子进程停止继续产生副作用。但这还不够：`TimedOut` 在 `xagents` 里应该表示一次执行超时，而不是让整个 session 永久不可继续。和 `Cancelled` 不同，timeout 后用户仍然应该可以带着新的输入继续同一个 session。

## 本次改动

新增测试 `continue_session_after_timeout_reenters_runtime_loop_without_reviving_timed_out_turn`：

- 先启动一个会 timeout 的 shell turn。
- 确认第一次 handle 状态是 `ExecutionState::TimedOut`。
- 对同一个 session 调用 `continue_session(...)`，传入 fresh shell prompt。
- 确认继续后的 handle 是 `Completed`，输出来自 fresh turn。
- 等待旧 shell 原本会完成的时间，确认旧命令没有写入 `old_finished`。
- 重新 resume session，确认历史里仍有 `SessionTimedOut`，并且新的 `SessionResumed` 和 completed snapshot 已经写入。

这说明 `continue_session(...)` 没有绕过统一 runtime 主循环，也没有复活旧的 timed-out tool turn。

## 为什么不是生产代码改动

当前实现已经满足这个行为：

- `continue_session(...)` 只拒绝 cancelled snapshot。
- timed-out session 会带着历史事件和 resumed context 重新进入 `run_session(...)`。
- tool timeout 会 drop 旧 execution future。

本提交只把这个边界用测试固定下来，避免后续实现 live cancellation 或 running task registry 时破坏现有语义。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib continue_session_after_timeout_reenters_runtime_loop_without_reviving_timed_out_turn
```

## 后续

下一步如果继续对齐 interrupt 主线，应单独设计 external cancel / running task registry。不要把 timeout re-entry 和实时抢占取消混成同一个 phase。
