# 0502 Attached Reconnect Unified Action Attempt

这次提交把 `AttachedReconnectHandle` 的三个 typed attempt API 收到一个统一的 runtime-only action surface 下面：

- `Interrupt { reason }`
- `DeferredCancel { reason }`
- `Release`

之前 runtime 已经分别有：

- `attempt_interrupt_attached_reconnect_session(...)`
- `attempt_cancel_attached_reconnect_after_current_turn(...)`
- `attempt_release_attached_reconnect_handle(...)`

它们都已经是 typed attempt API，但调用方仍然要先决定“该调哪一个入口”。这次补的是一个更薄、更统一的分派层，而不是新语义：

- 新增 `AttachedReconnectAction`
- 新增 `AttachedReconnectActionAttemptResult`
- 新增单入口 `attempt_attached_reconnect_action(...)`

内部行为保持不变：

- 仍然先做一次 `inspect_attached_reconnect_handle(...)`
- 只有 `CurrentOwner` 才进入现有 interrupt / deferred-cancel / release workflow
- 其他状态继续返回 typed `Blocked(...)`
- release 的 race-window review fix 也完整沿用，没有被统一入口绕开

原来的三个 attempt 方法没有删，只是退成薄 wrapper。这样现有调用方不用立刻迁移，但新的 runtime-only caller 可以直接走统一 action entrypoint，不再手动挑三个不同方法。

这一步故意没做：

- 不改 immediate mutator API
- 不改 deferred queue 行为
- 不改 reconnect claim storage
- 不碰 CLI / core / session / tools / protocol
- 不引入 transport / bridge 层 action surface

本次新增的 targeted tests 主要锁两件事：

1. dispatch parity
   - unified action entrypoint 在 interrupt / deferred-cancel / release 三条 success path 上，与现有 wrapper 行为一致

2. blocked-state parity
   - 对同一个 blocked handle，unified entrypoint 与现有 wrapper 都会返回相同的 typed blocked result，而不是产生新的 error-string 风格差异

验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
