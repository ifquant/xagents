# 0273 shell 执行 future 被丢弃时终止进程

## 背景

runtime 会用 `timeout(profile.timeout_secs, execution)` 包住 worker/tool 执行。这个超时只能取消 Rust future；如果底层 shell 子进程没有跟随 future drop 终止，就可能出现一种危险状态：

- runtime 已经记录 timeout。
- 调用方以为工具执行结束。
- 但 `sh -lc ...` 仍在后台继续运行，并可能继续产生文件或副作用。

这对 shell 这种 Execute 工具尤其不合适。

## 本次修改

- `BasicToolExecutor::run_shell(...)` 创建 `tokio::process::Command` 时启用 `kill_on_drop(true)`。
- 新增测试 `shell_process_is_killed_when_execution_future_is_dropped`。
- 测试用 `timeout` 主动丢弃执行 future，然后等待超过 shell 原本的延迟写入时间，确认 marker 文件没有被后台进程创建。

## 边界说明

这次修改不是替代 runtime 的 timeout policy。runtime 仍负责决定超时时间、记录 timeout 事件和后续 replanning。tools 层负责保证：当上层取消 shell execution future 时，底层 shell 进程不会继续脱管运行。

一个小知识点：async timeout 通常只取消 future 本身。对于外部进程、网络连接、文件句柄这类资源，是否会随 future drop 清理，要看具体库和对象的 drop 语义。这里显式使用 `kill_on_drop(true)`，就是把这个语义固定下来。

## 验证

```bash
cargo test -p xagents-tools shell_process_is_killed_when_execution_future_is_dropped
cargo test -p xagents-tools shell_rejects_missing_command_argument
```
