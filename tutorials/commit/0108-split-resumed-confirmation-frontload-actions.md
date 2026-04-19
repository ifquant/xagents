## 背景

前一轮我们已经把 `resume confirmation source` 提升进了 core/runtime/brains 的正式协议：

- `SessionMemoryPacket`
- `PlannerObservation::ResumedInput`
- `PlannerContextPacket`

这解决了一个关键问题：

- planner 和 runtime 不再需要继续从 `ResumeProvenance` 名字里猜 “这是 LowBudget 还是 HistoryBased”

但当时还有一个没完全打通的地方：

- 虽然 planner 已经知道 confirmation source
- runtime 也已经知道 confirmation source
- 可是 planner route 产出的 artifact，最后还是几乎一律被 runtime 当成 `QueueUpdateAction::Replace`

也就是说，“看懂了 source” 和 “真的因为 source 不同而走不同行为” 之间，还差最后一段。

## 主要目标

这次提交的目标是把 resumed confirmation 的 source 差异，真正推进成不同的 queue control 行为。

具体做了两件事：

1. planner 对 `LowBudget` 和 `HistoryBased` 两类 resumed confirmation，产出不同的 frontloaded artifact
2. runtime 开始尊重 planner artifact 自带的 `queue_update_action`，不再统一写死成 `Replace`

## 改动概览

### 1. `crates/brains/src/lib.rs`

这一轮最核心的变化在 built-in planner。

原来弱确认词（例如 `ok`）在 resumed + low-budget 场景里，主要有两种结果：

- history-based 时，可能 frontload 一个 follow-up artifact
- 其他情况，多半还是回到普通 follow-up decision

但这时即使 history-based 走了 frontload，artifact 最后也没有真正形成不同的 queue control 语义。

现在 planner 会显式区分：

#### `HistoryBased`

如果：

- observation 是 `ResumedInput`
- 已经有 status answer
- 已经命中过 history-based confirmation source
- planner budget 很低

那么 planner 会前置一个：

- `kind = resumed-history-confirmation-follow-up`
- `queue_update_action = Stop`

的 control artifact。

它表达的意思不是“继续把这个 queue 换成一个新 queue 再往下跑”，而是：

- 把这次确认式收尾前置到当前这轮里
- 执行完就停

#### `LowBudget`

如果已经有 low-budget confirmation history，但没有进入 history-based 链，
那么 planner 会前置一个：

- `kind = resumed-low-budget-confirmation-follow-up`
- `queue_update_action = Replace`

的 control artifact。

它表达的是：

- 在最后几轮 budget 下，把收尾动作前置
- 但这仍然是一次“继续当前 active queue 语义”的替换，不是硬停止

这一步让两类 confirmation source 第一次有了不同的 planner 产物，而不只是不同的解释标签。

### 2. `crates/runtime/src/lib.rs`

runtime 这次补的是最关键的一刀：

- 不再把 planner route 产出的 artifact 一律记成 `QueueUpdateAction::Replace`

而是新增统一提取逻辑：

- 从 `artifact.decision.payload["queue_update_action"]` 解析真实 action
- 如果没写，才回退到 `Replace`

然后把这条 action 真正挂进 `CoordinatorDecision.queue_update_action`。

这样一来，planner 产出的：

- `Append`
- `Replace`
- `Stop`

就不再只是 payload 里的说明文字，而是 runtime 真会执行的控制信号。

对这次 resumed confirmation 主线来说，最重要的结果就是：

- history-based confirmation 现在真的会走 `Stop`
- low-budget confirmation 继续走 `Replace`

### 3. 文档和测试

README 同步补了这条语义变化：

- history-based confirmation 是 `Stop` 型收尾
- low-budget confirmation 是 `Replace` 型收尾
- runtime 已开始尊重 planner artifact 的 queue action

测试则补成了两层：

#### planner 层

- history-based 弱确认 + low budget
  - 断言生成 `Stop`
- low-budget 弱确认 + low budget
  - 断言生成 `Replace`

#### runtime 层

- 直接构造 resumed observation + low planner budget
- 调 `plan_next_turn(...)`
- 断言 `CoordinatorDecision.queue_update_action` 已分别变成：
  - `Stop`
  - `Replace`

这说明分化已经从 planner payload 进入了 runtime control-path。

## 关键知识

### 为什么 `Stop` 和 `Replace` 的区别很重要

它们看起来都像“下一步怎么跑 queue”，但语义差别很大。

#### `Replace`

表示：

- 用新的 queue 替掉当前 active queue
- 后续还有 continuation 语义

这适合 low-budget 场景，因为它本质上还是“把原本要下轮做的事前置到这轮”。

#### `Stop`

表示：

- 当前这条 active queue 在执行完这次 frontloaded 收尾之后，就不要继续挂着了

这适合 history-based confirmation，因为它代表的是：

- 用户已经多次通过“状态答复 -> 确认继续”的链路证明，这轮更像是一次明确的收尾确认

也就是说，`Stop` 更接近“确认式结束”，而不是“预算紧张下的保守前置”。

## 补充知识

### 补充 1：为什么这次不直接再发明新的 `ResumeProvenance`

因为问题的关键已经不是 provenance 不够细，而是：

- planner artifact 的 queue action 没被 runtime 真正消费

如果继续增加 provenance，只会让描述更长，但不会自动带来行为差异。

这次真正有价值的是把：

- source 差异
- queue control 差异

绑定起来。

### 补充 2：为什么从 payload 解析 `queue_update_action` 不是退步

很多人看到 payload 解析会担心“是不是又回到弱类型了”。

这里不是那个意思。

当前 `PlanningArtifact` 自身还没有顶层 `queue_update_action` 字段，所以：

- planner 已经能表达 action
- runtime 也已经需要消费 action

最小稳妥补法就是：

- 保持现有 artifact 结构不大改
- 先通过统一 helper 从 payload 读取 action
- 并且只有这一层负责解析，不让每个分支各自 parse

这是一种常见的过渡式收口：先把“统一消费点”做出来，再决定未来要不要把字段继续上提成 artifact 顶层协议。

## 验证

这次实际跑过：

```bash
cargo test -p xagents-brains --lib planner_route_frontloads_history_based_weak_resumed_confirmation_when_budget_is_low
cargo test -p xagents-brains --lib planner_route_frontloads_low_budget_weak_resumed_confirmation_when_budget_is_low
cargo test -p xagents-runtime --lib planner_frontloaded_history_based_confirmation_uses_stop_queue_action
cargo test -p xagents-runtime --lib planner_frontloaded_low_budget_confirmation_keeps_replace_queue_action
```

随后又跑了：

```bash
cargo fmt
cargo test
```

## 未覆盖项

这次故意没做：

- 不把 `queue_update_action` 正式提升成 `PlanningArtifact` 顶层字段
- 不增加新的 confirmation source 分类
- 不改 session/query 层的过滤接口
- 不让普通 resumed status follow-up 自动带上 `Stop`

所以这次提交的边界很清楚：

它解决的是“不同 confirmation source 要不要真的变成不同 queue control 行为”，而不是继续扩 query 或增加更多命名。 
