# 0194 打印 baseline status-answer 统计

## 背景

`trace-search` 的 comparison 输出会打印当前窗口的：

- `stats_status_answer_total`
- `stats_status_answer_traces`

`PlanningTraceAggregateStats` 的 baseline stats 里也有同名字段。但 CLI 在 comparison 分支里只打印了 baseline 的 planner、non-consuming resumed、resumed append 和 typed count maps，漏掉了 baseline status-answer totals。

这会让用户比较两个时间窗口时，只能看到当前窗口的 status-answer 量，不能直接看到 baseline 对照值。

## 本次修改

- 在 CLI comparison 输出中补充：
  - `baseline_stats_status_answer_total`
  - `baseline_stats_status_answer_traces`

## 取舍

这次只补 CLI 可见性，不改 session 聚合逻辑。baseline stats 里原本已经有这些字段。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
```

