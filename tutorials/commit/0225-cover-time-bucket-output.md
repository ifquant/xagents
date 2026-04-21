# 0225 覆盖 time bucket 输出行

## 背景

`trace-search --bucket-size-ns ...` 会把 trace 按 `last_updated_at_ns` 切成时间桶。CLI 会在 current、baseline 和 delta 三个位置输出：

- `stats_bucket_<start-end>`
- `baseline_stats_bucket_<start-end>`
- `delta_bucket_<start-end>`

前几轮已经覆盖 `path`、`outcome` 和 `grouped` 这些通用 map 输出。这次继续把剩余的 time bucket map 输出锁住。

## 本次修改

- 新增 `time_bucket_count_lines(...)`
- 新增 `time_bucket_baseline_count_lines(...)`
- 新增 `time_bucket_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 bucket map 行，不处理 `stats_bucket_size_ns` 这个选项回显行。前者是分布统计，后者是配置回显，分开提交更清楚。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli time_bucket
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
