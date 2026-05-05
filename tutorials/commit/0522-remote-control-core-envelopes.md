# 背景

Phase 37 的设计文档已经把 remote control-plane 的边界写清楚了，但如果这些边界一直只停在 `notes/`，后面实现时仍然很容易滑回两个旧问题：

- 直接把 runtime 内部 handle 当成协议
- 先写 manager / websocket，再倒过来硬凑 message shape

所以这次先落一个非常窄的代码切片：只把最小的 transport-neutral message shapes 放进 `crates/core`。

# 主要目标

- 把 remote control-plane 的 envelope / role / target 类型落到 `core`
- 保持这些类型可序列化、可 round-trip
- 不碰 runtime 执行语义，不提前实现 manager / websocket / CLI

# 改动概览

这次只改了：

- `crates/core/src/lib.rs`
- `notes/claude-code-best-mainline-plan.md`
- `tutorials/commit/0522-remote-control-core-envelopes.md`

`core` 新增的是一组 transport-neutral contract types：

- `RemoteControlRequestId`
- `RemoteControlActorRole`
- `RemoteControlRequestKind`
- `RemoteControlTarget`
- `RemoteControlRequestPayload`
- `RemoteControlRequestEnvelope`
- `RemoteControlResponseOutcome`
- `RemoteControlResponseEnvelope`
- `RemoteControlCancelEnvelope`

其中 target 明确拆成三类：

- `Session`
- `PendingApproval`
- `ReconnectLease`

这正对应 Phase 37 文档里约定的三类一等 target。

# 关键知识

这次最重要的不是“类型变多了”，而是边界第一次进了代码：

- `LiveSessionHandle` 还是 runtime internal
- `AttachedReconnectHandle` 还是 runtime internal
- `ReconnectOwnershipClaim` 还是 runtime internal
- 只有 `AttachedReconnectLeaseToken` 这种已经压缩过的可序列化对象，才能进入 transport target

也就是说，`core` 现在承认的是：

- remote world 应该看到什么

而不是：

- runtime 内部现在怎么做锁、claim、generation fence

# 补充知识

一个常见误区是把“可序列化”误当成“已经稳定可以执行”。这两者不是一回事。

这次新增的 envelope 只是 contract shape：

- 能被序列化
- 能被测试 round-trip
- 能表达 Phase 37 设计里说过的角色、target 和 outcome

但它们还没有接到 manager admission、request forwarding、runtime dispatch 上。  
这一步故意拆开，是为了避免把“协议 shape”和“执行语义”一次性锁死。

另一个经验是：当你在做 transport-neutral 设计时，最稳的第一刀通常是 `core round-trip types`，因为它能先锁住命名、层次和字段，而不会被具体 transport 实现牵着走。

# 验证

这次实际跑过：

```bash
cargo test -p xagents-core --lib remote_control_request_envelope_round_trips -- --nocapture
cargo test -p xagents-core --lib remote_control_response_envelope_round_trips -- --nocapture
cargo test -p xagents-core --lib remote_control_cancel_envelope_round_trips -- --nocapture
cargo test -p xagents-core --lib
cargo fmt --check
git diff --check
```

# 未覆盖项

这次没有做下面这些事：

- 没有实现 remote session manager
- 没有把 envelope 接到 `crates/runtime`
- 没有新增 websocket / bridge / CLI 适配
- 没有改 `crates/session` 或 `crates/protocol`
