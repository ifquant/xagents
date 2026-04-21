# 0236 覆盖 trace query result 输出组合

## 背景

上一轮把单条 trace summary 和 session trace summary 的输出组合抽成了纯 formatter。这次继续沿着 CLI 输出主线，覆盖 `trace-search` 的查询结果头部和全局 aggregate 输出组合。

`trace-search` 是排查 resumed confirmation / stop-aware 行为的主要入口之一。如果 `total`、`offset`、`returned`、aggregate 统计或 comparison 标记输出漂移，用户很容易误读查询结果。

## 本次修改

- 新增 `trace_query_result_lines(...)`，稳定单 session query result 的 `total` / `offset` / `returned` 输出。
- 新增 `global_trace_query_result_lines(...)`，统一全局 query result header、aggregate stats 和可选 comparison 输出。
- 新增 `aggregate_stats_lines(...)` 和 `aggregate_comparison_lines(...)`，让全局输出顺序集中在纯函数里。
- `print_trace_query_result(...)` 和 `print_global_trace_query_result(...)` 只负责逐行打印。
- 新增单测覆盖普通 query result、global result 和 comparison result 的输出顺序。

## 取舍

这次只收紧 CLI formatter 的可测试性，不新增 query filter、group-by 维度，也不改变 session 侧统计计算。

一个小知识点：把全局输出拆成 `aggregate_stats_lines` 和 `aggregate_comparison_lines` 后，后续新增统计维度时只需要在一个组合点维护输出顺序，避免 `println!` 分散导致测试遗漏。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_query_result
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
