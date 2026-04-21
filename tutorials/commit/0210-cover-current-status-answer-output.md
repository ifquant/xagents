# 0210 覆盖当前窗口 status-answer 输出行

## 背景

上一轮已经把 comparison baseline 的 status-answer 输出抽成 helper 并加了测试：

- `baseline_stats_status_answer_total`
- `baseline_stats_status_answer_traces`

但当前窗口对应的两行仍然直接写在 `print_global_trace_query_result(...)` 里：

- `stats_status_answer_total`
- `stats_status_answer_traces`

这会让当前窗口和 baseline 窗口的格式稳定性不对称。后续如果继续调整 `trace-search` 输出，baseline 行有单测保护，当前窗口行却可能被误改。

## 本次修改

- 新增 `status_answer_lines(...)`
- `print_global_trace_query_result(...)` 通过这个 helper 打印当前窗口 status-answer 行
- 新增单测验证当前窗口输出格式

## 取舍

这次只处理 status-answer 这一组最近刚被补齐的统计行，没有把整个 CLI formatter 改成统一 line builder。原因是 `print_global_trace_query_result(...)` 已经很大，贸然整体重构容易把一个输出格式稳定性补丁变成大范围 snapshot 变更。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli current_status_answer_output_lines_are_stable baseline_status_answer_output_lines_are_stable
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
