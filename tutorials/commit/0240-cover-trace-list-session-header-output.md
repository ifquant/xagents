# 0240 覆盖 trace list session header 输出

## 背景

上一轮覆盖了 `run`、`continue` 和 `resume` 的 session 命令输出。继续扫描 CLI 后，`trace` 的 list/query 分支还保留了一处直接打印 `session_id`。

这次把它也抽成小 formatter，让 trace list 输出入口和其他 CLI 输出一样可以被单测锁住。

## 本次修改

- 新增 `trace_list_session_header_lines(...)`。
- `Trace` list/query 分支改为通过该 helper 打印 session header。
- 新增单测覆盖 `session_id=<id>` 输出格式。

## 取舍

这次只覆盖 trace list 的 session header，不改变 trace query、summary 或 raw trace 输出。

一个小知识点：即使只有一行输出，也可以抽成纯函数测试。这样后续如果想给 list header 增加额外字段，可以在同一个 helper 里维护顺序。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli trace_list_session_header
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
