# 0294 兼容旧 SessionCompaction 缺失 memory_packet

## 背景

`SessionCompaction` 会被写入状态目录，用来记录一次事件压缩后的摘要和活跃事件边界。后来协议增加了 `memory_packet`，让 resume 能直接消费压缩后保留下来的 typed memory。

问题是旧状态文件没有这个字段。如果 `memory_packet` 没有 `serde(default)`，旧 compaction JSON 在反序列化时会失败，resume / trace 读取旧会话时就可能被一个缺字段阻断。

## 本次修改

- 给 `SessionCompaction.memory_packet` 增加 `#[serde(default)]`。
- 新增 `legacy_session_compaction_defaults_memory_packet` 测试。
- 测试构造不包含 `memory_packet` 的旧 compaction JSON，并断言它默认解析为 `None`。

## 设计原则

`memory_packet` 是增强字段，不是读取旧 compaction 的硬前置条件。旧文件缺少它时，系统应该退回到没有压缩记忆包的行为，而不是拒绝加载整个 compaction 记录。

这个默认值也和 `SessionMemoryPacket` 自身的兼容策略一致：协议演进可以增加 typed signal，但新增字段必须有 legacy fallback。

## 验证

```bash
cargo test -p xagents-core legacy_session_compaction_defaults_memory_packet
cargo test -p xagents-core --lib
```
