# 0501 Attached Reconnect Release Attempt Review Fix

本次提交修的是一个真实 review 问题：`attempt_release_attached_reconnect_handle(...)` 先做 typed inspection，确认 `AttachedReconnectHandle` 还是 `CurrentOwner`，然后再调用 raw `release_attach_reconnect_claim(...)`。如果 ownership 正好在这两步之间变化，旧实现只靠 `debug_assert!` 假设 raw release 一定成功；debug 构建会炸，release 构建则可能把失败误报成 `Released`。

这次修复保持范围很窄，只改 `runtime`：

- `attempt_release_attached_reconnect_handle(...)` 在 `CurrentOwner` 路径上，如果 raw release 成功，仍然返回 typed success `Released`
- 如果 raw release 失败，不再假定成功，而是立刻重新执行一次 `inspect_attached_reconnect_handle(...)`
- 调用方因此会拿到现有的 typed blocked 结果，例如 `Released`、`Reclaimed`、`StaleLiveGeneration`、`Terminalizing`、`Cancelled` 等，而不是靠错误字符串或假成功推断

为了把这条 race window 变成可重复回归测试，本次还补了一个 test-only hook。测试在 release attempt 完成 inspection 之后、raw release 之前，主动把当前 claim 替换成同 generation 的新 claim。这样就能稳定复现“inspection 看到 `CurrentOwner`，但 raw release 已经失效”的窗口，并断言 attempt API 最终返回 `Blocked(Reclaimed(...))`，而不是 `Released`。

这一步没有改：

- raw `release_attach_reconnect_claim(&ReconnectOwnershipClaim) -> bool` 的语义
- CLI / session / core / tools / protocol
- queue、claim storage 或 bridge 设计

验证命令：

```bash
cargo test -p xagents-runtime --lib
cargo fmt --check
```
