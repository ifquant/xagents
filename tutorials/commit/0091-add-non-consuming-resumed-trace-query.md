## 背景

上一提交已经把 `non_consuming_resumed` 推进到了事件协议和 trace node：

- resumed status-check 会显示成 `resume-observe`
- prepared continuation 会显示成 `prepared-resume-observe`

但如果只停在 node 视图，这层语义还是偏“人工读 trace”。

真正要让它变成 Claude Code 风格 continuation 的可运维控制面，还得再往前一步：

- summary 要记住这类回合出现过多少次
- query 要能直接筛出来
- aggregate 要能直接统计出来

这一提交就是补这层最小查询面。

## 主要目标

- `PlanningTraceSummary` 记录 `non_consuming_resumed_count`
- `PlanningTraceQuery` 支持按这个计数过滤
- `PlanningTraceSort` 支持按这个计数排序
- aggregate stats 统计这类恢复回合的总量和命中 trace 数

## 改动概览

- `crates/session/src/lib.rs`
  - `PlanningTraceSummary` 新增 `non_consuming_resumed_count`
  - `PlanningTraceQuery` 新增：
    - `non_consuming_resumed_min`
    - `non_consuming_resumed_max`
  - `PlanningTraceSort` 新增：
    - `NonConsumingResumed`
  - `PlanningTraceAggregateStats` 新增：
    - `non_consuming_resumed_total`
    - `non_consuming_resumed_traces`
  - summary 回放逻辑现在会从：
    - `CoordinatorObservationRecorded.non_consuming_resumed`
    - `PlannerDecisionRecorded.non_consuming_resumed`
    里累计计数
- `crates/cli/src/main.rs`
  - `trace` / `trace-search` 新增两个过滤参数
  - CLI summary / aggregate 输出新增对应字段
- `README.md`
  - 补充 query 参数和 summary/aggregate 语义说明

## 关键知识

### 1. 为什么这里记录的是 `count`，不是单纯的布尔值

布尔值只能回答：

- 有没有出现过一次

但 continuation 质量经常需要回答更细的问题：

- 这是偶尔有一次恢复问状态，还是整个 trace 都在频繁走 non-consuming resumed turn

所以这里直接记录 `count` 更稳。后续如果真只想做布尔筛选，也可以通过：

- `min >= 1`

来表达。

### 2. `resume_count` 和 `non_consuming_resumed_count` 不是一回事

这两个很容易混淆：

- `resume_count`
  - 统计的是 `TaskQueueRecorded { action = Resume }`
  - 更偏“恢复后继续跑旧 queue”
- `non_consuming_resumed_count`
  - 统计的是恢复场景下、不消耗 planner round 的 observe/decision
  - 既可以是 direct resume queue continuation
  - 也可以是 resumed status-check

所以它们是互补维度，不应合并。

## 补充知识

### 排序语义最好和过滤维度成对出现

如果一个字段能过滤但不能排序，常常还得把结果拉出来再人工扫一遍。

这次加 `NonConsumingResumed` 排序，就是为了能直接回答：

- 哪些 trace 最像“恢复续跑驱动”的 traces

这种问题。

## 验证

本次实际跑过：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_and_sorts_by_non_consuming_resumed_count -- --nocapture
cargo test -p xagents-session --lib aggregate_stats_support_time_buckets_and_top_n -- --nocapture
```

提交前还会补跑：

```bash
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增专门的 `--has-non-consuming-resumed` 布尔参数
- 这次没有把 `non_consuming_resumed_count` 单独做成 grouped dimension
- 这次没有让 runtime policy 直接基于这个统计结果做自适应调度

