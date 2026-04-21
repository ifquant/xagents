# 0224 覆盖 grouped 输出行

## 背景

`grouped_counts` 是 `trace-search --group-by ...` 的通用聚合输出。它会在 current、baseline 和 delta 三个位置打印：

- `stats_group_<group>`
- `baseline_stats_group_<group>`
- `delta_group_<group>`

上一轮覆盖了 `outcome`。这次继续覆盖 grouped 输出，特别是包含 `path:model|outcome:...` 这种复合 key 的格式。

## 本次修改

- 新增 `grouped_count_lines(...)`
- 新增 `grouped_baseline_count_lines(...)`
- 新增 `grouped_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

测试保留了带 `|` 分隔的复合 group key。这样可以保护 `trace-search` 复合分组输出的真实形态，而不是只测试单词 key。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli grouped_
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
