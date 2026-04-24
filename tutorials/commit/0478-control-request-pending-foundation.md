# 0478: Control request foundation 的第一条执行切片

这次提交只实现 `Phase 34` 的第一条窄切片，不试图一次做完整 control plane。

## 这次为什么只做第一刀

`Phase 34` 的设计稿已经把方向说清楚了：`xagents` 需要一套 transport-neutral 的 control request contract，让 pending approval、cancel、interrupt、未来的 bridge/websocket 都围绕同一组 typed lifecycle 说话。

但如果第一刀就把下面这些东西一起拉进来：

- approve / deny / cancel / interrupt 全部统一 resolver
- reconnect ownership rejection
- websocket / bridge envelope
- CLI 新入口

那这一 phase 会立刻失控，变成一大团“边改行为，边补协议，边改操作面”的混合重构。

所以这次故意只选两类当前最稳定、已有真实 runtime/session 基础的边界：

- active pending approval
- cancelled session summary

## 这次具体落了什么

### 1. `crates/core` 新增最小 control request contract

这次在 [crates/core/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/core/src/lib.rs) 里只新增了第一版最小骨架：

- `ControlRequestId`
- `ControlRequestKind`
- `ControlRequestState`
- `ControlRequestResolutionSummary`
- `ControlRequestTarget`
- `ControlRequestRecord`

这里刻意保持很瘦，只保留这条切片真正需要的一等事实：

- 这是哪个 request
- 它是哪一类 request
- 它现在是 open 还是 resolved
- 它针对哪个 session / task / tool call / live generation
- 如果已经 resolved，这次是怎么结束的

还没有提前塞：

- resolver authority model
- remote transport 字段
- websocket message envelope
- 一大套 speculative state enum

### 2. pending approval 现在可以被投影成统一 record

这次最重要的行为化改动，是把已有 `PendingToolApproval` 映射成第一种 `ControlRequestRecord`。

映射规则刻意保持保守：

- 如果当前 waiting boundary 已经带 `PendingToolApproval.request_id`，直接复用它作为 `ControlRequestId`
- 如果是 legacy snapshot / event-only replay，当前 pending approval 没有 `request_id`，就回退到稳定的兼容 id：`legacy-pending-approval:<session_id>:<call_id>`

这里的关键不是 fallback 字符串长什么样，而是要满足两个现实约束：

1. 不能因为旧事件里没有 `request_id`，就让新的 typed inspection 完全失效
2. 不能为了这条切片去做大范围 snapshot/schema churn

所以这次的策略是：优先复用真实 request id，缺失时再做 deterministic fallback。

### 3. `session` 先补 replay/snapshot projection，不扩 schema

这次在 [crates/session/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/session/src/lib.rs) 里没有新加一套持久化 schema 字段。

原因很直接：这条切片已经有足够多的现成基础设施可以复用。

- active pending approval 本来就已经能通过 snapshot / replay 恢复
- cancelled session 本来就已经有 `SessionCancelled` event 和 cancelled snapshot

所以这次只补了一个更高层的投影：

- `SessionRecord::inspect_control_request()`

它现在只做两件事：

- 如果当前 session 还在 waiting-for-approval，就返回一个 open 的 `ToolApproval` request
- 如果当前 snapshot 已 cancelled，就返回一个 resolved 的 `SessionCancel` summary

这样做的好处是：

- 先把 typed lifecycle 变成真实可消费的 session surface
- 不需要把 Phase 34 第一刀扩大成新的 snapshot schema 设计

### 4. `runtime` 增加单一 inspection surface

这次在 [crates/runtime/src/lib.rs](/Users/dev/workspace2/agents_research/xagents/crates/runtime/src/lib.rs) 里新增了：

- `inspect_control_request(&SessionId) -> Result<Option<ControlRequestRecord>>`

它目前只回答这条切片真正需要的问题：

- 当前有没有 active pending approval request
- 如果 session 已 cancelled，能不能给出一个 resolved control-request-shaped summary
- 其它 boundary 目前先返回 `None`

这点很重要。

这不是在宣称 Phase 34 已经完成，也不是说：

- attach/reconnect ownership conflict
- stale request / stale generation
- boundary rejection
- approve / deny / interrupt raw API

现在都已经统一进 control request contract 了。

这次只是先把“最像 control request 的 pending approval”以及“最容易投影成 resolved summary 的 cancelled session”收口成单一 inspection surface。

## 为什么 cancelled session 也先放进来

如果第一刀只做 pending approval，会有一个明显问题：新的 `inspect_control_request(...)` 只能回答 open request，看不见一个已经 resolved 的 control-request-shaped结果。

这会让 `ControlRequestState` 和 `ControlRequestResolutionSummary` 在第一刀里变成几乎没有 runtime consumer 的空壳。

所以这次顺手把 cancelled session 也投影成：

- `kind = SessionCancel`
- `state = Resolved`
- `summary = Cancelled { reason }`

这里仍然保持保守：

- 如果有 persisted cancelled snapshot，就用 snapshot seq 生成一个稳定 fallback id
- 如果当前只是 live cancelled fallback，也仍然给出同形状 summary

这已经足够证明第一版 control request contract 不是“只能表示 waiting，不能表示 resolved”。

## 这次没有做什么

这次故意没做的部分，和“忘了做”不是一回事，而是 phase 边界本来就不该现在处理：

- 没有改 `cli` surface
- 没有改 `tools` / `protocol`
- 没有改 websocket / bridge / remote transport
- 没有把 approve / deny / cancel / interrupt raw API 全部改造成统一 resolver
- 没有把 reconnect claim 升级成 request identity
- 没有把 stale / ownership / boundary rejection 全部塞进第一版 enum

这些都属于 `Phase 34` 后续切片，或者更后面的 transport/control-plane phase。

## 这次验证了什么

这次的 targeted verification 只锁三件事：

1. `core` 的新 contract 能稳定构造，并正确处理 pending approval 的真实 request id / legacy fallback
2. `session` 的 replay / snapshot projection 能恢复 open pending request，也能把 cancelled snapshot 投影成 resolved summary
3. `runtime` 的单一 inspection surface 能返回 open pending request 和 resolved cancelled summary

对应命令是：

```bash
cargo test -p xagents-core --lib
cargo test -p xagents-session --lib
cargo test -p xagents-runtime --lib
cargo fmt --check
git diff --check
```

## 这一步的意义

到这一步为止，`xagents` 终于有了第一条真正落地的 control request typed lifecycle：

- 不是只有 pending approval handle
- 也不是只有 cancelled boundary enum
- 而是有了一层 transport-neutral record，可以被 session replay 和 runtime inspection 共同消费

这层骨架还很小，但它已经足够支撑下一刀继续往前推进，而不是继续把 control surface 分散在 helper、handle 和 boundary enum 里。
