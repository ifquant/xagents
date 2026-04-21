# 0257 加固 search 工具参数传递

## 背景

`search` 工具已经会先通过 `resolve_workspace_path(...)` 校验 path，确认目标路径在工作目录内。

但执行 `rg` / `grep` 时还有两个细节不够严谨：

- 校验后没有使用 canonical path，而是继续把原始 path 传给子进程。
- pattern 前没有传 `--`，以 `-` 开头的搜索词可能被底层命令当成选项。

这类问题通常不是 Rust 类型系统能直接发现的，而是 shell / CLI 边界上的参数语义问题。

## 本次修改

- `run_search(...)` 保存 `resolve_workspace_path(...)` 返回的 canonical path。
- 调用底层命令前，把 canonical path 转回 workspace-relative path，保持 search 输出仍可被后续 follow-up read 消费。
- 调用 `rg` 时使用 `rg --line-number --color never -- <pattern> <workspace-relative-path>`。
- fallback 到 `grep` 时使用 `grep -R -n -- <pattern> <workspace-relative-path>`。
- 新增 `search_treats_dash_prefixed_pattern_as_data`，验证 `-needle` 会作为搜索数据而不是命令选项。
- 新增 `search_reports_workspace_relative_paths`，验证 search 输出不会把工作目录绝对路径泄漏给后续解析链。
- README 同步说明 `search` 的路径和 pattern 参数处理规则。

## 取舍

这次不改变 `filesystem` 的 read/list 行为，也不改变 `search` 的输出结构。路径仍按 workspace-relative 形式输出；变化点是这个相对路径来自 canonical 校验后的目标，而不是未校验的原始参数。

一个小知识点：调用 CLI 工具时，用户输入如果作为 pattern、文件名或其他位置参数传入，最好显式加 `--` 结束选项解析。否则 `-foo` 这类合法数据很容易变成命令参数。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-tools search_treats_dash_prefixed_pattern_as_data
cargo test -p xagents-tools search_
cargo test -p xagents-runtime search_turn_can_schedule_follow_up_read
cargo test -p xagents-tools
cargo clippy -p xagents-tools --all-targets --all-features -- -D warnings
```
