# 0239 覆盖 session 命令输出

## 背景

前几轮已经把 trace、trace summary、trace query 和 aggregate 输出都抽成了可测试 formatter。CLI 里还剩 `run` / `continue` 的 session handle 输出，以及 `resume` 的 session/context 摘要直接散落在命令分支里。

这次把这些输出也收敛成纯函数，方便后续调整 session 字段时用单测锁住 CLI 契约。

## 本次修改

- 新增 `session_handle_lines(...)`，统一 `run` 和 `continue` 的 `session_id` / `state` / final output 输出。
- 新增 `resumed_session_lines(...)`，统一 `resume` 命令的 session record、snapshot、compaction 和 resumed context 输出。
- `Run`、`Continue`、`Resume` 命令分支改为只逐行打印 formatter 结果。
- 新增单测覆盖 session handle 输出和 resumed session 输出顺序。

## 取舍

这次不改变 runtime/session 的 resume 行为，也不调整字段含义，只把 CLI 输出组装从命令分支里提出来。

一个小知识点：当两个命令输出同一种结构时，优先抽一个共享 formatter。这样 `run` 和 `continue` 不会因为未来单边修改而出现格式漂移。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli session_
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
