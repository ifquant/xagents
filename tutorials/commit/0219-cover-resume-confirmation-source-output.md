# 0219 覆盖 resume confirmation source 输出行

## 背景

`resume_confirmation_source` 用来区分恢复确认来自 history-based 还是 low-budget 等路径。`trace-search` 会在 current、baseline 和 delta 三个位置输出：

- `stats_resume_confirmation_source_<source>`
- `baseline_stats_resume_confirmation_source_<source>`
- `delta_resume_confirmation_source_<source>`

前两轮已经覆盖 stop reason 和 dominant stop reason。这次继续把 confirmation source 这一条相邻 typed 维度锁住，避免 CLI 输出键和 session aggregate 字段漂移。

## 本次修改

- 新增 `resume_confirmation_source_count_lines(...)`
- 新增 `resume_confirmation_source_baseline_count_lines(...)`
- 新增 `resume_confirmation_source_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只覆盖 source，不覆盖 dominant confirmation pattern。source 是单独维度，dominant pattern 是 source + control-kind 的组合解释，拆开提交能保持测试语义更明确。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli resume_confirmation_source
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
