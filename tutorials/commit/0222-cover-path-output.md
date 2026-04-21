# 0222 覆盖 path 输出行

## 背景

前面几轮已经把 resumed / stop-aware 的 typed map 输出基本补上。剩余的通用 aggregate 输出里，`path` 是最基础的执行路径维度：

- `stats_path_<path>`
- `baseline_stats_path_<path>`
- `delta_path_<path>`

这些行用于比较不同执行路径在当前窗口和 baseline 窗口里的分布变化，也需要和 typed resumed 维度一样有输出格式保护。

## 本次修改

- 新增 `path_count_lines(...)`
- 新增 `path_baseline_count_lines(...)`
- 新增 `path_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 `path`，不顺手覆盖 `outcome`、`group` 和 `bucket`。这些通用维度虽然形态类似，但语义不同，分开提交可以保持每个测试对应一条分析轴。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli path_
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
