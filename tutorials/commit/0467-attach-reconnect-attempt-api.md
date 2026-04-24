## 背景

`0465` 和 `0466` 已经把 same-process attach/reconnect admission 的 typed inspection 补齐了：调用方只给 `session_id`，就能看到当前是 attachable live generation、waiting-for-approval、terminalizing、cancelled、persisted terminal state，还是 missing。

但真正嵌入 runtime 的调用方，下一步通常不是“把这个 enum 打印出来”，而是：

- 如果可 attach，就直接拿回当前 `LiveSessionHandle`
- 如果不可 attach，就保留同样精确的 typed blocked reason

在 `0466` 之前，这一步仍然要调用方自己写两段逻辑：

1. 先 `inspect_attach_reconnect_admission(...)`
2. 再把 `Attachable(...)` 分支手工转成 attach 成功，其它分支原样保留

这会把本来已经在 runtime 内部统一好的 attach/reconnect admission 解释，再次散回调用方。

## 主要目标

- 在 `crates/runtime/src/lib.rs` 里新增一个 runtime-only atomic attach/reconnect attempt API
- 让调用方只用 `session_id` 就能一次性拿到 attached `LiveSessionHandle` 或同样 typed 的 blocked result
- 明确这仍然只是 same-process runtime control-plane semantics，不是 CLI reconnect，也不是 bridge protocol

## 改动概览

- 新增 `AttachReconnectAttemptResult`
- 新增 `attach_reconnect_session(&SessionId)`
- 让新 API 直接复用现有 `SessionControlBoundaryInspection` 的边界和 handle：
  - live attach success 直接返回 `Attached(LiveSessionHandle)`
  - waiting-for-approval 继续返回 `PendingToolApprovalHandle`
  - terminalizing 继续返回 `LiveSessionHandle`
  - cancelled 继续返回 `CancelledSessionBoundary`
  - completed / failed / timed-out 继续返回 `PersistedTerminalSessionBoundary`
  - missing 继续保留为 missing
- 把 admission inspection 和 atomic attempt 的 boundary mapping 都收口到 runtime 内部 helper，避免两套投影逻辑分叉
- 补 targeted runtime tests，覆盖 attach success、waiting request-id 保留、terminalizing、cancel overlap、persisted terminal distinctness、missing，以及和 `inspect_attach_reconnect_admission(...)` 的逐类 parity
- 同步 README 和主线计划文档

## 关键知识

这次新增的不是“新的状态来源”，而是“新的结果语义”。

`inspect_attach_reconnect_admission(...)` 回答的是：

- 现在这个 `session_id` 的 attach/reconnect admission 是什么

`attach_reconnect_session(...)` 回答的是：

- 我现在就要做一次同进程 attach/reconnect attempt，结果到底是 attach 成功，还是被哪条 typed boundary 挡住了

两者都复用同一批 runtime 内部状态，但用途不一样：

- inspection 偏只读解释
- atomic attempt 偏直接给调用方一个可继续使用的 attached handle，或者一个无需再次解释的 blocked result

## 补充知识

这次特意没有改 `attach_live_session(...)`。

因为它的职责就是保留一个最薄的 convenience API：

- 能 attach 时返回 `Some(LiveSessionHandle)`
- 不能 attach 时统一返回 `None`

新的 `attach_reconnect_session(...)` 不是去取代它，而是给需要 typed blocked reason 的 runtime 调用方一个不丢信息的一步式入口。

同样地，这次也没有改 `inspect_attach_reconnect_admission(...)`、`inspect_session_control_boundary(...)`、`interrupt_live_session(...)` 或 pending approval resolution 语义。  
这些 API 继续各管各的边界；新 API 只是把“inspect 之后立刻 attach”的同进程胶水代码收口进 runtime。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI attach/reconnect 命令
- 这次没有新增 bridge / remote reconnect protocol
- 这次没有改变 pending approval resolution admission 或 `request_id` 语义
- 这次没有把跨进程 live ownership 恢复提前做成协议承诺
