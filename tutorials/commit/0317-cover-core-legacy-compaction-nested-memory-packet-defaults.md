# 背景

之前已经补过 `SessionCompaction` 的一个兼容面：旧 compaction 文件完全没有 `memory_packet` 时，外层字段会默认回落。

但历史数据里还有另一种常见形态：`memory_packet` 已经存在，只是它内部还是旧 schema，缺少后来新增的 typed resumed fields。

# 主要目标

补一条 `crates/core` 单测，直接覆盖“旧版 `SessionCompaction` 带着旧版 `SessionMemoryPacket`”这一层嵌套兼容性。

# 改动概览

这次只改了两处：

- `crates/core/src/lib.rs`
- `tutorials/commit/0317-cover-core-legacy-compaction-nested-memory-packet-defaults.md`

新增测试 `legacy_session_compaction_defaults_nested_memory_packet_fields()`，它直接反序列化一条带 `memory_packet` 的旧 compaction JSON，并断言：

- 旧字段正常恢复
- `SessionMemoryPacket` 里后来新增的 typed fields 都回落到默认值

# 关键知识

嵌套兼容性和顶层兼容性不是同一件事：

- `memory_packet` 整体缺失
- `memory_packet` 存在，但内部字段老旧

这两种情况都要单独测。否则只测第一种，仍然挡不住“外层能读，内层旧字段一展开就错”的回归。

# 补充知识

这类测试特别适合放在协议层，因为它定位非常准。将来如果 compaction replay 出问题，先看 core 的嵌套默认值测试，就能快速判断是 serde 契约断了，还是 session 层的 replay/summary 逻辑断了。

# 验证

本次验证命令：

```bash
cargo test -p xagents-core legacy_session_compaction_defaults_nested_memory_packet_fields
cargo fmt --check
cargo test -p xagents-core --lib
```

# 未覆盖项

这次没有继续扩 session replay，也没有加 CLI / protocol 的额外断言；只把 `SessionCompaction -> SessionMemoryPacket` 这条嵌套 legacy 默认值契约补齐。
