# 0504 Attached Reconnect Action Race Hardening

这次提交修的是 unified attached reconnect action attempt 的一个边界不一致问题。

在前一轮里，runtime 已经有了统一入口：

- `attempt_attached_reconnect_action(...)`

也已经有了 typed inspection / matrix / availability。但真正执行 action 时，内部仍然是：

1. 先 `inspect_attached_reconnect_handle(...)`
2. 如果看到 `CurrentOwner`
3. 直接调用底层 mutator

这意味着如果 state 在第 1 步和第 3 步之间变化：

- `Interrupt`
- `DeferredCancel`

这两条路径仍然可能把 direct mutator 的字符串错误透给调用方。只有 `Release` 之前已经补过一次 review-fix，会在 raw release 失败后 re-inspect 并返回 typed blocked state。

这次做的就是把同样的 hardening 套到 unified action 里的另外两条路径上：

- `Interrupt`
- `DeferredCancel`

实现思路保持最小：

- inspection 先照旧拿到 `CurrentOwner`
- 测试态下允许 hook 在 inspection 之后主动制造 race
- 再调用现有 direct mutator
- 如果 mutator 成功，行为完全不变
- 如果 mutator 失败，立刻重新执行一次 `inspect_attached_reconnect_handle(...)`
- 如果 reinspection 已经变成 `Released / Reclaimed / StaleLiveGeneration / Terminalizing / Cancelled ...` 之一，就返回 typed `Blocked(...)`
- 只有在 reinspection 仍然还是 `CurrentOwner` 的时候，才保留原始错误

这样收口之后，unified action attempt 的三条 action 现在在 race window 上更一致了：

- `Release` 失败会 re-inspect
- `Interrupt` 失败也会 re-inspect
- `DeferredCancel` 失败也会 re-inspect

本次还把原来只服务 release 的 test hook 泛化成 attached reconnect action attempt hook，方便稳定复现：

- inspection 已看到 `CurrentOwner`
- 但 direct mutator 执行前，claim 被释放
- 或被同 generation 的新 claim 抢走

新增的 targeted regression tests 直接锁了两种窗口：

1. `Interrupt`
   - inspection 后 claim 被 release
   - 最终返回 `Blocked(Released(...))`

2. `DeferredCancel`
   - inspection 后 claim 被同 generation 新 owner 抢走
   - 最终返回 `Blocked(Reclaimed(...))`

这一步没有改：

- steady-state success path
- queue 行为
- claim storage
- CLI / core / session / tools / protocol

验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
