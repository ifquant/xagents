# 0524: remote control request lifecycle record 基础层

本次提交把 Phase 37 从“只有 admission response”推进到了“manager 可持有的 request record”。

## 背景

前一刀已经有：

- transport-neutral request / response / cancel envelope
- manager-side admission skeleton
- session / pending approval / reconnect lease 三类 transport-safe target

但 manager 仍然缺一个稳定的 request lifecycle 语言。  
如果继续直接做 transport 或 attach execution，后面 registry、cancel、disconnect/reconnect 都会继续拿裸 `request + response` 拼状态。

因此这刀先补 **record layer**：

- `RemoteControlRequestLifecycleState`
- `RemoteControlRequestRecord`
- runtime `inspect_remote_control_request_record(...)`

## 这次改了什么

### 1. core 增加 remote request record

在 `crates/core/src/lib.rs` 新增：

- `RemoteControlRequestLifecycleState`
  - `Admitted`
  - `Blocked`
  - `Completed`
  - `Stale`
  - `Rejected`
  - `Cancelled`
- `RemoteControlRequestRecord`

record 保存：

- request identity
- actor role
- request kind
- transport-neutral target
- request payload
- lifecycle state
- boundary
- projected control request
- projected resolution summary
- message
- `cancelled_by`
- `cancel_reason`

同时增加两个 helper：

- `RemoteControlRequestRecord::from_response(...)`
- `RemoteControlRequestRecord::apply_cancel(...)`

这样 manager 后续不必继续把 lifecycle 建在裸 envelope 上。

### 2. runtime 增加 manager-side record inspection

在 `crates/runtime/src/lib.rs` 新增：

- `inspect_remote_control_request_record(...)`

这个 API 继续复用现有 admission skeleton，不做真实 forwarding execution。  
它的职责只是把 admission 结果投影成稳定 record。

### 3. 补 request lifecycle 测试

这次补了两层测试：

- `core`
  - request record round-trip
  - cancel envelope -> record cancelled projection
- `runtime`
  - admitted session cancel -> record
  - rejected viewer mutation -> record
  - request record cancel lifecycle projection

## 为什么这一步先做

因为 Phase 37 的真实缺口已经不是 message shape，而是 manager 侧缺 request lifecycle 语言。  
先补 record，后续：

- manager registry
- request forwarding execution
- disconnect / reconnect cancel propagation

才能在一个稳定对象模型上继续长，而不是继续堆零散 helper。

## 验证

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
git diff --check
```

## 本次刻意没做

- 不做 websocket / bridge transport
- 不做 manager request registry 持久化
- 不做 remote request 真正执行转发
- 不做 CLI live-control 新命令
