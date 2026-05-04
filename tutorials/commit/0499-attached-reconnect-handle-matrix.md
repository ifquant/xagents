# 0499 attached reconnect handle matrix

这次继续沿着 `AttachedReconnectHandle` 这条 runtime-only 控制面往前收口，但仍然不改 CLI、不改 bridge，也不改 queue/claim 语义。

上一刀已经有两层能力：

1. `inspect_attached_reconnect_handle(...)`
   - 看当前 handle 是 `CurrentOwner / Released / Reclaimed / StaleLiveGeneration / ...`

2. attached-reconnect typed attempts
   - `attempt_interrupt_attached_reconnect_session(...)`
   - `attempt_cancel_attached_reconnect_after_current_turn(...)`

但如果调用方既想知道：

- 当前 control-request 视图是什么
- 当前 attached-handle boundary 又是什么

还是得自己 fan-out 两次：

1. `inspect_control_request(...)`
2. `inspect_attached_reconnect_handle(...)`

这样会带来和之前 matrix API 一样的问题：两次 await 之间可能已经发生状态变化。

## 这次补的是什么

新增：

```rust
pub async fn inspect_attached_reconnect_handle_matrix(
    &self,
    handle: &AttachedReconnectHandle,
) -> Result<AttachedReconnectHandleInspectionMatrix>
```

返回：

```rust
pub struct AttachedReconnectHandleInspectionMatrix {
    pub request: Option<ControlRequestRecord>,
    pub boundary: AttachedReconnectHandleInspection,
}
```

也就是：

- `request`
  - 当前 session 的 control-request 投影
- `boundary`
  - 当前这个 attached handle 自己的 typed boundary

## 为什么这次要动 `SessionControlObservation`

之前 plain `inspect_attached_reconnect_handle(...)` 的实现虽然 typed，但它会：

1. 先读一次 `observe_session_control(...)`
2. 再单独读一次 reconnect ownership registry

这对普通 inspection 问题不大，但对 matrix 来说不够严谨。matrix 的目标就是“单次 observation”，不能在 hook 释放后再偷读一次当前 ownership。

所以这次把：

- `reconnect_ownership: Option<ReconnectOwnershipState>`

也收进了 `SessionControlObservation`，然后让：

- `inspect_attached_reconnect_handle(...)`
- `inspect_attached_reconnect_handle_matrix(...)`

都走同一个：

```rust
attached_reconnect_handle_inspection_from_observation(...)
```

这样 attached-handle boundary 和 control-request request 就都来自同一次 observation。

## 这次锁住的测试

补了 5 条 targeted runtime tests：

1. current owner + no request
2. waiting-for-approval + current tool-approval request
3. released / reclaimed / stale 三种 attached-handle blocked state
4. cancelled boundary + resolved session-cancel request
5. matrix observation hook 下，先观测到 `CurrentOwner`，再释放 claim；matrix 仍保持同一次 observation 的 `CurrentOwner` 结果

最后一条尤其关键，它直接锁住了“不要在 matrix 返回前再额外读一遍 ownership registry”。

## 没做什么

这次刻意没做：

- 不改 CLI
- 不改 core / session / tools / protocol
- 不改 queue
- 不改 reconnect claim 语义
- 不做 remote/bridge control plane 扩展

所以这仍然是一个窄切片：只是把 attached-reconnect 的 request + boundary 观察收成一个 single-observation matrix surface。
