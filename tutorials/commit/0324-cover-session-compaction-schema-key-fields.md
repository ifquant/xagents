# 背景

上一片已经把 `PlannerContextPacket` 的关键 schema 字段锁住，避免只保住 bundle 顶层 key、却把内部契约漂掉。

但 `SessionCompaction` 这边也有同样风险。它现在已经承载：

- `summary`
- `memory_packet`
- replay / resume 的压缩状态入口

如果 schema 导出时这些关键字段掉了，外部消费方看到的仍然是一个叫 `session_compaction` 的对象，但已经不是我们真实依赖的那个协议面。

# 主要目标

补一条 protocol 测试，锁住 `SessionCompaction` schema 里最关键的字段。

# 改动概览

这次只改了两处：

- `crates/protocol/src/lib.rs`
- `tutorials/commit/0324-cover-session-compaction-schema-key-fields.md`

新增测试 `session_compaction_schema_exposes_summary_and_memory_packet_fields()`，直接检查导出的 `session_compaction` schema `properties`，确认至少仍包含：

- `session_id`
- `seq`
- `source_event_count`
- `active_events_from_seq`
- `turns_compacted`
- `summary`
- `memory_packet`

# 关键知识

这里锁的不是 runtime 行为，而是“压缩态协议对象的内部可见性”。

对 replay / 审计 / 外部工具来说，`summary` 和 `memory_packet` 是 `SessionCompaction` 最有价值的两个字段；如果这两个字段在 schema 层漂掉，下游会比顶层 key 漂掉更晚发现问题，也更难排查。

# 补充知识

协议测试常见的盲点是只看“对象还在不在”，不看“对象里面最重要的字段还在不在”。顶层存在性测试更像 smoke test；字段级测试才更接近真正的契约测试。

# 验证

本次验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```

# 未覆盖项

这次没有继续把 `SessionCompaction` 的所有字段逐一锁死，只先覆盖 replay/恢复链里最关键的 summary 和 memory-packet 面。
