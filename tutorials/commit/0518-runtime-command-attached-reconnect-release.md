# 0518: 用 lease token 把 attached reconnect release 接进 runtime command

这次是上一刀 lease-token foundation 的直接续写。

上一刀只证明了两件事：

- attached reconnect owner 可以投影成一个 opaque lease token
- runtime 可以按这个 lease token 继续 inspect / attempt

但那还只是 runtime 内部桥接，不算真正进入更高层 command family。

所以这次继续推进，把 `release` 这条 attached reconnect 动作正式接进 `RuntimeCommand`。

## 主要目标

新增一条 command-family consumer：

- `release-attached-reconnect`

同时保持一个硬边界：

- 不把本地 `AttachedReconnectHandle` 暴露成 command contract
- 只让 command 输入持有 lease token

## 改动概览

### 1. core 增加 attached reconnect release command contract

落点：

- `crates/core/src/lib.rs`

新增内容：

- `RuntimeCommandId::ReleaseAttachedReconnect`
- `ReleaseAttachedReconnectCommand`
- `AttachedReconnectCommandOutput`
- `RuntimeCommandOutput::ReleaseAttachedReconnect(...)`

command 输入只带：

- `AttachedReconnectLeaseToken`

输出也只回显：

- 同一个 lease token

这说明这条 command 当前只是 owner-release 行为，不去伪造 session 终态或新的运行结果模型。

### 2. runtime 把 attached reconnect target 也做成 handle / lease 双分支

落点：

- `crates/runtime/src/lib.rs`

这次不是直接在 dispatch 里 special-case 一条 release helper，而是把 same-process control family 再收口一步：

- `AttachedReconnectControlTarget::Handle(...)`
- `AttachedReconnectControlTarget::Lease(...)`

然后：

- availability inspection
- action attempt

都能统一吃这两种 target。

这样 runtime command 只是 attached reconnect lease 分支的一个 consumer，而不是额外长出的第二条 release 行为链。

### 3. dispatch 复用现有 attached reconnect 语义

真正 dispatch 时，依旧复用：

- `inspect_attached_reconnect_action_availability(...)`
- `attempt_attached_reconnect_lease_action(...)`
- `attempt_attached_reconnect_action(...)`

所以：

- blocked semantics 还是原来的 typed boundary
- released success 还是原来的 release 成功条件

这次改的是入口，不是状态机。

## 为什么这次只做 release

因为 `interrupt` 和 `deferred cancel` 还要携带 reason，而且它们会直接进入 cancel / boundary queue 行为。

`release` 更适合作为第一条 attached reconnect command：

- 输入最小
- 语义单纯
- 容易验证 parity

先把这条线打通，再决定是否把 `interrupt` / `deferred cancel` 也同样抬上去，会更稳。

## 关键知识

### 1. command family 扩展不等于“把所有 direct API 原样包一层”

如果只是机械包装 direct API，最后通常会出现：

- 一套 direct helper
- 一套 command helper
- 一套 transport helper

三套入口，三套语义漂移风险。

这次更重要的点在于：

- attached reconnect target 被统一成 handle/lease 双分支
- command 只是这个统一 target 的上层 consumer

这才是真的在收口。

### 2. 对 transport-neutral contract，opaque lease 往往比 full state payload 更稳

`AttachedReconnectHandle` 里真正敏感的是：

- owner claim
- live generation
- 当前本地 runtime 假设

如果把整个 handle 直接抬成 command 输入，以后 remote manager 一旦改 ownership 细节，command contract 也会被绑死。

lease token 至少把 contract 压回到了“谁拥有这次 attach”的最低身份层。

## 补充知识

### 1. 做 command-family slice 时，最好补 availability parity test

只测 dispatch success 不够，因为很多问题会先出在：

- availability 判断
- blocked classification

所以这次补了一条 command-level availability parity：

- `release-attached-reconnect` command 的 availability
- 必须和 direct attached reconnect release availability 一致

### 2. release command 的 output 不一定要长成 session handle

一个常见误区是：

- runtime command 的输出必须都统一成某种 session result

其实不对。更合理的是：

- 输出应该匹配动作本身真正产生的业务结果

对 release 来说，最真实的结果就是：

- 哪个 lease 被成功释放了

而不是伪造一个并不存在的 session completion 语义。

## 验证

```bash
cargo test -p xagents-core --lib runtime_pending_tool_approval_commands_use_control_request_metadata -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_registry_exposes_pending_tool_approval_commands -- --nocapture
cargo test -p xagents-runtime --lib runtime_command_availability_matches_attached_release_availability -- --nocapture
cargo test -p xagents-runtime --lib dispatch_command_executes_attached_reconnect_release -- --nocapture
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 未覆盖项

- 还没有把 attached reconnect `interrupt` / `deferred cancel` 接进 runtime command
- 还没有把 lease-token command 接进 CLI
- 还没有开始 remote manager / transport envelope
