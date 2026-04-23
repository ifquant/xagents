# 0424 - `resume` / `continue` 入口边界收口

## 背景

`xagents` 的 Phase 2 目标不是再做一个“看起来能恢复”的 CLI 命令，而是把恢复态入口的职责分清楚。

这次要解决的核心问题是：`resume` 到底是不是只读回放，还是会顺手继续执行下一轮。最终决策是保留两条明确入口：

- `resume` 只做只读恢复和上下文重建
- `continue` 才把恢复态重新送回 runtime loop，继续产生执行事件

## 主要目标

- 固定 `resume` 为只读入口，不再继续执行。
- 固定 `continue` 为执行入口，恢复后继续追加事件。
- 用 runtime 测试把这条边界写成可验证契约。
- 让 CLI help 和 README 同步这条边界。
- 把本次决策写回主线计划，避免后续再反复讨论入口语义。

## 改动概览

- 在 `crates/runtime/src/lib.rs` 增加测试 `resume_session_is_read_only_while_continue_reenters_runtime_loop`。
- 测试里先调用 `resume_session(...)` 两次，确认事件数不变，说明只读回放不会追加事件。
- 再调用 `continue_session(...)`，确认新输入 `continued` 被真正执行。
- 最后再 `resume_session(...)`，确认事件数增加，并且事件流里同时包含 `SessionResumed` 和 `ContextWindowRestored`。
- 在 `crates/cli/src/main.rs` 更新 `Continue` / `Resume` 的文档注释，并补 CLI help 测试。
- 在 `README.md` 的 `resume` / `continue` 示例和 `session` 说明里明确边界。
- 在 `notes/claude-code-best-mainline-plan.md` 把 Phase 2 的 checklist 全部标记完成。

## 关键知识

`resume` 和 `continue` 虽然都和 session 恢复有关，但它们解决的是两类不同问题：

- `resume` 关心“把 session 读回来，恢复出可消费上下文”
- `continue` 关心“把恢复态再送进 runtime，让新的输入继续执行”

如果把这两个动作混在一起，后续就会出现两个问题：

1. 只想看上下文的人，会意外触发执行。
2. 想继续执行的人，不清楚究竟该走哪条入口。

因此这次不是做“更聪明的 resume”，而是把职责边界固定下来。

## 补充知识

CLI help 的文案不只是面子工程。对这种入口边界问题，help 文案本身就是契约的一部分，因为很多用户第一次接触命令时只会看 help，不会先读源码或 README。

同样地，README 里的示例也不能只写“可以恢复”，必须同时写清楚“会不会执行下一轮”。否则语义虽然在代码里已经分开了，文档还是会把人带回模糊状态。

## 验证

```bash
cargo test -p xagents-runtime --lib resume_session_is_read_only_while_continue_reenters_runtime_loop
cargo test -p xagents-cli --no-run
cargo fmt --check
```

## 未覆盖项

- 没有把 `resume` 改成会自动 re-enter runtime loop 的统一入口。
- 没有修改 session 存储协议本身。
- 没有改动 Phase 3 / Phase 4 的主线规划。
