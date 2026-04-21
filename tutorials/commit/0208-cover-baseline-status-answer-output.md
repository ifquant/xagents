# 0208 覆盖 baseline status-answer 输出行

## 背景

`trace-search` comparison 已经会打印 baseline 的 status-answer 统计：

- `baseline_stats_status_answer_total`
- `baseline_stats_status_answer_traces`

但 CLI 单测主要覆盖参数校验和 help 文案，没有直接锁住这两个输出行。直接测试 stdout 成本较高，因此这次采用更小的方式：把这两行的格式抽成 pure helper，再用单测覆盖 helper 输出。

## 本次修改

- 新增 `baseline_status_answer_lines(...)`
- `print_global_trace_query_result(...)` 通过这个 helper 打印 baseline status-answer 行
- 新增单测验证输出格式稳定

## 取舍

这次只覆盖最近容易漏的 baseline status-answer 输出，不重构整个 `print_global_trace_query_result(...)`。后续如果要系统性测试全部 trace-search 输出，可以再把整个 global trace formatter 抽成 line builder。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
```

