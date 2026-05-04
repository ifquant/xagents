# 0498 attached reconnect typed attempts

这次继续沿着 `AttachedReconnectHandle` 的 runtime-only 控制面往前推，但仍然不扩桥接协议，也不改现有 queue 语义。

上一刀已经有了：

- `inspect_attached_reconnect_handle(...)`

它能告诉 caller 这个 handle 现在是：

- `CurrentOwner`
- `Released`
- `Reclaimed`
- `StaleLiveGeneration`
- 或者已经掉到 `Terminalizing / Cancelled / Completed / Failed / TimedOut / Missing`

但 caller 还得自己写一层：

1. 先 inspect
2. 再决定是否调用 mutator

这次补的是这层很薄但很重要的 runtime API。

## 新增了什么

新增两个 typed attempt surface：

```rust
pub async fn attempt_interrupt_attached_reconnect_session(...)
pub async fn attempt_cancel_attached_reconnect_after_current_turn(...)
```

它们都遵循同一个模式：

1. 先调用 `inspect_attached_reconnect_handle(...)`
2. 如果是 `CurrentOwner`
   - interrupt attempt 进入现有 `interrupt_attached_reconnect_session(...)`
   - deferred-cancel attempt 进入现有 `cancel_attached_reconnect_after_current_turn(...)`
3. 如果不是 `CurrentOwner`
   - 不再返回 stringly-typed error
   - 直接返回 typed blocked result

## 返回值怎么设计

interrupt attempt：

```rust
AttachedReconnectInterruptAttemptResult::Interrupted(SessionHandle)
AttachedReconnectInterruptAttemptResult::Blocked(AttachedReconnectHandleInspection)
```

deferred-cancel attempt：

```rust
AttachedReconnectDeferredCancelAttemptResult::Queued
AttachedReconnectDeferredCancelAttemptResult::Blocked(AttachedReconnectHandleInspection)
```

这里故意没有重新发明第二套 blocked taxonomy，而是直接复用 inspection enum。

这样好处很明确：

- caller 不需要再解析 error string
- caller 也不需要自己先 inspect 再 mutate
- runtime 内部仍然只有一套 attached-handle 状态语言

## 为什么现有 immediate APIs 不改

这次的目标不是替换旧 API，而是补一个更适合调用方直接消费的 typed attempt surface。

所以：

- `interrupt_attached_reconnect_session(...)` 继续保留
- `cancel_attached_reconnect_after_current_turn(...)` 继续保留

这样现有调用点不会被强迫迁移；新的调用点可以直接用 attempt API。

## 这次锁住的测试

补了 4 类 targeted runtime tests：

1. current owner interrupt attempt success
   - 和现有 direct interrupt 行为保持同类结果

2. current owner deferred-cancel attempt success
   - 和现有 direct deferred-cancel 行为保持同类结果

3. interrupt attempt blocked states
   - `Released`
   - `Reclaimed`
   - `StaleLiveGeneration`
   - `Terminalizing`
   - `Cancelled`

4. deferred-cancel attempt blocked states
   - `Released`
   - `Reclaimed`
   - `StaleLiveGeneration`
   - `Terminalizing`
   - `Cancelled`

这些测试的重点不是重复验证底层 mutator，而是锁定“attempt 层不再把 blocked path 退回 string error”。

## 没做什么

这次刻意没做：

- 不改 CLI
- 不改 core / session / tools / protocol
- 不改 queue ownership
- 不做 bridge / remote control-plane 重设计

所以它仍然是一个很窄的 runtime-only 邻接切片：把 inspection 和 mutator 之间补上一层 typed attempt，而不是扩大语义边界。
