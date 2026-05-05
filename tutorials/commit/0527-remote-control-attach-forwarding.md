# 0527: remote control attach forwarding

本次提交把 Phase 37 的 remote control forwarding 从“只有 admission / record / forwarding shell”继续推进到第一条 attach success contract。

## 这次改了什么

- `crates/core/src/lib.rs`
  - 新增 `RemoteControlAttachmentPayload`
  - 为 `RemoteControlResponseEnvelope` 增加 `attach_payload`
  - 为 `RemoteControlRequestRecord` 增加 `attach_payload`
  - `RemoteControlRequestRecord::from_response(...)` 现在会保留 attach payload

- `crates/runtime/src/lib.rs`
  - `forward_remote_control_request(...)` 对 `AttachController` / `ReconnectController` 不再停在 admitted-only registry
  - 成功时会调用现有 `attach_reconnect_session(...)`
  - 返回 `Completed` response，并携带 transport-safe 的 `attach_payload`
  - payload 只包含：
    - `actor_role`
    - `AttachedReconnectLeaseToken`
  - 不泄露本地 `AttachedReconnectHandle` / `LiveSessionHandle`
  - `AttachViewer` 继续保持 admitted-only

## 为什么这样改

前一刀已经有：

- remote control request envelope
- admission skeleton
- request registry
- forwarding execution skeleton

但 `attach controller` / `reconnect controller` 还停在 admitted-only。这会导致 manager 侧虽然能解释“可以 attach”，但拿不到真正可继续操作的 transport-safe attach result。

这次补的是最小可序列化 attach success contract：

- 不把 runtime-local handle 暴露给远端
- 只把后续可继续用于 release / interrupt / deferred-cancel 的 opaque lease token 升格到 transport boundary

## 额外补的 hardening

本次顺手补了一个 focused regression test：

- 先把 attach request 登记成 `Admitted`
- 再制造 ownership conflict
- 再验证 blocked response 和最终 stored request record 都不会意外保留 `attach_payload`

这个测试锁住了 attach forwarding 从 admitted 到 blocked 的 downgrade 路径，避免后续 manager-side lifecycle 发生“状态变 blocked 但 record 还残留 success payload”的回归。

## 验证

跑过：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
git diff --check
```

以及 focused tests：

```bash
cargo test -p xagents-runtime --lib forward_remote_control_request_executes_attach_controller_and_returns_attach_payload -- --nocapture
cargo test -p xagents-runtime --lib forward_remote_control_request_executes_reconnect_controller_and_returns_attach_payload -- --nocapture
cargo test -p xagents-runtime --lib remote_attach_request_record_downgrades_from_admitted_to_blocked_without_payload -- --nocapture
```
