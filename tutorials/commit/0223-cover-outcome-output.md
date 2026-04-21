# 0223 覆盖 outcome 输出行

## 背景

上一轮覆盖了通用 aggregate 里的 `path` 输出。这次继续覆盖相邻的结果维度 `outcome`：

- `stats_outcome_<outcome>`
- `baseline_stats_outcome_<outcome>`
- `delta_outcome_<outcome>`

这些行用来比较当前窗口和 baseline 窗口里的 trace 收尾结果分布，比如 `message_merged` 和 `status_answered`。

## 本次修改

- 新增 `outcome_count_lines(...)`
- 新增 `outcome_baseline_count_lines(...)`
- 新增 `outcome_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 `outcome`，没有顺手覆盖 `group` 和 `bucket`。三者虽然都是 map 输出，但服务的分析问题不同，分开提交更容易定位输出格式漂移。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli outcome_
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
