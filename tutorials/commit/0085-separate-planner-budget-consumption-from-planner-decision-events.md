# 0085: 把 “planner decision 事件存在” 和 “真实消耗 planner round” 分开

这次提交继续沿着 resumed continuation 主线收口，但修的是一个更底层的 control-plane 语义问题：

- 之前：只要事件流里有 `PlannerDecisionRecorded`，历史恢复就会把它算成一轮 planner budget
- 现在：只有真正经过 planner router 的 decision 才会记作消耗了一轮 planner round

一句话说：

- `PlannerDecisionRecorded`
  不再等价于
- “planner budget 一定少了一格”

## 为什么要做

随着 `xagents` 的 continuation 语义越来越完整，我们已经有了几类“会留下 planning artifact，但不是真正走 planner router”的路径：

- direct resume unfinished queue
- model follow-up directive

这些路径都可能写出：

- `PlannerDecisionRecorded`

因为 replay 和 trace 还是需要知道：

- 最终形成了什么 artifact
- queue 是怎么被继续下去的

但它们并不应该消耗：

- `remaining_planner_rounds`

如果历史恢复时只是粗暴统计：

- `PlannerDecisionRecorded` 的数量

那 resumed continuation 越多，后续 session 的 planner budget 就会越虚假地变少。  
这会直接污染：

- resumed planner context
- low-budget frontload 行为
- control-path recovery 的预算判断

所以这次必须把“事件存在”和“预算消耗”拆开。

## 这次改了什么

### 1. `PlannerDecisionRecorded` 新增 `consumed_planner_round`

文件：

- `crates/core/src/lib.rs`

这次给核心事件协议加了一个明确字段：

- `consumed_planner_round: bool`

这样 event log 现在不仅能表达：

- 有一个 planner decision

还能表达：

- 这个 decision 是否真的消耗了一轮 planner budget

这一步的意义很大，因为 control-plane 预算终于有了正式的 source-of-truth 字段，而不是继续靠 event 类型硬猜。

### 2. runtime 在不同 decision 来源上显式区分 `true/false`

文件：

- `crates/runtime/src/lib.rs`

这次把 `CoordinatorDecision` 也加上了：

- `consumed_planner_round: bool`

然后按来源分流：

#### 会记成 `true`

- 任何通过 `route_request_with_policy(...)` 真正调用 planner router 拿到 artifact 的决策

#### 会记成 `false`

- direct resume unfinished queue from memory
- `ModelFollowUp` 直接生成的 follow-up artifact
- 不经过 planner 的 critic spawn / direct worker follow-up 路径

这让 runtime 终于不再把“artifact 被记录了”误当成“planner 真跑过了”。

### 3. 历史 planner budget 恢复只统计 `consumed_planner_round=true`

文件：

- `crates/runtime/src/lib.rs`

`count_prior_planner_rounds(...)` 现在不再简单数：

- `PlannerDecisionRecorded`

而是只统计：

- `PlannerDecisionRecorded { consumed_planner_round: true, .. }`

这一步非常关键，因为它决定了：

- 新 session 的 `planner_rounds_used`
- resumed context 里的 `remaining_planner_rounds`

是不是反映真实 budget，而不是被 resumed continuation 噪声污染。

### 4. trace node 也会显示这次 decision 是否真的消耗预算

文件：

- `crates/session/src/lib.rs`

这次顺手把 `PlannerDecisionRecorded` 的 trace summary 文案也补成了：

- `planner_round_consumed=true/false`

这样 replay 时不必再自己对照实现猜。

## 这次新增了什么测试

### 1. 新增 `count_prior_planner_rounds_ignores_non_consuming_decisions`

文件：

- `crates/runtime/src/lib.rs`

这条测试手工构造了两条 `PlannerDecisionRecorded`：

1. 一条正常 planner route：`consumed_planner_round = true`
2. 一条 resumed continuation：`consumed_planner_round = false`

然后验证：

- `count_prior_planner_rounds(...) == 1`

这条测试把“历史预算计数只看真实消耗”固定住了。

### 2. 现有 session resume trace 测试继续通过

文件：

- `crates/session/src/lib.rs`

我补齐了手写 fixture 的 `consumed_planner_round` 字段，并重新验证：

- `planning_trace_nodes_expose_resume_queue_nodes`

这样说明：

- 新字段没有打坏 trace/replay 兼容
- 同时 trace 层已经能显示 planner round 是否真的被消耗

## 这次刻意没做什么

这次没有继续做：

- 按 `consumed_planner_round` 做 query filter
- 新增 planner budget aggregate 统计
- CLI 单独输出每条 trace 的 consumed planner round 总数

原因是这一步先修底层 control-plane 事实。

只有底层事件先分清：

- “这是 decision”
- “这次真的花掉了一轮 planner budget”

后面的统计和过滤才有意义。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-runtime --lib count_prior_planner_rounds_ignores_non_consuming_decisions
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes
cargo test
```

## 给新手的两个补充知识点

### 1. 事件是“发生了什么”，预算是“付出了什么代价”，两者不一定相等

系统里一个 artifact 被记录下来，并不等于一定真的调用了 planner。

像这次的 resumed continuation，就是：

- 事件上：要记录 decision，方便 replay
- 预算上：不能算成 planner 又跑了一次

这是很典型的工程问题：

- 观察面需要完整
- 成本面需要真实

如果把两者混为一谈，后面的控制策略会越来越歪。

### 2. 修 budget 噪声时，最稳的办法通常是“让事件自己带成本语义”

另一种常见做法是：

- 在恢复时额外猜哪些 decision 算 planner round

但这种做法很脆弱，因为猜测规则会散落在多个地方。

更稳的做法是像这次一样：

- 在写 event 的那一刻就把 `consumed_planner_round` 一起写进去

这样恢复、trace、调试、统计都能共享同一个事实，不用各自再猜一次。
