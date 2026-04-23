# 0428 - Streaming Tool Execution 行为化

## 背景

`claude-code-best` 的 runtime 主链不是等工具完全结束后才一次性看到输出。工具执行期间的 stdout 会进入事件流，后续 trace / replay 可以看到执行过程，而不是只能看到最终结果。

`xagents` 之前已经有 `ToolSpec.streaming` 字段，也已经有 `ToolCallStdoutChunk` 事件，但 runtime 对 shell 仍然是 buffered 行为：先等 `execute(...)` 返回完整 `ToolResult`，再把全部 stdout 写成一个 chunk。这让 `streaming: true` 更像声明，而不是行为。

## 改动

这次把 streaming tool execution 接进 runtime 主链：

- `ToolExecutor` 新增 backward-compatible 的 `execute_streaming(...)` 默认方法。
- 新增 `ToolOutputStream`，让 tool 在执行中把 stdout chunk 交回 runtime。
- `BasicToolExecutor` 的 shell 路径改为真实读取 stdout pipe，并在读取过程中逐 chunk 回调。
- streaming shell 同一个 future 内同时 drain stdout / stderr，避免 stderr pipe 堵住或留下 detached reader。
- stdout chunk 使用增量 UTF-8 边界处理，避免多字节字符跨 read 边界时在事件流里变成替换字符。
- runtime 只对 `ToolSpec.streaming == true` 的 tool 走 streaming path。
- 非 streaming tool 继续走原来的 buffered `execute(...)` 路径。

## 事件语义

streaming shell 现在会按顺序写入：

1. `ToolCallStarted`
2. 多个 `ToolCallStdoutChunk`
3. `ToolCallCompleted` 或 `ToolCallFailed`
4. `MessageMerged` / replan follow-up 等后续事件

这意味着 trace / replay 能看到工具输出发生在 completion 之前，而不是事后补一条汇总 stdout。

## 为什么不扩 protocol/schema

这轮没有新增下游 schema。原因是现有 `ExecutionEvent::ToolCallStdoutChunk` 已经能表达 streaming 行为，问题只是 runtime 之前没有真正消费 `ToolSpec.streaming`。

按当前主线规则，只有现有 contract 无法表达新行为时，才扩 `protocol/schema`。这次不需要。

## 测试

新增和保留的 targeted tests 覆盖三条路径：

- streaming tool 会在 completion 前写入多个 stdout chunk。
- non-streaming tool 仍然保持 buffered stdout 事件。
- streaming tool 失败前已经写出的 stdout chunk 不会丢。
- shell streaming 能保留跨 read 边界的 UTF-8 stdout。
- shell streaming 会同时 drain 大量 stderr，不会因为只读 stdout 而卡住。

验证命令：

```bash
cargo test -p xagents-tools --lib
cargo test -p xagents-tools --lib shell_execute_streaming_preserves_split_utf8_stdout_chunks
cargo test -p xagents-tools --lib shell_execute_streaming_drains_large_stderr_without_task_leak
cargo test -p xagents-runtime --lib streaming_tool_stdout_chunks_are_persisted_before_completion
cargo test -p xagents-runtime --lib non_streaming_tool_keeps_buffered_execute_stdout_event
cargo test -p xagents-runtime --lib failed_streaming_tool_preserves_stdout_chunks_before_failure
cargo test -p xagents-runtime --lib
cargo fmt --check
```

## 后续边界

这轮只解决 streaming stdout 的 runtime 主链行为。真正的 suspended approval、explicit cancel state、failure-class recovery 仍然属于后续 Phase 6 / Phase 7，不在本提交里混做。
