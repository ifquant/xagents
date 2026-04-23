# 0423 - Runtime 运行中 Compaction Checkpoint

## 背景

`xagents` 当前主线目标是先对齐 `claude-code-best` 的 runtime 行为链，而不是继续扩展 `protocol/schema` 下游清理。`claude-code-best` 的 `query.ts` 会在查询循环里执行自动压缩，并让当前 query 继续使用压缩后的上下文。`xagents` 此前已经能保存和消费 `SessionCompaction`，但触发点主要在 `finalize_session(...)`。

这次改动把 compaction checkpoint 接进 `run_session(...)` 的 turn loop，让长会话不必等到结束时才产生 compact memory。

## 主要目标

- 复用现有 `CompactionHook`，不新增协议类型。
- 复用现有 `CompactionRequested -> write_compaction -> CompactionCompleted` 事件顺序。
- 在每个 turn 完成后尝试 checkpoint。
- 防止同一个 `turns_completed` 窗口在 runtime loop 和 finalize 阶段重复 compact。
- 保持默认 `NoopCompactionHook` 行为不变。

## 改动概览

- 在 `crates/runtime/src/lib.rs` 增加 `try_compaction_checkpoint(...)`。
- 在 `run_session(...)` 中跟踪最近 compact 的 turn 数和 compaction seq。
- 在完成 turn 后调用运行中 checkpoint。
- 在 `finalize_session(...)` 中复用同一个 helper，并把最新 compaction seq 写回 snapshot。
- 增加 runtime 测试覆盖运行中 checkpoint 和 resume memory packet 消费。

## 关键知识

`SessionCompaction` 不是单纯的归档文件。`crates/session/src/lib.rs` 的 `SessionRecord::resumed_context()` 会读取 latest compaction，把 summary、active event window 和 memory packet 变成下一轮 planner prompt 的输入。

因此 compaction 的关键不是“写了一个 summary 文件”，而是它是否能改变后续 resume / continue 的行为输入。

## 补充知识

`cargo fmt --check` 成功时通常没有输出。脚本化验证时不要把“没有输出”误判为没有运行；要看命令退出码。

## 验证

```bash
cargo test -p xagents-runtime --lib
cargo test -p xagents-session --lib
cargo fmt --check
```

## 未覆盖项

- 没有新增 `protocol/schema` 字段。
- 没有改变 CLI 命令入口。
- 没有实现 `claude-code-best` 的完整 context collapse / reactive compact 机制。
