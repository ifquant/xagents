# 0451: live session attach admission visibility

本次提交继续推进 `Phase 26`，但仍然坚持做最小安全切片：不是 CLI attach/reconnect，也不是 bridge protocol，而是把 runtime 进程内已经存在的 live attach admission 状态显式暴露出来。

上一提交 `0450` 已经做了：

- same-process `attach_live_session(...)`
- 只有当前 generation 可 attach
- cancelled / terminalizing 返回 `None`
- generation fence 继续保护 stale handle

这次要补的是下一层可见性：

- 调用方不仅想知道“能不能 attach”
- 还想知道“为什么不能 attach”

所以这次的目标不是改 interrupt 语义，而是把 attach admission typed 化。

## 为什么 `Option<LiveSessionHandle>` 不够

`Option` 作为便利 API 很好用，但它会把几种不同状态全部压扁成同一个 `None`：

- 这个 `session_id` 当前根本不 live
- live entry 已经 cancelled
- live entry 正在 terminalizing

这三种情况在控制面前置设计里差别很大。

比如后续如果真要做 attach/reconnect control plane：

- `NotLive` 可能意味着 attach 请求应该直接失败
- `Cancelled` 可能意味着“可以看见最后那个 live generation，但已经不允许接管”
- `Terminalizing` 可能意味着“当前处于收尾窗口，不应该再接受新的 attach”

如果 runtime 现在把这些状态都压成 `None`，后面的控制面设计就会缺少最基本的事实边界。

所以这一步的价值是：

- 先把 runtime 内部已有状态说清楚
- 但仍然不急着把它扩成 CLI / bridge 语义

## 这次新增的 public runtime API

这次新增了一个 public typed 结果枚举，名字是：

```rust
LiveSessionAttachResult
```

它会明确返回：

- `Attached(LiveSessionHandle)`
- `NotLive`
- `Cancelled { task_id, generation }`
- `Terminalizing { task_id, generation }`

然后 runtime 新增了：

```rust
pub fn inspect_live_session(&self, session_id: &SessionId) -> LiveSessionAttachResult
```

这个 API 的定位很明确：

- 只读
- 同进程
- 不碰 CLI
- 不碰协议
- 不改变 interrupt 语义

它只是把 live registry 的 attach admission 状态 typed 地暴露给调用方。

## 为什么 Attached 分支仍然只返回当前 generation

这里不能为了“信息更全”去返回历史 generation，原因很直接：

- 当前 runtime registry 只维护当前 live generation
- Phase 20 的关键保护是 generation ownership fence
- attach admission 检查必须和当前 ownership 保持同一事实来源

所以 `Attached(...)` 分支只会返回当前 generation 对应的 `LiveSessionHandle`。

也就是说，这个 API 的语义不是：

- “告诉我这个 session 以前 live 过什么”

而是：

- “告诉我现在这个 session 的 attach admission 是什么”

## 为什么 Cancelled / Terminalizing 要带 `task_id` 和 `generation`

因为这两种状态虽然都不能 attach，但它们不是“无主状态”。

它们仍然对应一个当前 generation 的 live entry，只是 admission 已经关闭：

- `Cancelled` 表示当前 live generation 已经被取消
- `Terminalizing` 表示当前 live generation 正在收尾

把 `task_id` 和 `generation` 暴露出来，有两个好处：

### 1. 让 admission 结果和 ownership 事实对齐

调用方可以知道：

- 现在看到的不是一个抽象错误
- 而是某个具体 generation 的当前状态

### 2. 给后续控制面设计留下事实基础

将来如果真的做 attach/reconnect control plane，至少 runtime 已经能回答：

- 你看到的是哪个 generation
- 它为什么不可 attach

这比只有一个布尔值强很多。

## 为什么 `attach_live_session(...)` 还要保留

因为 typed API 和 convenience API 服务的是两种不同调用方式。

### convenience API 适合直接操作

如果调用方只是想：

- 尝试拿 handle
- 拿到就 interrupt
- 拿不到就算了

那 `Option<LiveSessionHandle>` 最直接。

### typed API 适合控制面前置判断

如果调用方想：

- 先看 attach admission
- 再决定是否提示、重试、等待、还是直接放弃

那就需要 typed result。

所以这次不是替换 `attach_live_session(...)`，而是把它降回便利层：

- `inspect_live_session(...)` 负责暴露事实
- `attach_live_session(...)` 负责把 `Attached` 映射成 `Some`

## 这次没有改什么

这点很重要。

### 1. 没改 interrupt 语义

`interrupt_live_session(...)` 还是按已有 generation fence 工作：

- 当前 generation handle 可以中断当前 run
- 旧 generation handle 仍然会 stale

这次只是增加 admission visibility，不是重新设计 live ownership。

### 2. 没加 CLI 命令

没有新增：

- `xagents-cli attach`
- `xagents-cli reconnect`
- 任何新的 live control 子命令

因为 CLI 一旦加进来，就会立刻把 runtime 内部状态提升成操作面承诺，这一步还没到。

### 3. 没做跨进程 bridge / reconnect protocol

这次所有语义仍然只在当前 runtime 进程里成立。

没有新增：

- 跨进程 attach admission
- bridge reconnect
- remote session handoff

## 测试覆盖怎么对应这次目标

这次新增测试分别覆盖：

1. `inspect_live_session(...)` 对当前 live generation 返回 `Attached`
2. 缺失 session 返回 `NotLive`
3. cancelled entry 返回带当前 `task_id` / `generation` 的 `Cancelled`
4. terminalizing entry 返回带当前 `task_id` / `generation` 的 `Terminalizing`
5. `attach_live_session(...)` 这个 convenience API 仍然保持原来的折叠语义：
   - `Attached` -> `Some`
   - 其他 admission state -> `None`

第五条很关键，因为这保证了：

- 新增 typed API 不会破坏上一阶段已经公开的便利行为

## 这一步在主线里的位置

到这一步为止，Phase 26 仍然只是 runtime 内部控制面的前置事实整理：

- 先有 public live handle
- 再有 same-process attach lookup
- 再把 attach admission 显式 typed 化

这三个步骤共同作用，都是为了让未来的 attach/reconnect control plane 建在清楚的 runtime 事实之上。

但现在仍然不能把它误读成：

- 已经支持 CLI attach/reconnect
- 已经支持跨进程 live control
- 已经支持 bridge protocol

正确理解是：

- runtime 现在已经能精确回答“当前这个 session_id 的 attach admission 是什么”
- 但真正的控制面还在 deferred 阶段
