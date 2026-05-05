# 背景

前一轮已经把 attached reconnect 的 `release` 动作接进了 runtime command family，但这还不够说明 lease token 真的能承载 session-control command。`release` 只影响 owner claim，自身不触发 session state 终结；如果想证明这条 command 路径已经能承接更贴近真实运行时的控制动作，就需要把 `interrupt` 也接上来。

# 主要目标

- 为 attached reconnect 增加 `interrupt` runtime command
- 继续使用 `AttachedReconnectLeaseToken` 作为 command contract
- 让 command dispatch、availability inspection、same-process control family 仍然只保留一套语义

# 改动概览

这次改动主要在两个文件：

- `crates/core/src/lib.rs`
- `crates/runtime/src/lib.rs`

在 `core` 里新增了：

- `RuntimeCommandId::InterruptAttachedReconnect`
- `InterruptAttachedReconnectCommand`
- `RuntimeCommand::interrupt_attached_reconnect(...)`
- `RuntimeCommandOutput::InterruptAttachedReconnect(...)`

在 `runtime` 里新增了对应的 command registry / dispatch 路径，把它映射到现有的 attached reconnect action：

- target 继续走 `AttachedReconnectControlTarget::Lease`
- action 走 `AttachedReconnectAction::Interrupt { reason }`
- dispatch success 后返回 `CancelSessionCommandOutput`

这样 attached reconnect 的 `release` 和 `interrupt` 已经都能走同一条 lease-token command path。

# 关键知识

这里故意没有把 `AttachedReconnectHandle` 放进 command contract。原因是 handle 是 runtime 进程内对象，天然带有 same-process 假设；一旦把它放到 command 输入里，后面做 transport / remote control plane 时就会被迫兼容一个不该对外暴露的本地句柄。

`AttachedReconnectLeaseToken` 的作用就是把“当前 attached owner 身份”压成一个可序列化、可转发、但仍然受 generation/claim 约束的标识。这样 runtime 仍然能在收到 command 时回到同一套 attached reconnect state machine 上做校验，而不会平行长出第二套 command 专用逻辑。

# 补充知识

一个实用经验是：当 command family 逐步扩张时，测试里要把 registry 数量和 metadata 一起锁住，而不是只测 dispatch 成功。这样可以避免出现“动作已经能调用，但 command registry 根本没公开它”的半接线状态。

另一个经验是：如果一个新 command 最终返回的仍是现有输出类型，例如这里继续返回 `CancelSessionCommandOutput`，优先复用已有 output，而不是为了“每个 command 都独立”再造一层重复结构。关键在于 command id 和 dispatch metadata 已经能区分语义，不需要再复制同构输出。

# 验证

这次实际跑过：

```bash
cargo test -p xagents-core --lib runtime_attached_reconnect_interrupt_command_result_round_trips -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_attached_interrupt_availability -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_attached_reconnect_interrupt -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_registry_exposes_pending_tool_approval_commands -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

# 未覆盖项

这次没有做下面这些事：

- 没有新增 CLI `interrupt-attached-reconnect` 子命令
- 没有引入 remote/bridge transport command envelope
- 没有把 attached reconnect 的 `deferred-cancel` 也一起抬成 command
- 没有改 `crates/session` 或 `crates/protocol`
