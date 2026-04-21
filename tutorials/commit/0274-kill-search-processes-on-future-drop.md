# 0274 搜索进程随 future drop 终止

## 背景

上一轮把 shell 工具改成 `kill_on_drop(true)`，保证 runtime timeout 丢弃执行 future 时，底层 `sh` 不会继续脱管运行。继续检查 tools crate 时，发现 search 工具也会启动外部进程：

- 优先执行 `rg`
- 如果 `rg` 启动失败，再 fallback 到 `grep`

这两条路径同样需要跟随 future drop 终止。否则一次超时的搜索可能在 runtime 已经进入 timeout/replanning 后继续占用 CPU 或 IO。

## 本次修改

- 新增 `BasicToolExecutor::kill_on_drop_command(...)` helper。
- shell、`rg`、`grep` 都通过同一个 helper 创建 `tokio::process::Command`。
- 保持原来的搜索参数、工作目录 canonicalization 和 fallback 语义不变。

## 设计原则

timeout policy 属于 runtime，但外部进程生命周期属于 tools。只要 tools crate 负责启动子进程，就应该明确子进程在 future drop 时的行为，不能默认依赖调用方知道每个工具内部用了哪些外部程序。

这次没有改变搜索超时时间，也没有给 search 单独加 policy；它只是让 runtime 已有的 timeout/cancellation 语义真正传递到 `rg`/`grep` 进程。

## 验证

```bash
cargo test -p xagents-tools
cargo clippy -p xagents-tools --all-targets --all-features -- -D warnings
```
