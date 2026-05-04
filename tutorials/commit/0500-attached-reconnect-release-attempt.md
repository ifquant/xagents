# 0500 attached reconnect release attempt

这次继续沿着 `AttachedReconnectHandle` 的 runtime-only 控制面往前收口，但仍然不改底层 claim 存储，也不改 CLI / bridge / queue 语义。

在这刀之前，release 这条线仍然是一个明显的“旧接口孤岛”：

```rust
release_attach_reconnect_claim(&ReconnectOwnershipClaim) -> bool
```

它能工作，但有两个问题：

1. 调用方要自己拆 `AttachedReconnectHandle` 拿 `claim`
2. 返回只有 `bool`
   - `true` 代表释放成功
   - `false` 代表失败
   - 但失败是因为已经 released、被 reclaim、live generation stale，还是 session 已经 terminalizing/cancelled，调用方还得自己再补 inspection

## 这次补的是什么

新增：

```rust
pub async fn attempt_release_attached_reconnect_handle(
    &self,
    attached_handle: &AttachedReconnectHandle,
) -> Result<AttachedReconnectReleaseAttemptResult>
```

返回：

```rust
AttachedReconnectReleaseAttemptResult::Released
AttachedReconnectReleaseAttemptResult::Blocked(AttachedReconnectHandleInspection)
```

也就是说，这条新 surface 直接站在 `AttachedReconnectHandle` 这一层，不再逼调用方退回到底层 `ReconnectOwnershipClaim`。

## 实现思路

这次没有新设计第二套 release-specific blocked taxonomy。

它完全复用现有：

- `inspect_attached_reconnect_handle(...)`

流程很薄：

1. 先 inspect 当前 attached handle
2. 如果是 `CurrentOwner`
   - 调用现有 raw `release_attach_reconnect_claim(...)`
   - 返回 `Released`
3. 如果不是 `CurrentOwner`
   - 直接把当前 `AttachedReconnectHandleInspection` 作为 `Blocked(...)` 返回

这样 release 这条线就和前几刀的 interrupt/deferred-cancel typed attempts 对齐了：

- success path typed
- blocked path typed
- raw legacy API 保留不动

## 为什么 success 不返回新的 boundary

这里 success 只返回 `Released`，而不是再返回一个 `Released(LiveSessionHandle)` 之类的更复杂形状，是刻意保持窄边界。

原因很简单：

- release 是纯本地 ownership mutation
- 它本身不需要把 session boundary 再打包一次
- 如果调用方要确认后态，可以直接再走 inspection

所以这次成功态只表达“释放成功”，失败态才需要带上 typed blocked boundary。

## 这次锁住的测试

补了 2 类 targeted runtime tests：

1. current-owner release success parity
   - typed attempt release 成功
   - raw release 也仍然成功
   - 两边之后都能观测到 `Released(...)`

2. blocked typed states
   - `Released`
   - `Reclaimed`
   - `StaleLiveGeneration`
   - `Terminalizing`
   - `Cancelled`

这些测试的重点不是证明 raw release 有 bug，而是证明调用方已经不需要再围绕 `bool` 做额外 reinspection 拼装。

## 没做什么

这次刻意没做：

- 不移除 raw `release_attach_reconnect_claim(...)`
- 不改 reconnect ownership registry 结构
- 不改 CLI / core / session / tools / protocol
- 不改 queue / bridge semantics

所以这仍然是一个窄切片：只是把 release 这条最后还停在 `bool` 的 attached-handle 路径，补成和其他 typed attempt surface 一致的调用体验。
