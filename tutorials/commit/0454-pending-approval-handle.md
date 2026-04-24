# 0454: pending approval runtime handle

这次继续推进 `Phase 26`，目标仍然很窄：不给 `xagents` 增加 CLI control plane，也不引入新的 protocol/schema request id，而是先把 waiting-for-approval 边界做成一个真正可持有、可解析的 runtime handle。

上一个提交 `0453` 已经让 runtime 能 typed 地回答：

- `Waiting(...)`
- `NotWaiting`
- `Cancelled`

但 `Waiting(...)` 里放的还是原始 `PendingToolApproval`。

这带来一个现实问题：调用方虽然“看见了”当前 pending approval boundary，但如果接下来要继续 approve / deny，还是得自己重新拼：

- `session_id`
- pending call id
- 以及其它上下文

这不符合 Phase 26 当前的目标方向。这个阶段不是设计新的 request id，而是先把现有 runtime boundary 收口成一等 handle。

## 这次为什么不引入新的 request_id

这是本次最重要的 scope 约束。

看起来最“整洁”的方案可能是：

- 给 pending approval 单独发一个 request id
- 之后所有 control plane 都围绕 request id 来走

但这会立刻把当前提交推向更大的边界：

- core/protocol 是否要新增字段
- schema 是否要导出
- request id 和现有 `ToolCallId` 是什么关系
- persisted snapshot / event log / resume context 是否都要配合迁移

这不是一个“小切片”。

所以这次明确不做 request id split，而是继续复用当前已经存在、而且语义已经稳定的 runtime identity：

- `session_id`
- `task_id`
- pending tool call identity

也就是说，这一提交的定位是：

- 先把现有 boundary 包装成一等 handle
- 不提前承诺新的跨层 identity

## 这次新增的 runtime handle

本次新增了 public runtime-only 类型：

```rust
PendingToolApprovalHandle
```

它包含三类信息：

- `session_id: SessionId`
- `task_id: TaskId`
- `pending_approval: PendingToolApproval`

这样做的好处是，调用方 inspect 到 waiting boundary 之后，手里拿到的已经不是一个“孤立的 payload”，而是一个可以继续驱动解析动作的完整 runtime handle。

## 为什么 `task_id` 也要放进 handle

如果只有：

- `session_id`
- `PendingToolApproval`

调用方当然也能继续 approve / deny，但这个 handle 仍然不完整，因为 waiting boundary 本身是和当前 runtime task 绑定的。

把 `task_id` 带上有两个价值：

### 1. 明确这个审批边界属于哪一个 runtime task

即使现在 approve / deny helper 主要还是用：

- `session_id`
- `call_id`

但调用方拿到 handle 后，至少可以不丢掉“当前到底是哪一个 task 正在等审批”这个事实。

### 2. 给后续控制面演进留下 runtime 事实基础

将来如果要把 pending approval boundary 往更完整的 control plane 推，`task_id` 会是一个很自然的事实锚点。

## 这次如何改变 inspection 结果

现在：

```rust
PendingToolApprovalInspection::Waiting(...)
```

不再返回裸 `PendingToolApproval`，而是返回：

```rust
PendingToolApprovalInspection::Waiting(PendingToolApprovalHandle)
```

这意味着 inspection 的职责从：

- “告诉你当前有一个 pending approval payload”

变成：

- “告诉你当前有一个可以被后续解析动作直接使用的 runtime handle”

## 这次新增的薄 resolve helper

除了 handle 本身，这次还补了薄 helper，让调用方不需要手工从 handle 里再拆出不相关的 identity 组合。

也就是说，调用方现在可以直接走类似：

- `approve_pending_tool_approval_handle(...)`
- `deny_pending_tool_approval_handle(...)`

这两个 helper 仍然只是对现有 API 的薄封装：

- 没改 `approve_pending_tool_call(...)`
- 没改 `deny_pending_tool_call(...)`
- 没改原有 approval 语义

它们只是把 handle 内已经带着的：

- `session_id`
- 当前 pending call id

重新喂给现有 runtime approval path。

## 为什么这一步比让调用方自己解包更好

因为手工解包会让 control-plane 前置调用方重复承担很多本不该由它承担的细节：

- 先 inspect
- 再单独拿 `session_id`
- 再单独从 pending payload 里取 `call.id`
- 再拼到 approve / deny API

这会让 runtime API 看起来像一堆零散原语，而不是一个可组合的控制边界。

这次的 handle + helper 组合，本质上是在做一件事：

- 把当前已存在的 runtime boundary 收口成一等值对象

这也是 Phase 26 当前该做的“小而对”的推进方式。

## 这次没有改变什么

### 1. 没有改变 approve / deny 语义

`approve_pending_tool_call(...)` 和 `deny_pending_tool_call(...)` 的行为完全不变。

新的 handle resolve helper 只是复用了这两个原有入口。

### 2. 没有恢复 waiting session 的 live ownership

waiting-for-approval 仍然会在 runtime 内表现为：

- `inspect_live_session(...) == NotLive`
- `inspect_pending_tool_approval(...) == Waiting(handle)`

这条边界必须继续保持。

这次只是让 waiting boundary 更易于被调用方持有和解析，不是把 waiting boundary 重新当成 live session。

### 3. 没有引入独立 request_id

这次 README 和计划里都要明确写清：

- 当前 pending approval handle 仍然使用现有 session/call identity
- 还没有拆出单独 request id

这是为了防止后续读代码的人误以为：

- “既然已经有 handle 了，那 request id 也已经设计好了”

没有。这个提交明确不是做那件事。

### 4. 没有加 CLI / protocol / bridge

这次仍然没有：

- CLI pending control 命令
- protocol/schema 字段新增
- 跨进程 bridge / reconnect

## 这次测试在守什么

本次新增测试主要守住五个点：

1. inspection 返回 `Waiting(handle)`，并且 handle 带着正确的：
   - `session_id`
   - `task_id`
   - pending call id
2. inspected handle 可以走新的薄 approval helper
3. inspected handle 可以走新的薄 denial helper
4. 错误 / stale call id 通过 handle path 仍然会失败，和原来一致
5. cancelled session 依然 inspect 成 `Cancelled`，而不是错误地留在 `Waiting`

第四条尤其重要。

因为如果 handle helper 把底层的 call-id 检查绕掉了，那这个“便利封装”就会意外改变语义，反而破坏当前 runtime boundary。

## 到这一步 Phase 26 多了什么

现在 runtime 在同一进程里，已经能提供三层能力：

### 1. live attach admission

- 当前 live session 是否 attachable
- 为什么不 attachable

### 2. pending approval boundary inspection

- 当前是否 waiting
- 是否 cancelled

### 3. pending approval first-class handle

- inspect 后直接拿到 handle
- handle 可以直接驱动当前 approval / denial resolve path

但仍然没有跨出这条边界：

- 不是 CLI control plane
- 不是 protocol request id
- 不是 bridge/reconnect

所以这次提交的真正价值是：

- 让 runtime control boundary 不再只是“能看”，而是“能拿到一个一等 handle 并继续解析”

同时又把 scope 控得足够小，没有提前引入后面更重的 identity 设计。
