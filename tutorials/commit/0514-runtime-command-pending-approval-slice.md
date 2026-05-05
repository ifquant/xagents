# 0514: 把 pending approval 接进 runtime command family

这次是 Phase 36 的第一刀实现，不碰 CLI，也不碰 transport/remote。

## 目标

把已经成熟的 pending approval same-process control 面，接进 `RuntimeCommand`，让 runtime command 不再只有一条 `cancel-session` 竖切片。

这次新增的是：

- `ApprovePendingToolApproval`
- `DenyPendingToolApproval`

同时补上 command-level：

- availability inspection
- typed blocked dispatch error

## 为什么这样切

当前仓库里已经有三层能力：

1. direct approve / deny API
2. pending approval action availability / attempt
3. top-level same-process control family

所以这刀不应该再造第四套 approval 语义。  
正确做法是让 runtime command 变成最薄的一层 consumer，直接复用既有 same-process control inspection / attempt。

## 这次的关键边界

### 1. 不把 runtime handle 抬成 core contract

`PendingToolApprovalHandle` 是 runtime 内部句柄，不应该直接出现在 `xagents-core` 的 `RuntimeCommand` 输入里。

所以这次在 core 里引入的是一个更窄的 target：

- `session_id`
- `task_id`
- `pending_approval`

这让 runtime command 可以安全序列化，也不会把本地句柄语义误承诺成后续 transport contract。

### 2. approve / deny 走现有 same-process control family

runtime 侧不是直接调 raw helper，而是把 command 映射成现有：

- `SameProcessControlActionTarget::PendingToolApproval`

然后复用现有：

- availability inspection
- action attempt
- blocked semantics

这样 pending approval command 不会长出第二套 state machine。

### 3. `cancel-session` 保持旧语义

这次中途审查发现一个真实风险：

- 如果把新的 pre-dispatch blocked gate 一刀切套到所有 runtime commands，
- `cancel-session` 会从原来的“已 cancelled 仍幂等返回”漂移成“先 blocked 再报错”。

所以最后的实现是：

- pending approval commands 走新的 blocked admission
- `cancel-session` 保持原来的 direct cancel resolution 路径

并补了 `dispatch_cancel_command_remains_idempotent_for_cancelled_session` 回归测试锁住这条边界。

## 代码落点

- `crates/core/src/lib.rs`
  - 扩 runtime command id / metadata / output
  - 新增 pending approval runtime command target
- `crates/runtime/src/lib.rs`
  - 注册新的 built-in runtime commands
  - 新增 command-level availability inspection
  - 新增 typed blocked dispatch error
  - 将 pending approval runtime commands 映射到 same-process control family

## 测试覆盖

这次至少锁住了四类东西：

1. core metadata / serde
2. approve / deny command availability parity
3. pending approval approve command dispatch success
4. blocked dispatch case

另外补了一条 review-fix 回归：

5. `dispatch cancel` 在已 cancelled session 上仍然幂等

## 验证

```bash
cargo test -p xagents-core --lib runtime_
cargo test -p xagents-runtime --lib runtime_command -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_pending_tool_approval_approve -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_returns_typed_blocked_error_for_pending_tool_approval -- --nocapture
cargo test -p xagents-runtime --lib dispatch_cancel_command_remains_idempotent_for_cancelled_session -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 这次没做什么

- 没有改 CLI approve / deny 子命令
- 没有把 attached reconnect 也接进 runtime command
- 没有改 `session` 持久化 contract
- 没有做 websocket / remote / bridge control plane

这次只是把 Phase 36 的第一组真实 control actions 接进 runtime command family。
