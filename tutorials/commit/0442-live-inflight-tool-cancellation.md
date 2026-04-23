# Live In-flight Tool Cancellation

本提交进入 `claude-code-best` runtime 主线里真正的 live cancellation 边界。

之前的 cancel 语义已经能把 session 标成 `Cancelled`，也能阻止 cancelled session 继续执行。但那仍然是持久化层面的控制：如果 tool future 正在运行，`cancel_session(...)` 不能直接打断它，只能等 tool 自己结束或 timeout。

这次补的是最小可落地的实时中断能力：已知 session id 的 running tool 可以被 `cancel_session(...)` 触发取消。

## 本次改动

### ToolContext 承载取消信号

新增：

- `ToolCancellation`
- `ToolCancellationHandle`
- `ToolContext::new(...)`
- `ToolContext::with_cancellation(...)`

取消信号放在 `ToolContext`，而不是修改 `ToolExecutor` trait 方法签名。这样可以避免所有 executor trait impl 跟着改签名，也更接近 `claude-code-best` 里 tool context 携带 abort controller 的模型。

### shell tool 可取消

`BasicToolExecutor` 的 shell 路径现在会观察 cancellation：

- non-streaming `execute(...)` 会在 cancel 时返回 `ToolErrorKind::Cancelled`。
- streaming `execute_streaming(...)` 会在 cancel 时 kill child，并返回 `ToolErrorKind::Cancelled`。
- 旧的 `kill_on_drop(true)` 仍保留，继续作为 timeout / future drop 的兜底保护。
- shell spec 的 `error_kinds` 增加 `Cancelled`。

### runtime 注册 running tool

`AgentRuntime` 增加内部 per-session cancellation registry：

- tool 执行前注册当前 session 的 cancellation handle。
- tool 执行结束后清理 registry。
- `cancel_session(...)` 会先尝试命中 running tool，再写入 `SessionCancelled` snapshot。
- 如果 tool 返回 cancelled，runtime 不再继续写 `ToolCallCompleted` 或把 session finalize 成 completed / failed，而是读取已经持久化的 cancelled snapshot 返回。

## 测试覆盖

新增 tools 测试：

- non-streaming shell 可以被 `ToolContext` cancellation 取消。
- streaming shell 可以被 `ToolContext` cancellation 取消，并保留已输出 stdout chunk。

新增 runtime 测试：

- 先让 session 停在 pending approval。
- spawn 一个 approve flow，让 shell tool 开始运行。
- 并发调用 `cancel_session(...)`。
- 断言 approve flow 返回 `Cancelled`。
- 断言旧 shell 不再写 marker 文件。
- 断言已输出的 stdout chunk 保留，但没有 `ToolCallCompleted`。

## 当前边界

本提交只覆盖“已知 session id 的 running tool cancellation”。

它没有新增 start_task 的外部预分配 session id，也没有新增 CLI 层实时取消入口。首轮 `start_task(...)` 的 live cancel 需要后续公开运行句柄或 task registry 设计，不能混在这次最小行为片里。

## 验证

```bash
cargo fmt
cargo test -p xagents-tools --lib shell_execution_can_be_cancelled_by_context
cargo test -p xagents-tools --lib shell_streaming_execution_can_be_cancelled_by_context
cargo test -p xagents-runtime --lib cancel_session_interrupts_in_flight_approved_tool_call
```
