## 背景

`0463` 已经把 runtime 里的 session control boundary 收口成了统一 inspection，调用方只给 `session_id` 就能看见当前到底是 live、waiting-for-approval、cancelled、terminalizing，还是 persisted terminal state。

但如果调用方真正想回答的问题不是“谁在拥有 control boundary”，而是“我现在能不能作为同进程里的新 caller attach/reconnect 这个 session”，统一 inspection 还是太通用了。

调用方仍然要自己再写一层解释逻辑：

- `Attached` 才代表现在可 attach
- `WaitingForApproval` 虽然已经 non-live，但它不是 missing，而是一个明确阻塞 reconnect 的 boundary
- `Terminalizing` 也不是 missing，而是 live ownership 正在收尾
- `Cancelled` / `Completed` / `Failed` / `TimedOut` 都是“这个 session 确实存在，只是 attach/reconnect 已经不允许了”

这类投影逻辑如果继续散在调用方，会重复前面做 unified inspection 时同样的问题：优先级容易漂，waiting 或 cancelled 很容易又被偷懒折叠成 generic not-live。

## 主要目标

- 在 `crates/runtime/src/lib.rs` 里新增一个 runtime-only typed attach/reconnect admission API
- 直接把现有 `SessionControlBoundaryInspection` 投影成 attach/reconnect 视角下的结果
- 明确这只是 same-process runtime admission groundwork，不是 CLI reconnect，也不是 bridge protocol

## 改动概览

- 新增 `AttachReconnectAdmissionInspection`
- 新增 `inspect_attach_reconnect_admission(&SessionId)`
- 让这个 API 直接复用 unified boundary inspection 的既有 handle/boundary：
  - attachable current live generation 继续返回 `LiveSessionHandle`
  - waiting-for-approval 阻塞继续返回 `PendingToolApprovalHandle`
  - terminalizing 继续返回 `LiveSessionHandle`
  - cancelled 继续返回 `CancelledSessionBoundary`
  - completed / failed / timed-out 继续返回 `PersistedTerminalSessionBoundary`
  - missing 继续保留为 missing
- 补 targeted runtime tests，覆盖全部结果，并锁住 waiting-for-approval 的 precedence
- 同步 README 和主线计划文档

## 关键知识

这里最重要的点不是“又多了一个 enum”，而是这层 enum 的职责和 `SessionControlBoundaryInspection` 不一样。

统一 boundary inspection 回答的是：

- 当前哪个 boundary 正在拥有这个 session

新的 attach/reconnect admission inspection 回答的是：

- 如果我是一个新的同进程 caller，现在能不能 attach/reconnect；如果不能，精确是哪条 boundary 在拦我

也就是说，这次不是新增状态来源，而是对既有状态来源做一个更窄的解释层。

这个解释层必须坚持复用已有 handle，而不是重新捏一套“更像协议”的类型。  
原因很直接：一旦 waiting 分支不再返回 `PendingToolApprovalHandle`，调用方就又得自己把结果转回原 handle 才能继续看 `request_id` 或走后续 approve / deny。这样 admission API 就只是在制造一层新包装，而没有真正减少调用方的分支成本。

## 补充知识

这次特意补了一条 precedence test：waiting-for-approval 要阻塞 reconnect，即使它在 live registry 视角下已经是 non-live。

这是 attach/reconnect 语义里最容易被误写的点。  
如果调用方只先看 `inspect_live_session(...)`，它会得到 `NotLive`，但这并不意味着 session 不存在，也不意味着 caller 现在可以自由 reconnect。真实的阻塞边界已经转移到了 persisted waiting snapshot。

同理，cancelled 和 persisted terminal state 也不能塌缩成 missing。  
missing 的语义是“当前完全没有这个 session 的 boundary”；而 cancelled / completed / failed / timed-out 的语义是“session 明确存在，但 attach/reconnect 已经不再允许”。这两类信息量差别很大，后续控制面设计必须保留这种差异。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI attach/reconnect 命令
- 这次没有新增 bridge / remote reconnect protocol
- 这次没有修改 `attach_live_session(...)`、`interrupt_live_session(...)`、pending approval resolution 或 unified boundary inspection 的既有语义
