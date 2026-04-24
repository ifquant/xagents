# 0476: runtime command cancel 竖切片

这次提交实现了 Phase 33 的第一条真正代码切片：不给 command abstraction 先铺一大套通用框架，而是先让一个真实 runtime control 命令跑通。

## 为什么先做这一刀

前一轮重排主计划后，Phase 33 的目标已经很明确：

- 先补 `command as runtime node` 的最小基础层
- 不再让命令只能作为 clap 子命令存在
- 但也不要顺手把 slash commands、plugin loader、remote filtering、UI command picker 一起拉进来

如果这一步只写 metadata、schema 或 README，而没有真实命令通过 runtime 执行，那它仍然只是文档层设计，不算主线能力。

所以这次刻意只选了一个最小但真实的 vertical slice：

- 现有行为已经存在
- CLI 也已经有外部入口
- 语义足够清楚

最合适的就是 `cancel-session`。

## 这次具体改了什么

### 1. `core` 增加最小 runtime command contract

在 `crates/core/src/lib.rs` 里新增了一组非常小的 typed contract：

- `RuntimeCommandId`
- `RuntimeCommandKind`
- `RuntimeCommandScope`
- `RuntimeCommandAvailability`
- `RuntimeCommandMetadata`
- `RuntimeCommand`
- `RuntimeCommandOutput`
- `RuntimeCommandResult`

这里故意只保留本轮真正需要的一等信息：

- command id / name
- kind / category
- `immediate`
- `user_invocable`
- availability / scope
- 一个内建命令所需的 typed input / output / result

没有提前塞：

- transport 层字段
- remote filter 规则
- slash/UI 展示配置
- plugin discovery

原因很简单：这些东西现在都还没有真实 runtime consumer，先塞进去只会把 contract 做胖。

### 2. 先只定义一个 built-in command：`cancel-session`

这次没有做通用 command 参数容器，而是直接用一个 typed 命令载荷：

- `CancelSessionCommand`
- `CancelSessionCommandOutput`

这样可以直接证明一件事：

不是“未来也许可以支持 command”，而是“现在 runtime 已经可以执行一个 typed command”。

### 3. `runtime` 增加最小 registry / dispatch surface

在 `crates/runtime/src/lib.rs` 里新增：

- `RuntimeCommandRegistry`
- `AgentRuntime::command_registry()`
- `AgentRuntime::dispatch_command(...)`

这层实现也刻意保持很薄：

- registry 目前只注册一个 built-in command
- dispatch 目前只 match 一个 command variant
- 实际执行仍复用已经存在的 `cancel_session(...)`

这点很重要。

Phase 33 的目标不是重写 cancel 逻辑，而是给它增加一层“command 能通过 runtime 调度”的中间层。也就是说，这次新增的是 command runtime insertion point，不是第二套 cancel 实现。

### 4. CLI `cancel` 改为走 command dispatch

`crates/cli/src/main.rs` 里的 `cancel` subcommand 仍保持：

- `cancel <session-id>`
- `--reason`

这些 clap 入口和 UX 都没有变。

变化只在内部路由：

- 以前：CLI 直接调 `runtime.cancel_session(...)`
- 现在：CLI 先构造 `RuntimeCommand::cancel_session(...)`，再调 `runtime.dispatch_command(...)`

这意味着 Phase 33 的第一条竖切片已经真正打通：

- core contract
- runtime registry
- runtime dispatch
- built-in command
- CLI routing

而不是只停在其中某一层。

### 5. 顺手补了一处 CLI 测试夹具对齐

`crates/cli/src/main.rs` 里有一个现有的 resumed pending-approval 测试夹具，之前直接手写 `PendingToolApproval`。

这次在同文件内新增 runtime command 相关测试后，也一起把这个旧夹具显式补成：

- `request_id: None`

它不是新的命令行为，而是让这个现有 CLI 测试夹具和当前 `xagents-core::PendingToolApproval` 结构保持一致，避免本次竖切片在同文件内留下一个“为什么这里少了字段”的隐性编译/维护噪音。

## 为什么这次到这里就收

这次有意没有继续做：

- `approve` / `deny` command 化
- pending approval command family
- control request skeleton
- remote command filtering
- command palette / slash command
- plugin/skill command loader

原因不是这些不重要，而是它们属于后续 phase：

- `approve` / `deny` 再往前走，会立刻碰到 Phase 34 的 control request foundation
- stop hook / orchestration hook 又是 Phase 35 的主题

如果这次顺手一起做，就会重新把主线边界打散。

## 测试锁了什么

这次补的是 targeted tests，而不是再堆一层大而全端到端：

- `core`：锁住 cancel command metadata 和 command result round-trip
- `runtime`：锁住 built-in registry 暴露 cancel metadata，以及 dispatch 确实能执行 cancel
- `cli`：锁住 `cancel` 子命令构造 runtime command 的 adapter，以及 command output 仍复用既有 session handle 输出格式；同时保持现有 resumed pending-approval 测试夹具与当前 core shape 对齐

这样既能证明竖切片真的贯通，也不会因为 Phase 33 第一刀就把验证成本拉得过大。

## 这一步带来的主线意义

到这一步为止，`xagents` 已经不再只有：

- clap subcommand
- runtime helper API

两层分离的控制面。

现在中间已经多了一层最小但真实存在的 runtime command abstraction。后续如果继续推进：

- 更多 built-in command
- control request foundation
- orchestration hook

就可以沿着这条中间层往下长，而不是继续把所有控制能力都直接绑死在 CLI 分支上。
