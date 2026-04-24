# 0456: pending approval resolution inspection

这次继续推进 `Phase 26`，但仍然坚持一个非常小的范围：不引入新的 request id，不改 CLI，不改 protocol，而是在 runtime 内把 `PendingToolApprovalHandle` 的“当前还能不能 resolve”也做成 typed inspection。

上一提交 `0454` 已经做了两件事：

- `inspect_pending_tool_approval(...)` 在 `Waiting(...)` 分支里返回 `PendingToolApprovalHandle`
- 调用方可以直接把这个 handle 交给薄 helper 去 `approve` / `deny`

但还有最后一个 runtime-only visibility 缺口：

- 调用方拿着一个 handle
- 想 resolve 之前先问一句：这个 handle 现在还有效吗？

如果没有这层 typed inspection，调用方只能直接试：

- 调 `approve_pending_tool_approval_handle(...)`
- 或 `deny_pending_tool_approval_handle(...)`

然后靠错误字符串猜状态。

这对 Phase 26 来说不够，因为当前这一阶段的目标正是把 control boundary 先做清楚，而不是把所有分支都推迟到执行时才暴露。

## 这次为什么仍然不引入 request_id

很容易想到一种更完整的方案：

- 给 pending approval 单独分配 request id
- resolution inspection 直接围绕 request id 做 admission

但这会把本次提交立刻推向跨层 identity 设计：

- core 是否要新增字段
- protocol/schema 是否要同步
- persisted snapshot / resumed context 是否要迁移
- request id 和现有 `ToolCallId` 的职责如何拆分

这已经不是 Phase 26 当前“最后一个 runtime-only visibility/admission slice”的范围了。

所以本次继续坚持：

- 只用当前已有的 `session_id + call.id`
- 不引入新的独立 request id

也就是说，这次要解决的是：

- 在现有 identity 语义不变的前提下
- 把 handle resolution admission 显式 typed 化

## 这次新增的 typed API

本次新增了一个 public runtime-only 枚举：

```rust
PendingToolApprovalResolutionInspection
```

它会显式回答四类状态：

- `Resolvable`
- `Cancelled`
- `NotWaiting`
- `StaleCallId`

对应的方法是：

```rust
inspect_pending_tool_approval_handle(&self, handle: &PendingToolApprovalHandle)
```

这个 API 回答的问题不是：

- “这个 session 当前是什么状态？”

而是：

- “我手里的这个 pending approval handle，现在还能不能被 resolve？”

这点很重要。

## 为什么 resolution inspection 不能复用 waiting inspection

因为 waiting inspection 是按 `session_id` 查当前 boundary：

- 当前是不是 waiting
- 当前有没有 pending approval

而 resolution inspection 是拿一个“旧的、已经 inspect 过的 handle”去问：

- 这个具体 handle 现在还是不是当前可解析的那个 boundary？

它们关注的是两个不同层次：

### waiting inspection 看“当前 session 边界”

- 当前 session 是否 waiting
- 当前 boundary payload 是什么

### resolution inspection 看“当前 handle 资格”

- 这个 handle 是否还是当前 boundary
- 还是已经因为 approval/denial/cancel/stale call id 失效

如果把两者混在一起，调用方就很难表达：

- “我知道 session 还在，但是我手里的这个 handle 已经过期了”

## 这次四种状态分别在说什么

### 1. `Resolvable`

说明：

- 当前 session 还在 waiting-for-approval
- 当前 boundary 的 `call.id` 和 handle 里的一致

也就是说，这个 handle 现在还能继续走 approve / deny。

### 2. `Cancelled`

说明：

- 这个 session 已经被取消
- 所以不再存在活跃的 pending approval resolution path

这和 `NotWaiting` 不一样，因为它明确告诉调用方：

- 不是普通地“不在 waiting”
- 而是 session 已经被 cancel 掉了

### 3. `NotWaiting`

说明：

- 当前 session 已经不在 waiting-for-approval
- 但也不是 cancelled

最常见的场景就是：

- 这个 handle 已经被成功 approve
- 或者已经被 deny 并进入后续分支

这时旧 handle 已经不再可解析，但它的失效不是因为 cancel，而是因为 boundary 已经自然结束。

### 4. `StaleCallId`

说明：

- session 现在仍然在 waiting
- 但当前 waiting boundary 对应的 `call.id` 和 handle 里的不一样

这正是“handle 仍然属于同一个 session，但它已经不是当前那个 pending request”。

这条状态比简单返回 `NotWaiting` 更精确，也更适合未来控制面继续做 admission。

## 这次没有改变什么

### 1. 没有改 approve / deny 语义

原有：

- `approve_pending_tool_call(...)`
- `deny_pending_tool_call(...)`

都没改。

现有：

- `approve_pending_tool_approval_handle(...)`
- `deny_pending_tool_approval_handle(...)`

也没改语义。

这次只是增加一个“执行前检查”的 typed inspection 层。

### 2. 没有改 waiting session 的 live 语义

waiting-for-approval 仍然保持：

- `inspect_live_session(...) == NotLive`

这条边界必须继续成立。

resolution inspection 只是围绕 pending approval handle 本身工作，不会把 waiting session 重新解释成 live session。

### 3. 没有引入 request_id

这是 README 和主线计划里必须明确写出来的事情。

当前 resolution inspection 仍然是围绕：

- `session_id`
- `call.id`

来判断 handle 资格。

本次不是 request lifecycle identity split，只是 split 之前的最后一个 runtime-only visibility/admission slice。

### 4. 没有做 CLI / protocol / bridge

这次仍然没有：

- 新 CLI 命令
- protocol/schema 改动
- bridge/reconnect control plane

## 这次测试在守什么

本次新增测试主要覆盖：

1. 新鲜 inspect 出来的 waiting handle 会报告 `Resolvable`
2. approve 后，旧 handle 会变成 `NotWaiting`
3. deny 后，旧 handle 也会变成 `NotWaiting`
4. session cancel 后，handle 会变成 `Cancelled`
5. 人工改坏 call id 的 handle 会变成 `StaleCallId`
6. waiting session 仍然保持 `inspect_live_session(...) == NotLive`

这里最关键的是第五条。

因为如果 runtime 只能回答：

- “waiting or not waiting”

那就无法表达：

- “session 还在 waiting，但你手里的这个 handle 已经过时了”

而这正是后续真正设计 request id / control plane 之前，最该先补清楚的事实边界。

## 到这一步，Phase 26 的 runtime-only visibility 已经够用在哪里

现在同进程调用方已经可以做一整套不靠字符串猜测的判断：

1. 先看 live attach admission
2. 如果不 live，再看是否是 waiting-for-approval boundary
3. 如果拿到了 pending approval handle，再看这个 handle 现在是否还可 resolve
4. 只有确认 `Resolvable` 后，再真的走 approve / deny

这让后续更大的控制面设计可以建立在清楚的 runtime 事实之上。

但仍然要强调：

- 这还不是 request id split
- 这还不是 CLI control plane
- 这还不是 bridge/reconnect

它只是把当前 runtime 里已经存在的 request lifecycle boundary，尽量完整地做成 typed inspection。
