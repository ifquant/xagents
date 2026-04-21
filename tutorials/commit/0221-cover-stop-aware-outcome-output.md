# 0221 覆盖 stop-aware outcome 输出行

## 背景

`stop_aware_outcome` 是把 stop-aware resumed confirmation 行为汇总成结果侧分类的 typed 维度。`trace-search` 会在 current、baseline 和 delta 三个位置输出：

- `stats_stop_aware_outcome_<outcome>`
- `baseline_stats_stop_aware_outcome_<outcome>`
- `delta_stop_aware_outcome_<outcome>`

前几轮已经覆盖 stop reason、dominant stop reason、confirmation source 和 dominant confirmation pattern。这次继续把 stop-aware outcome 这一组展示层输出键锁住。

## 本次修改

- 新增 `stop_aware_outcome_count_lines(...)`
- 新增 `stop_aware_outcome_baseline_count_lines(...)`
- 新增 `stop_aware_outcome_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

测试使用 `history-based-clean-stop` 和 `repeated-continuation-preserving-stop` 两个真实语义 key，而不是随便构造占位字符串。这样能同时保护输出前缀和 stop-aware outcome 的可读 key 形态。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli stop_aware_outcome
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
