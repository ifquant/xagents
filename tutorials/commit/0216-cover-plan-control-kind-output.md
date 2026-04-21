# 0216 覆盖 plan control kind 输出行

## 背景

`plan_control_kind` 是 planner/control artifact 的 typed metadata，`trace-search` 会在 current、baseline 和 delta 三个位置输出：

- `stats_plan_control_kind_<kind>`
- `baseline_stats_plan_control_kind_<kind>`
- `delta_plan_control_kind_<kind>`

前一轮已经覆盖 `resume_provenance`，这次继续把相邻的 planner control 维度也锁住，避免 CLI 输出键和 typed metadata 名称脱节。

## 本次修改

- 新增 `plan_control_kind_count_lines(...)`
- 新增 `baseline_plan_control_kind_count_lines(...)`
- 新增 `plan_control_kind_delta_lines(...)`
- `print_global_trace_query_result(...)` 改为通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 `plan_control_kind` 这一组 map 输出，不顺手抽全部 typed map。这样每个测试都对应一个业务维度，后续输出键漂移时能直接看出是哪条分析轴变化了。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli plan_control_kind
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
