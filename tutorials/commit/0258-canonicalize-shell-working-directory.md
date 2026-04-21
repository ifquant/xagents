# 0258 规范化 shell 工作目录

## 背景

前面已经把默认 profile 和 tool spec 的 shell 自动批准关掉了。shell 现在必须由实验 profile 显式 opt-in 才能自动执行。

但 shell 真正执行时仍直接使用传入的 `working_dir`：

```rust
Command::new("sh").current_dir(working_dir)
```

这意味着调用方传入 symlink workspace 或非目录路径时，shell 的执行目录语义不够明确。既然 shell 是执行类工具，进入子进程前应该先确认 workspace root。

## 本次修改

- 新增 `canonical_workspace_root(...)` helper。
- `resolve_workspace_path(...)` 复用这个 helper，避免重复写 working dir canonicalize 逻辑。
- `run_shell(...)` 在启动 `sh -lc` 前先 canonicalize 工作目录，并拒绝非目录 working dir。
- `run_search(...)` 也复用同一个 canonical workspace root。
- 新增 `shell_runs_from_canonical_working_directory`，验证 symlink workspace 下 `pwd` 返回真实 canonical 目录。
- 新增 `shell_rejects_file_working_directory`，验证工作目录是普通文件时 shell 执行会失败。

## 取舍

这次不限制 shell 命令本身能做什么；shell 仍然是显式 opt-in 的执行工具。收口点只在“子进程从哪个目录启动”。

一个小知识点：权限边界里，`current_dir` 也是输入。即使命令需要 opt-in，子进程的 cwd 仍应该先规范化，否则日志、路径输出和后续工具解析会出现不稳定语义。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-tools shell_
cargo test -p xagents-tools
cargo test -p xagents-runtime full_shell_flow_persists_session
cargo test -p xagents-runtime search_turn_can_schedule_follow_up_read
```
