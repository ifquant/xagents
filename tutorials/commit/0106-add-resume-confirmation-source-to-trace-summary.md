## 背景

前几轮里，`xagents` 已经把恢复续跑的来源细分成了多种 `ResumeProvenance`，例如：

- 显式 `continue`
- low-budget 的状态确认续跑
- history-based 的状态确认续跑

这对 runtime 很有用，因为 runtime 需要知道为什么可以直接恢复 unfinished queue。

但从 session trace 和 query 角度看，只暴露 `ResumeProvenance` 还不够顺手。因为很多时候我们真正想问的是：

- 这次恢复确认是 `LowBudget` 还是 `HistoryBased`？
- 这种确认来源在一批 traces 里出现了多少次？
- baseline 和当前窗口里，哪种确认来源在增减？

如果每次都靠外层工具去重新解释 provenance 名字，query 层就还是太弱。

## 主要目标

这次提交的目标很明确：

1. 在 `session` summary/query/aggregate 里新增显式 `ResumeConfirmationSource`
2. 让 CLI 能直接按这个字段过滤和展示
3. 保持 runtime 行为不变，只加强 replay / summary / query 的可读性和可检索性

也就是说，这次不是在改“怎么恢复”，而是在改“怎么把恢复原因更清楚地暴露出来”。

## 改动概览

这次主要动了 4 个位置：

### 1. `crates/session/src/lib.rs`

新增了：

- `ResumeConfirmationSource`
  - `LowBudget`
  - `HistoryBased`

并把它接进：

- `PlanningTraceSummary`
- `PlanningTraceQuery`
- `PlanningTraceAggregateStats`
- `PlanningTraceAggregateComparison`

同时，`PlanningTraceSummary::apply_event(...)` 在处理：

- `ExecutionEvent::TaskQueueRecorded`
- 且 `queue_update_action == Resume`

时，会根据 `resume_provenance` 自动推导出 `resume_confirmation_source`。

这样 summary 一旦生成，后面的查询和聚合就不用再反复推导。

### 2. `crates/cli/src/main.rs`

CLI 新增了：

- `--resume-confirmation-source`

而且会在输出里直接打印：

- `trace_resume_confirmation_source=...`
- `stats_resume_confirmation_source_*`
- `baseline_stats_resume_confirmation_source_*`
- `delta_resume_confirmation_source_*`

这让 trace-search 的 aggregate 输出第一次可以直接看“哪类恢复确认来源在变多”。

### 3. `README.md`

README 同步补了两层信息：

- 当前系统已经显式暴露 `resume_confirmation_source`
- `trace` / `trace-search` 支持按它过滤，并输出相应 aggregate stats

### 4. 测试

这次补了两类测试：

- `session_trace_query_filters_by_resume_confirmation_source`
  - 直接验证 query 可以按 `HistoryBased` 过滤
- aggregate compare 断言
  - 验证 `resume_confirmation_source_counts`
  - 验证 `resume_confirmation_source_deltas`

## 关键知识

### 为什么不能只保留 `ResumeProvenance`

因为 `ResumeProvenance` 更像 runtime 视角的“完整原因”。

例如：

- `LowBudgetStatusFollowUpConfirmation`
- `HistoryBasedStatusFollowUpConfirmation`

这两个名字里既包含“这是确认续跑”，也包含“为什么允许确认续跑”。

但 summary/query 层很多时候只关心其中一个维度，也就是：

- 确认来源属于哪一类？

把这个维度提炼成单独字段，有两个好处：

1. query 更稳定
2. aggregate 更容易横向比较

这是一种典型的“运行时原因”和“分析维度”分离。

## 补充知识

### 补充 1：什么时候适合在 summary 里做派生字段

如果一个值：

- 已经能从底层事件稳定推导
- 会被频繁查询、排序、聚合
- 每次临时推导都让上层逻辑变脆

那就很适合在 summary 层存成派生字段。

`resume_confirmation_source` 就属于这种情况。

### 补充 2：为什么这次没有去改 runtime

因为这次需求的重心是：

- replay 更清楚
- query 更直接
- aggregate 更好比较

这些都属于 session / CLI / docs 这一层。

如果把 runtime 也一起改进来，提交边界就会变宽，验证成本也会上升。对这种“总结维度补强”类改动，收窄在 query/reporting 层更稳。

## 验证

这次实际跑过：

```bash
cargo test -p xagents-session --lib
cargo fmt
cargo test
```

重点覆盖：

- `PlanningTraceSummary` 初始化和索引回放
- `resume_confirmation_source` 过滤
- aggregate comparison 中的 source 计数与 delta
- CLI 参数和输出路径的编译联通性

## 未覆盖项

这次故意没做：

- 不修改 runtime 的 resumed continuation 行为
- 不新增新的 `ResumeProvenance`
- 不把 `resume_confirmation_source` 再推到 core event schema
- 不扩展更多 confirmation source 分类

所以这次提交的定位很明确：

它是一次 trace/query 可观测性增强，而不是恢复策略行为变更。
