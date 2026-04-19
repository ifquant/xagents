## 背景

上一轮已经把 `ResumeProvenance` 推进到了 query 过滤层：

- `trace`
- `trace-search`
- `PlanningTraceSummary`

所以你已经能查出“只看 `LowBudgetStatusFollowUpConfirmation` 的 traces”。  
但如果问题变成：

- 哪种 resumed continuation heuristic 在最近一批 traces 里更常出现？
- 当前窗口相对 baseline，哪种 provenance 变多了、哪种变少了？

那还得把筛选后的结果自己再数一遍。

## 主要目标

把 `resume_provenance` 再推进到 aggregate/comparison 统计层，让 cross-session 查询直接给出 provenance 分布和 delta。

这一步仍然不改 runtime 行为，只是把已有 query 面的数据利用起来。

## 改动概览

- `crates/session/src/lib.rs`
  - `PlanningTraceAggregateStats` 新增 `resume_provenance_counts`
  - `PlanningTraceAggregateComparison` 新增 `resume_provenance_deltas`
  - `aggregate_trace_stats(...)` 会累计每种 provenance 的 trace 数
  - compare-window 模式会对 provenance counts 做 delta
  - `search_supports_compare_window_deltas` 现在也覆盖 provenance delta
- `crates/cli/src/main.rs`
  - `trace-search` 输出会直接打印 provenance aggregate 和 provenance delta
- `README.md`
  - 同步说明 provenance 已经进入 aggregate/comparison 输出

## 关键知识

### 过滤和 aggregate 是两层不同能力

`--resume-provenance LowBudgetStatusFollowUpConfirmation` 解决的是：

- 我只想看这类 trace

aggregate 解决的是：

- 在当前结果集合里，这类 provenance 一共有多少
- 跟 baseline 相比，变化是多少

如果只做过滤，不做 aggregate，趋势判断仍然要靠人手工统计。  
所以 provenance 能过滤之后，下一步最自然就是把它补进 aggregate。

### provenance delta 很适合做 heuristic 调参观察

像：

- `ExplicitContinue`
- `LowBudgetPreplannedWrapUp`
- `LowBudgetStatusFollowUpConfirmation`

本质上都代表不同 resumed continuation heuristic 的命中来源。  
一旦 aggregate 层能直接给出 delta，你就能更快判断：

- 最近的策略变更是不是让某个 heuristic 过度触发
- 某条 heuristic 是否几乎没命中，值得回收

## 补充知识

### aggregate 最好复用已有 summary，而不是重新扫 detail event

当前 provenance 已经进入了 `PlanningTraceSummary`。  
所以这次 aggregate 只需要统计 summary 字段，不需要重新遍历每条 trace 的 detail node。

这有两个好处：

1. 复杂度更低
2. query / aggregate / CLI 输出天然保持同一个“摘要视图”

这是 summary/index 层设计的价值：detail 负责完整还原，summary 负责稳定统计。

## 验证

执行了以下验证：

```bash
cargo test -p xagents-session --lib session_trace_query_filters_by_resume_provenance -- --nocapture
cargo test -p xagents-session --lib search_supports_compare_window_deltas -- --nocapture
cargo fmt
cargo test
```

## 未覆盖项

- 这次没有新增 provenance 的单独排序维度；aggregate 已经够支撑趋势分析
- 这次也没有把 provenance 推进到 UI/TUI，只覆盖了 session query 和 CLI 文本输出
