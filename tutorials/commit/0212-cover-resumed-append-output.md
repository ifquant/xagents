# 0212 覆盖 resumed append 输出行

## 背景

`trace-search` aggregate 输出里，resumed append 统计是 resumed confirmation 主线的重要观测面：

- `stats_resumed_append_total`
- `stats_resumed_append_traces`
- `baseline_stats_resumed_append_total`
- `baseline_stats_resumed_append_traces`

前两轮已经覆盖了 status-answer 和 non-consuming resumed 的 current / baseline 输出行。resumed append 和它们处在同一段 formatter 里，也应该用同样粒度锁住输出格式。

## 本次修改

- 新增 `resumed_append_lines(...)`
- 新增 `baseline_resumed_append_lines(...)`
- `print_global_trace_query_result(...)` 改为通过 helper 打印 current / baseline resumed append 行
- 新增 current / baseline 两个单测

## 取舍

这次只覆盖 total / traces 两个基础行，没有把 `resumed_append_state_counts` 一并抽出来。state counts 是 map 输出，测试方式应该和后续其他 typed count map 一起处理，避免把两个不同形态的 formatter 混在一刀里。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli resumed_append_output_lines_are_stable
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
