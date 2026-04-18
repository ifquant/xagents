# 0086: 把真实 planner budget 消耗推进到 trace summary 和 aggregate

这次提交继续沿着 control-plane 主线收口，但重点不是再修 runtime，而是让：

- 单条 trace summary
- 跨 session query aggregate

都能直接回答一个关键问题：

- 这条 trace 真实消耗了多少 planner rounds？

一句话说：

- 之前：`consumed_planner_round` 只存在于单条 `PlannerDecisionRecorded` 事件和 node summary 里
- 现在：`PlanningTraceSummary` 和 aggregate stats 也能直接给出累计值

## 为什么要做

上一轮我们已经修了一个很关键的控制面问题：

- direct resume / model-follow-up 这类 non-consuming decision 不再污染 `remaining_planner_rounds`

但可观测性还差半步：

- 如果你只看一条 trace summary，还是不知道它一共真正消耗了几轮 planner budget
- 如果你做跨 session 搜索，也看不到一批 traces 总共花掉了多少 planner rounds

这会让用户和后续工具还得回到原始事件里自己数：

- 哪些 `PlannerDecisionRecorded` 的 `consumed_planner_round=true`

这太低级了，因为这些信息已经是稳定协议，不应该再靠消费者手工重算。

所以这次要做的是：

- 把这份“真实成本”推进到 summary / aggregate 层

## 这次改了什么

### 1. `PlanningTraceSummary` 新增 `planner_rounds_consumed`

文件：

- `crates/session/src/lib.rs`

这次给 summary 加了：

- `planner_rounds_consumed: usize`

它会在 `apply_event(...)` 里遇到：

- `PlannerDecisionRecorded { consumed_planner_round: true, .. }`

时自增。

这意味着单条 trace summary 现在能直接回答：

- 有多少次 decision 被记录
  和
- 其中有多少次真的花掉了 planner budget

这两者终于不再混在一起。

### 2. 聚合统计新增两项 control-plane 成本指标

文件：

- `crates/session/src/lib.rs`

`PlanningTraceAggregateStats` 这次新增：

- `planner_rounds_consumed_total`
- `consuming_traces`

含义分别是：

- 当前查询结果里的所有 traces 一共花掉了多少 planner rounds
- 有多少条 traces 至少花掉过一轮 planner budget

这两个数字都直接来自 `PlanningTraceSummary.planner_rounds_consumed`，不是再次从 event log 重新扫描。

### 3. CLI 输出也同步显示新统计

文件：

- `crates/cli/src/main.rs`

现在：

- `print_trace_summary(...)` 会打印 `trace_planner_rounds_consumed=...`
- `print_global_trace_query_result(...)` 会打印
  - `stats_planner_rounds_consumed_total=...`
  - `stats_consuming_traces=...`
  - baseline comparison 下对应的 baseline 数值

这样用户做：

- `xagents trace ...`
- `xagents trace-search ...`

时，不用再翻 node 详情就能看见 planner 真实成本。

## 这次新增和收紧了什么测试

### 1. 单条 summary 现在会验证 `planner_rounds_consumed`

文件：

- `crates/session/src/lib.rs`

我把现有 summary 相关测试都补上了新的断言：

- 普通 planner trace summary 应该是 `planner_rounds_consumed == 1`
- pure resumed queue continuation 的 summary 应该是 `planner_rounds_consumed == 0`

这能直接证明：

- consumed planner rounds 的累计逻辑没把 resumed continuation 算进去

### 2. aggregate 测试现在会验证全局累计值

文件：

- `crates/session/src/lib.rs`

在现有的：

- `aggregate_stats_support_time_buckets_and_top_n`

里新增断言：

- `planner_rounds_consumed_total == 3`
- `consuming_traces == 3`

这证明跨 session aggregate 也已经拿到了真实成本，而不是只会数 traces 数量。

## 这次刻意没做什么

这次没有继续做：

- 按 `planner_rounds_consumed` 过滤 traces
- 按成本区间排序 traces
- 新增专门的 “high planner cost” query 维度

原因很简单：

- 这一步先把 summary/aggregate 的基础成本字段做出来

只有这些字段先稳定，后面做过滤和排序才不会变成重复重算。

## 验证方式

这次实际跑过：

```bash
cargo test -p xagents-session --lib append_persists_trace_summary_index
cargo test -p xagents-session --lib planning_trace_nodes_expose_resume_queue_nodes
cargo test -p xagents-session --lib aggregate_stats_support_time_buckets_and_top_n
cargo test
```

## 给新手的两个补充知识点

### 1. summary 是“压缩后的事实”，不是“另一套独立真相”

像这次的 `planner_rounds_consumed`，并不是在 summary 层重新设计了一套成本模型。

它只是把事件里的：

- `consumed_planner_round`

累计成一个更容易消费的数字。

这才是好的 summary 设计：

- 好读
- 好查
- 但不脱离底层 source event

### 2. aggregate 指标最好来自 summary，而不是每次全量回扫事件

跨 session 搜索最容易犯的一个错误是：

- 每次 aggregate 都重新扫完整事件流

这样虽然“理论上最真实”，但代价高，而且会让 query 逻辑越来越重。

像这次这样让 aggregate 站在 `PlanningTraceSummary` 之上，有两个好处：

- 查询更轻
- 语义层次更清楚：event -> summary -> aggregate

只要 summary 的重建逻辑是可靠的，aggregate 就可以保持又快又稳。
