# 0262 让 search 从 canonical workspace root 执行

## 背景

前面的安全收口已经让 `search` 在调用 `rg` / `grep` 前先完成两件事：

- canonicalize 并校验用户传入的搜索路径必须留在 workspace 内。
- 把校验后的路径转回 workspace-relative path，保持后续 follow-up read 可以继续消费相对路径。

但底层命令的 `current_dir` 仍然使用原始 `working_dir`。如果调用方传入的是 workspace symlink，这通常也能工作，但语义不如 shell 路径一致：shell 已经改成从 canonical workspace root 执行。

## 本次修改

- `run_search(...)` 继续用 canonical root 计算 workspace-relative search path。
- `rg` 和 fallback `grep` 的 `current_dir` 改为 canonical root。
- 新增 `search_runs_from_canonical_working_directory`，覆盖 symlink workspace 下的搜索输出。
- README 同步说明 search 的底层命令也会在 canonical workspace root 下执行。

## 取舍

这次不改变 search 输出格式，仍然保留相对路径。这样 runtime 的 follow-up read 不需要重新适配，用户看到的 trace 也不会突然变成绝对路径。

一个小知识点：canonicalize 不只是为了判断路径是否越界，也能统一子进程的执行视角。校验用 canonical root，执行也用 canonical root，才能避免“验证的是一个目录，命令跑在另一个路径表达上”的语义缝隙。

## 验证

```bash
cargo test -p xagents-tools search_runs_from_canonical_working_directory
```
