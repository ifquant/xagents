# Continue-Session Live Cancel

本提交补齐 Phase 17 的一个直接相邻缺口：上一轮 live cancellation 已经覆盖 pending approval 后的 approve 执行路径，但 `continue_session(...)` 自己重入 runtime 主循环时，仍然需要一条独立回归测试把这个行为锁住。

## 为什么要单独补这条

`continue_session(...)` 和 `approve_pending_tool_call(...)` 最终都会进入 tool 执行，但它们的入口不同：

- approve 路径从 waiting snapshot 恢复。
- continue 路径从 `SessionResumed` 和 resumed context 重新进入主循环。

如果只测 approve 分支，后续重构很容易让 resumed turn 漏掉 live cancellation registry，尤其是 `SessionResumed`、context restore、tool start 之间的顺序变化。

## 本次改动

新增 runtime 测试 `cancel_session_interrupts_in_flight_continue_session_tool_call`：

1. 先完成一个 baseline session，拿到稳定 session id。
2. 并发启动 `continue_session(...)`，让它执行一个会先输出 `continued-started`、再 sleep、最后写 marker 文件的 shell 命令。
3. 在 shell 正在运行时调用 `cancel_session(...)`。
4. 断言 continue future 返回 `Cancelled`。
5. 断言 marker 文件没有被写出。
6. 重新 resume session，断言：
   - 最新 snapshot 是 `Cancelled`
   - 历史里保留 `SessionResumed`
   - 已输出的 stdout chunk 仍在
   - 没有 `ToolCallCompleted`

## 这条测试锁住了什么

它锁住的是“resumed turn 的 live cancel 行为”，不是单纯的 shell kill 行为。

换句话说，本提交验证的不只是子进程停止，而是：

- resumed query loop 已进入 live cancellation registry
- cancelled 终态覆盖 resumed turn 的后续 finalize
- replay 仍保留已发生的 resumed 过程信号

## 验证

```bash
cargo fmt
cargo test -p xagents-runtime --lib cancel_session_interrupts_in_flight_continue_session_tool_call
```

## 后续

再往前一层的缺口就是 first-turn `start_task(...)` live cancel。那需要公开可提前观察的运行句柄或预分配 session id，不适合和本提交混在一起。
