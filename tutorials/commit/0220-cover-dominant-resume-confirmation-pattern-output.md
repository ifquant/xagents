# 0220 覆盖 dominant resume confirmation pattern 输出行

## 背景

`dominant_resume_confirmation_pattern` 是 resumed confirmation 的组合主模式，通常把 source 和 control kind 合成一个可聚合键。`trace-search` 会在 current、baseline 和 delta 三个位置输出：

- `stats_dominant_resume_confirmation_pattern_<pattern>`
- `baseline_stats_dominant_resume_confirmation_pattern_<pattern>`
- `delta_dominant_resume_confirmation_pattern_<pattern>`

上一轮覆盖了 `resume_confirmation_source`，这次覆盖 dominant pattern，保证 source 单维度和组合主模式都具备 CLI 输出格式保护。

## 本次修改

- 新增 `dominant_resume_confirmation_pattern_count_lines(...)`
- 新增 `dominant_resume_confirmation_pattern_baseline_count_lines(...)`
- 新增 `dominant_resume_confirmation_pattern_delta_lines(...)`
- `print_global_trace_query_result(...)` 通过这些 helper 打印 current / baseline / delta 行
- 新增 count 和 delta 输出格式单测

## 取舍

测试里保留了包含 `source:...|control_kind:...` 的完整 pattern 字符串。这样可以直接保护组合键中的分隔符和前缀，而不是只测试一个过于简单的占位 key。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli dominant_resume_confirmation_pattern
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
