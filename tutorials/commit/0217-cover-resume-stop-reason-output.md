# 0217 覆盖 resume stop reason 输出行

## 背景

`resume_stop_reason` 是 stop-aware resumed confirmation 主线里的直接 stop provenance。`trace-search` 会在 current、baseline 和 delta 三个位置输出：

- `stats_resume_stop_reason_<reason>`
- `baseline_stats_resume_stop_reason_<reason>`
- `delta_resume_stop_reason_<reason>`

前几轮已经覆盖了 resumed append state、resume provenance 和 plan control kind。这次继续把 stop reason 本身的 CLI 输出键锁住，避免行为层已经 typed 化，展示层却在 formatter 整理时漂移。

## 本次修改

- 新增 `resume_stop_reason_count_lines(...)`
- 新增 `baseline_resume_stop_reason_count_lines(...)`
- 新增 `resume_stop_reason_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 `resume_stop_reason`，不顺手处理 dominant stop reason。两者虽然相邻，但语义不同：前者是直接 stop reason，后者是 memory/context 重建后的 dominant signal，分开提交更容易审查。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli resume_stop_reason
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
