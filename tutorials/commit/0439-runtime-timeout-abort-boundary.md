# Runtime Timeout Abort Boundary

本提交继续对齐 `claude-code-best` 的 runtime 主线，但刻意不把范围扩大到完整的实时 cancel / abort registry。

当前 `xagents` 已经有 session 级 `cancel_session(...)`，也有 tool 层 `kill_on_drop(true)`。这次补的是两者之间的 runtime timeout 边界：当 runtime 用 `tokio::time::timeout(...)` 包住 shell execution future 后，超时返回 `TimedOut` 时，shell 子进程不应该继续在后台执行并产生后续副作用。

## 本次改动

新增 runtime 回归测试 `timed_out_shell_process_does_not_keep_running`：

- 启动一个 shell 命令，先写入 `started`，再 `sleep`，最后尝试写入 `finished`。
- 将 profile timeout 设为 1 秒，让 runtime 在命令完成前返回 `ExecutionState::TimedOut`。
- 等待超过 shell sleep 的时间后，检查 marker 文件不包含 `finished`。

这个测试覆盖的是 runtime 行为链，而不是单独的 tools crate。它验证 runtime timeout wrapper 会 drop 当前 tool future，并沿用 tools 层的 `kill_on_drop` 保护。

## 为什么不直接实现完整实时取消

`claude-code-best` 的主线包含更强的 abort / interrupt 边界，但 `xagents` 目前还没有 running task registry 或 cancellation token。直接把外部 `cancel_session(...)` 扩展成抢占式取消，会牵涉：

- 当前运行 future 的注册和查找。
- tool streaming stdout 事件正在写入时的终止一致性。
- session snapshot 和 final state 的竞态处理。

这不是一个安全的小提交。因此本阶段只先锁住已有 timeout 语义，避免把“返回 timed out”和“后台进程仍继续执行”混在一起。

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib timed_out_shell_process_does_not_keep_running
cargo test -p xagents-runtime --lib timeout_is_reported
```

## 后续

后续如果继续推进 interrupt parity，应该新增独立 phase 处理 running task registry / cancellation token，而不是继续在 timeout 测试里扩 scope。
