# 背景

上一片已经在 `crates/session` 证明：旧版 `SessionCompaction` 如果带着旧版嵌套 `SessionMemoryPacket`，`FileSessionStore::resume(...)` 仍能稳定恢复。

但 runtime 真正消费的是 `resume_context()`。如果这一层没有锁住，兼容性仍然可能在“恢复成功，但 planner prompt 没带上 memory packet”这种位置悄悄退化。

# 主要目标

补一条 `crates/runtime` 的测试，确认 legacy compaction 的嵌套旧 memory packet 能继续穿过 runtime 的 resumed context 消费链路。

# 改动概览

这次只改了两处：

- `crates/runtime/src/lib.rs`
- `tutorials/commit/0320-cover-runtime-legacy-compaction-nested-memory-packet.md`

新增测试 `resume_context_accepts_legacy_compaction_with_nested_legacy_memory_packet()`，它会：

1. 手工写入最小 `SessionStarted` 和 snapshot
2. 直接写入一个旧版 compaction JSON
3. 让这个 compaction 内部带旧版 `memory_packet`
4. 调用 `AgentRuntime::resume_context(...)`

然后断言：

- `context.summary` 仍是 compaction summary
- `context.memory_packet` 里的旧字段能恢复
- 新增 typed resumed fields 都回落默认值
- `planner_prompt_for(...)` 里还能看到恢复出的 memory packet 信息

# 关键知识

`session` 层证明的是“能恢复记录”，`runtime` 层证明的是“恢复后的记录还能被运行时继续消费”。两层都要测，才能说明真实 resumed 链路没有断。

# 补充知识

对 agent 系统来说，`resume_context()` 是一个很关键的边界：它把持久化状态重新包装成 planner 可用上下文。很多 legacy 兼容回归，并不是发生在磁盘读取阶段，而是发生在“读出来以后重新组装上下文”这一步。

# 验证

本次验证命令：

```bash
cargo test -p xagents-runtime resume_context_accepts_legacy_compaction_with_nested_legacy_memory_packet
cargo fmt --check
cargo test -p xagents-runtime --lib
```

# 未覆盖项

这次没有继续扩 direct-resume shortcut，也没有新增 planner/router 对这种 legacy context 的专门策略断言；只覆盖 runtime 的 resumed context 消费主链。
