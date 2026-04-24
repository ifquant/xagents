## 背景

前一阶段已经把 same-process runtime control visibility 拆成了几块：

- live attach admission 看 `inspect_live_session(...)`
- waiting-for-approval 看 `inspect_pending_tool_approval(...)`
- completed / failed / timed-out / cancelled 这类 persisted terminal state 还要再回头看 snapshot

这意味着调用方如果手里只有一个 `session_id`，想回答“现在到底是谁在拥有这个 session 的 control boundary”，就得自己做一次 fan out，再自己决定优先级。

这类逻辑散在调用方会有两个问题：

- 不同调用方容易把 waiting、cancelled、terminalizing 的优先级写得不一致
- persisted terminal non-live state 很容易被偷懒折叠成 generic not-live

所以这次补的是一个 runtime-only 的统一只读 inspection。

## 主要目标

- 在 `crates/runtime/src/lib.rs` 里新增一个统一 typed answer
- 让调用方按 `session_id` 一次性看到当前 control boundary
- 复用现有 handle 和语义，不改 mutator，也不新增 CLI / bridge protocol

## 改动概览

- 新增 `SessionControlBoundaryInspection`
- 新增 `CancelledSessionBoundary` 和 `PersistedTerminalSessionBoundary`
- 新增 `inspect_session_control_boundary(...)`
- 补 focused runtime tests，覆盖：
  - attached/live 当前 generation
  - waiting-for-approval，并确认 `request_id` 仍然直接可见
  - cancelled（live 和 persisted 两类边界）
  - terminalizing live session
  - persisted `Completed`
  - persisted `Failed`
  - persisted `TimedOut`
  - missing / no control boundary
- 同步 README 和 mainline 计划文档

## 关键知识

这里最重要的约束不是“把所有状态塞进一个 enum”，而是保持现有边界语义不变。

这次统一 inspection 的优先级本质上是把 runtime 里已经存在的 ownership 关系显式说出来：

1. 先看 live registry
2. live 不拥有时，再看 persisted waiting boundary
3. 再看 persisted terminal boundary
4. 都没有时，才是 missing

这样做只是把既有语义收口成一个只读入口，不是重新设计 control plane。

另一个关键点是“复用已有 handle”。如果 waiting 分支重新造一份新 payload，调用方还是得再把数据转回 `PendingToolApprovalHandle` 才能继续 resolve，这样统一 inspection 就只是表面统一。直接返回现有 handle，`request_id` 可见性和后续 resolve 入口才能自然串起来。

## 补充知识

为什么 terminalizing 要单独保留，而不是跟 not-live 或 terminal snapshot 混在一起？

因为 terminalizing 仍然是 live registry 的一个当前边界，只是它已经不再 attachable。这个状态和 persisted `Completed` / `Failed` / `TimedOut` 完全不是一回事：前者说明当前 generation 还在 runtime 的 live ownership 收尾，后者说明 live ownership 已经结束，只剩持久化终态。

同理，cancelled 也不能只做成一个布尔值。首轮 live cancel 还没写 snapshot 时，当前 boundary 只能从 live registry 读出来；waiting session 被 cancel 之后，则要从 persisted snapshot 读出来。统一 inspection 需要把这两种来源都表达出来，但不能改写它们原来的来源和先后顺序。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-runtime --lib
```

## 未覆盖项

- 这次没有新增 CLI attach / reconnect 命令
- 这次没有新增 bridge / remote reconnect protocol
- 这次没有改 live attach admission、pending approval resolve 或任何 mutator 语义
