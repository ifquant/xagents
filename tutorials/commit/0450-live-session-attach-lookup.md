# 0450: live session same-process attach lookup

本次提交实现 `Phase 26` 的最小安全切片：不是做 CLI attach/reconnect，也不是做 bridge/remote control plane，而是在 `runtime` 库里补一个同进程内的 live attach lookup。

对应提交关注点：

- 只在 `crates/runtime` 增加一个薄 public API，让调用方已知 `session_id` 时，可以重新拿回当前 attachable 的 `LiveSessionHandle`
- 只返回当前 generation 的 live handle
- cancelled / terminalizing entry 不可 attach
- 继续复用 Phase 20 已经落地的 generation fence
- README / 主线计划明确写清：这仍然不是 CLI attach/reconnect

## 为什么要先做这个小切片

`claude-code-best` 后续主线里，真正复杂的是 attach/reconnect control plane：

- 谁可以重新接管 live ownership
- attach 之后旧 handle 怎么失效
- CLI 是否要持有临时 live control 语义
- 是否需要跨进程 bridge / remote reconnect

这些都不是一个“小补丁”能安全定下来的。

但在 `xagents` 当前 runtime 已经有这些基础能力：

- `LiveSessionHandle` 已公开
- start-live API 已返回显式 live handle
- live registry 已有 generation lease
- stale handle interrupt 已经被 generation fence 拦住
- cancelled / terminalizing boundary 已经进入 live session 状态机

所以最小下一步不是直接做 CLI control plane，而是补一个更薄的库 API：

- 如果调用方还在同一进程里
- 只剩一个 `session_id`
- 想重新找回“当前可附着的 live generation”

那 runtime 应该能直接回答这个问题，而不是逼调用方自己碰内部 registry。

## 这次具体改了什么

### 1. 新增同进程 attach lookup

在 `AgentRuntime` 上新增：

```rust
pub fn attach_live_session(&self, session_id: &SessionId) -> Option<LiveSessionHandle>
```

这个 API 的职责非常窄：

- 输入：`session_id`
- 输出：当前仍然 attachable 的 `LiveSessionHandle`
- 如果当前 live entry 不可附着，则返回 `None`

它不是异步 API，因为它只是读 runtime 进程内的 live registry，不涉及 store、CLI、协议或远端通信。

### 2. attachable 的判断规则

这次没有引入新的状态机，只复用已有 live state：

- `cancelled == true` 时，不可 attach
- `terminalizing == true` 时，不可 attach
- 否则返回当前 registry 里的最新 generation handle

这正好对应这次用户要求里的边界：

- 不返回 terminalizing entry
- 不返回 cancelled entry

### 3. generation fence 不变

attach lookup 返回的是一个新的 `LiveSessionHandle` 值，但它带的仍然是当前 generation。

所以后续它走：

```rust
interrupt_live_session(...)
```

时，还是会命中已有的 generation 检查。

这意味着：

- 新 attach 到的 handle 可以中断当前 generation
- 老 attach handle 如果所属 generation 已经过期，就会变 stale
- stale handle 不能误杀新的 live generation

也就是说，这次不是新发明一套 attach ownership，而是让外部调用方能安全地重新拿回现有 ownership。

## 为什么不顺手做 CLI attach/reconnect

因为这两件事在语义上比 same-process lookup 重很多。

### CLI attach/reconnect 需要新的控制面决策

CLI 一旦支持 attach/reconnect，就必须决定：

- attach 是不是 admission-controlled
- 同一 session 是否允许多个操作方同时 attach
- attach 后旧控制方是否还能 interrupt
- CLI 重启后 attach 是否需要 persisted bridge state

这些都不是 runtime 内部一个 `Option<LiveSessionHandle>` 能回答的。

### 跨进程 / 远端 reconnect 还需要协议语义

一旦出了同一进程边界，就要定义：

- 如何定位 live runtime
- 如何认证这次 reconnect
- handle identity 怎么传输
- generation 如何映射到协议层

所以 README 和主线计划这次都要明确：

- 已支持 same-process attach lookup
- 未支持 CLI attach/reconnect
- 未支持 bridge/remote reconnect protocol

## 测试覆盖

这次新增的回归测试刚好对应四个最小行为：

1. `attach_live_session(...)` 会返回当前 live generation handle
2. terminalizing / cancelled entry 返回 `None`
3. attach 回来的 handle 可以中断当前 generation
4. 同一 `session_id` 上新 generation 注册后，旧 attach handle 会变 stale

这里最重要的是最后一条。

如果没有这条，attach lookup 很容易退化成“只是把 registry 当前值暴露出来”，但没有证明旧 handle 真会因为 generation 变化而失效。那就没有真正守住 Phase 20 的 ownership fence。

## 这一步落地后的边界

现在 runtime live control 的层次是：

- `start_task_live*`：启动 live run，并立刻拿到第一份 handle
- `attach_live_session(...)`：同进程里按 `session_id` 重新 lookup 当前 attachable handle
- `interrupt_live_session(...)`：按 generation 中断当前 live generation

仍然没有做的是：

- CLI attach/reconnect
- bridge live control protocol
- 跨进程 attach admission / ownership handoff

所以这次提交的定位很明确：

- 它补的是 runtime 内部“按 session id 重新拿回当前 live handle”的缺口
- 不是在宣称 `xagents` 已经有完整 live session control plane
