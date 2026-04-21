# 0293 覆盖 legacy SessionMemoryPacket 默认值

## 背景

`SessionMemoryPacket` 是 resume / compaction / planner context 的共享记忆契约。它已经逐步增加了很多 typed 字段：

- active queue metadata
- resume provenance / confirmation history
- dominant resumed confirmation signal
- resumed append state
- delegation history

这些字段都带 `serde(default)`，旧 compaction 或旧 planner context 里的 memory packet 缺字段时应该继续可解析。

## 本次修改

- 增加 `legacy_session_memory_packet_defaults_typed_fields`。
- 构造只包含老基础字段的 memory packet JSON。
- 断言新增 typed 字段默认到：
  - `None`
  - 空 `Vec`
  - `status_answer_count == 0`
  - `ResumedAppendState::None`

## 设计原则

memory packet 是跨版本恢复能力的核心。只要旧状态文件还可能存在，新增字段就必须保持 legacy fallback。这个测试直接绑定字段默认语义，避免未来新增或重构时破坏恢复兼容。

## 验证

```bash
cargo test -p xagents-core legacy_session_memory_packet_defaults_typed_fields
cargo test -p xagents-core --lib
```
