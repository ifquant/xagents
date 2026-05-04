# 0497 attached reconnect handle inspection

这次继续沿着 `AttachedReconnectHandle` 那条 runtime-only 控制面往前推，但只补“看状态”的能力，不扩新的 mutator。

上一刀已经有：

- `interrupt_attached_reconnect_session(...)`
- `cancel_attached_reconnect_after_current_turn(...)`

它们都能工作，但 caller 仍然只有两种办法知道 handle 还是否合法：

1. 直接试着 mutate
2. 再去读 error string

这不够稳定，也不够 typed。

## 这次补的是什么

新增：

```rust
pub async fn inspect_attached_reconnect_handle(
    &self,
    attached_handle: &AttachedReconnectHandle,
) -> Result<AttachedReconnectHandleInspection>
```

以及新的结果枚举：

- `CurrentOwner(AttachedReconnectHandle)`
- `Released(LiveSessionHandle)`
- `Reclaimed(ReconnectOwnershipConflict)`
- `StaleLiveGeneration(LiveSessionHandle)`
- `WaitingForApproval(PendingToolApprovalHandle)`
- `Terminalizing(LiveSessionHandle)`
- `Cancelled(CancelledSessionBoundary)`
- `Completed(PersistedTerminalSessionBoundary)`
- `Failed(PersistedTerminalSessionBoundary)`
- `TimedOut(PersistedTerminalSessionBoundary)`
- `Missing`

## 判断逻辑

这次没有引入新的 registry，也没有改 queue。

判断完全复用现有数据：

1. 先读当前 `SessionControlBoundaryInspection`
2. 如果当前还是 live attached：
   - generation / task 已变 => `StaleLiveGeneration`
   - generation / task 没变，再看 reconnect ownership registry
     - claim_id 还是当前的 => `CurrentOwner`
     - 当前 generation 上已经有别的 claim => `Reclaimed`
     - 当前 generation 上已经没有 claim => `Released`
3. 如果当前不再是 attached live，就直接投影成 boundary：
   - `Terminalizing`
   - `Cancelled`
   - `Completed`
   - `Failed`
   - `TimedOut`
   - `Missing`
   - `WaitingForApproval`

这里特意没有把 queue / bridge 语义带进来。它只是一个 typed inspection seam。

## 为什么 `Released` 和 `Reclaimed` 要分开

这两个对上层 caller 的含义不一样：

- `Released`
  - 当前 live generation 还在
  - 只是这个 claim 已经被显式释放
  - caller 可能可以重新 attach

- `Reclaimed`
  - 当前 live generation 上已经有另一个 claim
  - 当前 handle 不只是“失效”，而是被更新的 owner 取代了

如果把两者都压成一个 stale/error，会让 caller 失去是否要重试 attach 的判断依据。

## 这次锁住的测试

补了 6 条 targeted runtime tests：

1. current owner
2. released claim
3. reclaimed same-generation claim
4. stale live generation
5. terminalizing boundary
6. cancelled boundary

这些测试的目标不是重复验证 mutator，而是保证 inspection 本身已经能表达 caller 真正会遇到的状态分叉。

## 没做什么

这次刻意没做：

- 不改 CLI
- 不改 core / session / tools / protocol
- 不新增 queue command kind
- 不把 reconnect ownership 重新设计成更复杂的 bridge/control-plane 协议

所以它仍然是一个很窄的 runtime-only 邻接切片：先把 `AttachedReconnectHandle` 的 typed state 讲清楚，再让后续 caller 决定要不要 mutate。
