# 0434 - Add Session Cancel Boundary

## 背景

`claude-code-best` 的 query loop 明确处理 abort / interrupt：streaming 被 abort、tool calls 被中断、stop hook 阻止继续时，都会走明确的终止语义。

`xagents` 之前已经有 `ExecutionState::Cancelled`，但缺少对应的 typed event 和 runtime API。结果是用户级取消只能被塞进失败、超时或普通输出字符串里，session / resume 无法稳定区分“用户取消”和“执行失败”。

## 改动

本提交新增最小取消边界：

- `ExecutionEvent::SessionCancelled { reason }`
- `ExecutionState::transition(...)` 对取消事件返回 `Cancelled`
- `AgentRuntime::cancel_session(session_id, reason)`
- cancel 会写入 cancelled snapshot，并清空 `pending_approval`
- session resume 看到 `SessionCancelled` 后不会复活旧 pending tool approval

这让取消成为 session 主链的一等状态。

## 为什么先做 session-level cancel

本提交不实现实时抢占正在运行的 tool future，也不尝试杀掉正在执行的 shell 进程。

原因是这属于下一层能力：需要把 abort signal 传进 tool executor / streaming executor，并定义 running tool 的 kill / cleanup 语义。本提交只建立持久化 session 边界，保证外部控制面可以把一个 session 标成 cancelled，并让 resume / pending approval 正确观察这个终态。

## 测试

新增 runtime 回归：

- 创建一个等待 approval 的 shell tool call。
- 调用 `cancel_session(...)`。
- 断言 session snapshot 变成 `Cancelled`。
- 断言 pending approval 被清空。
- 再调用 approve API 会失败，避免取消后旧 UI 按钮继续执行 pending tool。

core 侧也补了 `SessionCancelled` 的 round-trip 和 state transition 覆盖。

## 后续

下一阶段如果继续推进 interrupt 主线，应当做真实 running-tool abort：

- runtime 保存或接收 abort signal。
- streaming / shell executor 支持中断。
- 中断后写入 `SessionCancelled` 或更细的 tool-cancel event。

## 验证

```bash
cargo fmt
cargo test -p xagents-core --lib execution
cargo test -p xagents-runtime --lib cancel_session_clears_pending_tool_approval
cargo test -p xagents-session --lib pending_tool_approval
cargo test -p xagents-runtime --lib
cargo fmt --check
```
