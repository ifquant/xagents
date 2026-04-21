# 0235 覆盖 trace summary 输出组合

## 背景

前几轮已经分别锁住了 trace identity、context、resume signal、counter、raw trace header 和 raw trace node 的输出格式。

这次补上组合层：`trace summary` 和 `session trace summary`。这样 CLI 的 summary 输出顺序不只依赖人工观察，而是有单测直接约束。

## 本次修改

- 新增 `trace_summary_lines(...)`，统一组合 trace identity、context、observation/resume 计数、resume signal 和 counter 行。
- 新增 `session_trace_summary_lines(...)`，在 trace summary 前加上 `session_id`。
- `print_trace_summary(...)` 和 `print_session_trace_summary(...)` 只负责逐行打印，不再自己拼输出顺序。
- 新增单测覆盖完整 summary 顺序，包括 stop-aware outcome 和 dominant stop reason 字段。

## 取舍

这次只调整 CLI formatter 的测试边界，不改变 trace summary 的数据来源、query 语义或 session 聚合逻辑。

一个小知识点：把 `println!` 前的字符串组装抽成纯函数后，测试可以直接比较 `Vec<String>`，避免为了捕获 stdout 引入额外测试复杂度。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_summary
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
