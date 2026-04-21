# 0211 覆盖 non-consuming resumed 输出行

## 背景

`trace-search` aggregate 输出里，non-consuming resumed 统计和 status-answer 统计属于同一类“行为已经落地、CLI 需要稳定展示”的字段：

- `stats_non_consuming_resumed_total`
- `stats_non_consuming_resumed_traces`
- `baseline_stats_non_consuming_resumed_total`
- `baseline_stats_non_consuming_resumed_traces`

上一轮已经给 status-answer 行做了 helper 和单测，这次继续用同样方式补齐 non-consuming resumed，避免同一段 formatter 一半有测试、一半没有测试。

## 本次修改

- 新增 `non_consuming_resumed_lines(...)`
- 新增 `baseline_non_consuming_resumed_lines(...)`
- `print_global_trace_query_result(...)` 改为通过 helper 打印对应行
- 新增 current / baseline 两个单测锁住输出格式

## 取舍

这次仍然不整体重构 `print_global_trace_query_result(...)`。当前目标是稳定几个核心 typed behavior 的 CLI 行格式，而不是把所有 aggregate 输出都抽成统一渲染层。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli non_consuming_resumed_output_lines_are_stable
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
