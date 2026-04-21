# 0213 覆盖 planner consumption 输出行

## 背景

`trace-search` aggregate 输出最前面的基础统计包含两类 planner consumption 指标：

- `stats_planner_rounds_consumed_total`
- `stats_consuming_traces`
- `baseline_stats_planner_rounds_consumed_total`
- `baseline_stats_consuming_traces`

前几轮已经把 non-consuming resumed、status-answer、resumed append 这些相邻行为统计抽成 helper 并加测试。planner consumption 是这组输出的头部字段，也应该具备同样的格式保护。

## 本次修改

- 新增 `planner_consumption_lines(...)`
- 新增 `baseline_planner_consumption_lines(...)`
- `print_global_trace_query_result(...)` 通过 helper 打印 current / baseline planner consumption 行
- 新增 current / baseline 两个单测

## 取舍

这次只覆盖基础 total / traces 行，不扩展到 map 型分布字段。这样可以继续保持每刀只锁一组输出格式，避免把 formatter 测试一次性扩成难维护的大 snapshot。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli planner_consumption_output_lines_are_stable
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
