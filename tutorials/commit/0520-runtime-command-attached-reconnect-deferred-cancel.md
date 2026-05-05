# 背景

前两刀已经把 attached reconnect 的 `release` 和 `interrupt` 接进了 runtime command family，但还缺一类非常关键的控制动作：`deferred-cancel`。它不是立刻终结当前 turn，而是把取消请求排到下一个共享 turn boundary 去消费。

如果这条动作还停在 direct runtime API，那么 command family 就只证明了“能做即时动作”，没有证明“也能做边界延后动作”。这会让后续 transport-neutral control plane 仍然要单独兼容一条旁路。

# 主要目标

- 为 attached reconnect 增加 `deferred-cancel` runtime command
- 继续使用 `AttachedReconnectLeaseToken` 作为 command contract
- 让 command-level availability / dispatch 复用现有 attached reconnect deferred-cancel 语义

# 改动概览

这次改动主要在两个文件：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`

在 `core` 里新增了：

- `RuntimeCommandId::DeferredCancelAttachedReconnect`
- `DeferredCancelAttachedReconnectCommand`
- `RuntimeCommand::deferred_cancel_attached_reconnect(...)`
- `RuntimeCommandOutput::DeferredCancelAttachedReconnect(...)`

这里没有新造一层 session output，而是继续复用 `AttachedReconnectCommandOutput`，因为 deferred-cancel 的 command dispatch 本身只需要确认“哪一份 lease 被成功入队”，真正的取消结果会在后续 boundary drain 后反映到 session 终态上。

在 `runtime` 里补齐了三部分：

- command registry 暴露新的 built-in metadata
- command dispatch 把 lease token target 映射到 `AttachedReconnectAction::DeferredCancel`
- availability inspection 继续对齐既有的 attached reconnect deferred-cancel inspection

这样 attached reconnect 的三类 owner action：

- `release`
- `interrupt`
- `deferred-cancel`

现在都已经能通过同一条 lease-token command path 进入 runtime。

# 关键知识

`interrupt` 和 `deferred-cancel` 虽然都可能导致 session 最终进入 `Cancelled`，但它们的时序语义完全不同：

- `interrupt` 是立刻取消 live session
- `deferred-cancel` 是先排队，等当前 turn 过了共享 boundary 再生效

因此 command output 不应该强行统一成“都返回 `CancelSessionCommandOutput`”。对 deferred-cancel 来说，更合理的是返回 lease echo，表示“这条 lease 对应的 owner 已经成功排入 deferred cancellation path”。真正的最终 session state 应该由原有 runtime/session 观察面去读，而不是在 command 返回值里提前伪造。

# 补充知识

一个很实用的对称性检查方法是：每补一个 command slice，都检查下面四层是否一起动了：

1. `core` 的 command id / input / output / metadata
2. `runtime` 的 registry 和 dispatch
3. command-level availability parity test
4. dispatch success test

如果只改了 1 和 2，没有 3 和 4，很容易留下“能调但 admission 不一致”或者“能 inspect 但 dispatch 走不到成功路径”的半接线状态。

另一个补充点是：`post_turn_command_targets_session(...)` 这种 session scoping helper 也必须同步更新。否则 deferred command 虽然能 dispatch，但可能不会被 runtime 正确视为“属于这个 session 的 boundary command”。

# 验证

这次实际跑过：

```bash
cargo test -p xagents-core --lib runtime_attached_reconnect_deferred_cancel_command_result_round_trips -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_registry_exposes_attached_reconnect_deferred_cancel -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_attached_deferred_cancel_availability -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_attached_reconnect_deferred_cancel -- --nocapture
cargo test -p xagents-runtime --lib
cargo test -p xagents-core --lib
cargo fmt --check
git diff --check
```

# 未覆盖项

这次没有做下面这些事：

- 没有新增 CLI `deferred-cancel-attached-reconnect` 子命令
- 没有引入 remote/bridge transport envelope
- 没有把 post-turn queue 抽成新的 public manager contract
- 没有改 `crates/session` 或 `crates/protocol`
