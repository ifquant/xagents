# 0539 remote manager session view

本次提交补的是 Phase 40 里一个很窄、但顺序上必须先完成的子切片：在真正做 websocket / bridge 之前，先把 manager 侧“看一个 remote session 现在是什么状态”的读面定下来。

如果这一步不先落地，后面的 transport 很容易反过来主导模型。也就是说，websocket/bridge 层会先长出自己的临时 session shape、attach admission shape、甚至混进 runtime-only handle；等真正想把它们收敛回 core contract 时，外层协议已经开始依赖错误边界了。

这次改动只做 inspection，不做 attach 执行：

- `xagents-core` 新增 `RemoteManagerAttachAdmissionView`
- `xagents-core` 新增 `RemoteManagerSessionView`
- `xagents-runtime` 新增 `inspect_remote_manager_session_view(session_id, actor_role)`

这三个点合起来，给 future websocket/bridge 一条稳定起点：

- `snapshot` 直接复用 Phase 40 已落地的 `RemoteControlSessionSnapshot`
- `attach_admission` 复用已有的 `RemoteControlResponseOutcome` / `RemoteControlBoundarySummary` / `message` 语义
- public contract 不暴露 `LiveSessionHandle`、`AttachedReconnectHandle` 之类 runtime-only 结构

## 为什么 viewer 要单独看待

controller / reconnecting-controller 需要的是“我现在能不能 attach / reconnect”，所以它们的 admission 来自 Phase 37 已有的 claim-aware attach admission 逻辑。

viewer 不一样。viewer 不是要夺取控制权，而是要拿一个只读观察视角。所以这里故意不给 viewer 走 ownership-conflict 语义，而是延续现有 attach-viewer inspection：只要 session 不是 missing，就给出 read-only attach view。

这一步的价值不是“viewer 已经能远端连上”，而是后续 transport 可以先稳定显示：

- 当前 session snapshot
- 当前 actor role
- 当前 actor role 眼里的 attach admission

也就是 manager 先能“看对”，再去做“连上去”。

## 为什么把 admission 单独做成 core type

如果直接把 `inspect_remote_control_request_admission(...)` 暴露给 manager view，表面上也能用，但它有两个问题：

1. 它天然围绕 request envelope 设计，读面会被 request-id / request target 这些写路径概念污染。
2. attach admission 只是 manager session view 的一个字段，不应该要求上层先伪造一条 remote request 才能得到结果。

所以这里新建的是更窄的 core contract：

- 保留 outcome / boundary / message 这三类 transport-safe 语义
- 去掉 request envelope 才需要的字段
- 明确它是“manager 看 session”的一部分，而不是“manager 发 request”的一部分

## 测试锁住了什么

这次 focused tests 主要锁了三类事情：

- controller / reconnecting-controller / viewer 三个角色，会拿到各自正确的 attach admission 投影
- restart 之后，manager session view 仍然带得出 persisted remote request records
- 新的 core view round-trip 不包含 `attach_payload`、`lease` 这类 runtime/live attach 字段

最后一条很重要，因为它防止我们把“真正执行 attach 时才会有的 handle/lease 信息”偷渡进 inspection contract。

## 本次故意没做的事

- 没加 CLI
- 没改 protocol/schema
- 没做 websocket server/client
- 没做 bridge forwarding
- 没让 inspection 触发任何 live attach side effect

也就是说，这一步只是把 manager 侧的“初始 session view”先固定下来，让后续 transport 工作能建立在稳定 contract 上，而不是继续从 runtime 内部结构直接取数。

## 两个顺手知识点

1. 在 Rust 里做 transport-neutral contract 时，最稳妥的做法通常不是把 runtime inspection enum 直接公开，而是先投影到只含 serde/json-schema 安全字段的 core struct。这样 schema、tutorial、未来外部接入都会更稳定。
2. `cargo test` 只能接受一个 `TESTNAME` 位置参数；如果想跑一组相关测试，最省事的方式通常是给它们统一前缀，然后用一个子串过滤，比如这次直接跑 `cargo test -p xagents-runtime --lib inspect_remote_manager_session_view`。
