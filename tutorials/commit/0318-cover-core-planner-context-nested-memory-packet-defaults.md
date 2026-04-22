# 背景

之前已经补了两类 `PlannerContextPacket` 兼容性：

- 顶层 resumed typed fields 缺失
- `ResumedInput` observation 自己的 typed fields 缺失

但还有一个嵌套面没单独钉住：`PlannerContextPacket.memory_packet` 本身存在，只是它内部还是旧版 `SessionMemoryPacket` schema。

# 主要目标

补一条 `crates/core` 单测，直接覆盖“旧版 `PlannerContextPacket` 带着旧版 `SessionMemoryPacket`”的嵌套兼容性。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0318-cover-core-planner-context-nested-memory-packet-defaults.md`

新增测试 `legacy_planner_context_packet_defaults_nested_memory_packet_fields()`，它直接反序列化一个带 `memory_packet` 的旧版 context packet JSON，并断言：

- 旧字段正常恢复
- `SessionMemoryPacket` 里后来新增的 typed fields 全部回落默认值

# 关键知识

这里和 compaction 的嵌套兼容面是同一类问题，只是入口不同：

- `SessionCompaction -> SessionMemoryPacket`
- `PlannerContextPacket -> SessionMemoryPacket`

两个入口都值得单独测试，因为未来任一入口的 serde 结构都可能独立演化。

# 补充知识

嵌套 schema 的回归往往不是“整个字段没了”，而是“外层还能读，内层新字段没默认值”。这类问题最容易在真实历史数据上出现，所以把嵌套默认值直接钉在 core 层，能最快定位根因。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_planner_context_packet_defaults_nested_memory_packet_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 session replay，也没有补 CLI / runtime 对该 legacy packet 的端到端断言；只把 `PlannerContextPacket -> SessionMemoryPacket` 这条嵌套默认值契约补齐。
