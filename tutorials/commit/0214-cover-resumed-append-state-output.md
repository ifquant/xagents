# 0214 覆盖 resumed append state 输出行

## 背景

前一轮已经覆盖了 resumed append 的基础 total / traces 行。这次继续处理同一组行为信号的 map 型输出：

- `stats_resumed_append_state_<state>`
- `baseline_stats_resumed_append_state_<state>`
- `delta_resumed_append_state_<state>`

这些行用来区分 `none`、`single`、`multiple` 等 append state，是 stop-aware resumed confirmation 分析里判断 repeated append 的关键观测面。

## 本次修改

- 新增 `resumed_append_state_count_lines(...)`
- 新增 `baseline_resumed_append_state_count_lines(...)`
- 新增 `resumed_append_state_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增单测锁住 count 和 delta 输出格式

## 取舍

这次只覆盖 `resumed_append_state` 这一组 map 输出，没有顺手抽象所有 typed count map。原因是不同 map 的字段名和语义不同，先用窄 helper 锁住最相关的 resumed append state，可以避免一次性重构过多输出路径。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli resumed_append_state
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
