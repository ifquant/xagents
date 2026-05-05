# 0515: runtime command family hardening

这次不是继续扩新 command，而是把刚落下来的 Phase 36 首刀补成更稳的覆盖面。

## 这次为什么要补

上一提交已经把 pending approval 接进了 runtime command family，但测试面还偏在：

- `approve` 成功路径
- pending approval availability parity

这会留下两个盲区：

1. `deny` 这条 runtime command 只是“理论上对称”，没有真正跑过成功路径。
2. 新增的 command-level availability inspection 还没有证明它和既有 `cancel-session` / session-control availability 真正同构。

所以这次 follow-up 只补这两个盲区，不改生产行为。

## 这次补了什么

都在 `crates/runtime/src/lib.rs` 里：

1. 新增 `dispatch_command_executes_pending_tool_approval_deny`
   - 锁住 `RuntimeCommand::DenyPendingToolApproval` 的真实成功路径
   - 同时确认 deny 后的 runtime 终态仍然是现有语义：`Failed`
   - 最终输出仍然沿用现有 deny 边界：`tool denied: ...`

2. 新增 `runtime_command_availability_matches_session_cancel_availability_when_available`
   - 证明 command-level availability inspection 在 `cancel-session` 的可执行场景下，会投影成和既有 session-control availability 完全一致的结果

3. 新增 `runtime_command_availability_matches_session_cancel_availability_when_completed`
   - 证明 command-level availability inspection 在已完成 session 上，也能和既有 session-control blocked/terminal 语义保持一致

## 为什么这次没改生产代码

因为这轮补洞查出来的偏差只是测试预期：

- deny command 的最终状态不是 `Cancelled`
- 而是现有系统一直保持的 `Failed`

这不是实现错误，而是测试一开始把 deny 想成了另一类控制动作。  
修正预期后，当前行为本身是自洽的，所以不需要动实现。

## 验证

```bash
cargo test -p xagents-runtime --lib dispatch_command_executes_pending_tool_approval_deny -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_session_cancel_availability_when_available -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_session_cancel_availability_when_completed -- --nocapture
cargo fmt --check
git diff --check
```

## 这次没做什么

- 没有新增任何新的 runtime command
- 没有改 CLI
- 没有改 `core` / `session`
- 没有碰 transport / remote control plane

这次只是把已有 runtime command family 的覆盖面补齐，避免它只在 `approve` 那一半看起来成立。
