# 0215 覆盖 resume provenance 输出行

## 背景

`resume_provenance` 是恢复路由里最基础的 typed signal 之一，`trace-search` 会在 current、baseline 和 delta 三个位置输出它：

- `stats_resume_provenance_<provenance>`
- `baseline_stats_resume_provenance_<provenance>`
- `delta_resume_provenance_<provenance>`

前一轮已经覆盖了 `resumed_append_state` 的 map 输出。这次继续用相同粒度锁住 `resume_provenance`，避免 CLI formatter 输出键在后续整理时漂移。

## 本次修改

- 新增 `resume_provenance_count_lines(...)`
- 新增 `baseline_resume_provenance_count_lines(...)`
- 新增 `resume_provenance_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次只处理 `resume_provenance`，没有把所有 typed map 合并成通用 renderer。这样可以继续保持每刀只覆盖一个语义维度，测试失败时也能直接定位是哪组输出键漂移。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli resume_provenance
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
