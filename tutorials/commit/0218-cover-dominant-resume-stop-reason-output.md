# 0218 覆盖 dominant resume stop reason 输出行

## 背景

上一轮覆盖的是直接 `resume_stop_reason`。这次覆盖相邻但语义更高一层的 `dominant_resume_stop_reason`：

- `stats_dominant_resume_stop_reason_<reason>`
- `baseline_stats_dominant_resume_stop_reason_<reason>`
- `delta_dominant_resume_stop_reason_<reason>`

这个字段代表从 memory / context 重建后当前恢复链的 dominant stop interpretation。它已经进入 query / aggregate / comparison 主路径，因此 CLI 输出键也需要有单测保护。

## 本次修改

- 新增 `dominant_resume_stop_reason_count_lines(...)`
- 新增 `dominant_resume_stop_reason_baseline_count_lines(...)`
- 新增 `dominant_resume_stop_reason_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

这次没有合并 `resume_stop_reason` 和 `dominant_resume_stop_reason` 的 helper。两者输出前缀不同、语义不同，显式 helper 能让测试名称和业务维度保持一一对应。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli dominant_resume_stop_reason
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
