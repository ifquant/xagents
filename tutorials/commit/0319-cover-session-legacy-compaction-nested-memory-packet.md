# 背景

上一片已经在 `crates/core` 把 `SessionCompaction -> SessionMemoryPacket` 的嵌套 legacy 默认值契约补齐了，但那一层只证明“协议结构能反序列化”。

真正对用户有意义的是：`FileSessionStore::resume(...)` 读到这种旧 compaction 文件时，能不能把内层旧 memory packet 也稳定恢复出来，并继续被 resumed context 消费。

# 主要目标

补一条 `crates/session` 的 replay 测试，直接覆盖“旧版 compaction 文件里带着旧版 memory packet”这一条恢复链路。

# 改动概览

这次只改了两处：

- `crates/session/src/lib.rs`
- `tutorials/commit/0319-cover-session-legacy-compaction-nested-memory-packet.md`

新增测试 `resume_accepts_legacy_compaction_with_nested_legacy_memory_packet()`，它会：

1. 先写入最小 session started + snapshot
2. 再直接写入一个旧版 compaction JSON
3. 这个 compaction 包含旧版 `memory_packet`
4. 调用 `FileSessionStore::resume(...)`

然后断言：

- `latest_compaction.memory_packet` 能恢复
- `SessionMemoryPacket` 内部新增 typed fields 都回落默认值
- `resumed_context.memory_packet` 仍可消费
- `planner_prompt_for(...)` 里能看到恢复出来的 memory packet 信息

# 关键知识

协议层兼容和 replay 层兼容是两道不同的防线：

- `core` 测的是“这个 JSON 能不能被结构体读进去”
- `session` 测的是“读进去以后，resumed context 还能不能继续正常工作”

只做第一层，不足以保证真实恢复链路没问题。

# 补充知识

对持久化状态来说，最容易出问题的往往不是顶层字段，而是“嵌套对象里后来加的 typed fields”。因为外层文件看起来还能读，直到真正进入恢复逻辑、组装 prompt 或 summary 时才暴露。把这种嵌套 replay 测到 `session` 层，能更早挡住真实回归。

# 验证

本次验证命令：

```bash
cargo test -p xagents-session resume_accepts_legacy_compaction_with_nested_legacy_memory_packet
cargo fmt --check
cargo test -p xagents-session --lib
```

# 未覆盖项

这次没有继续扩 CLI trace 展示，也没有新增 aggregate/query 针对这种 legacy compaction 的专门断言；只覆盖了 `resume(...)`、`resumed_context` 和 planner prompt 这一条主恢复链路。
