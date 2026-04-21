# 0299 覆盖旧 compaction 文件的 resume 读取路径

## 背景

前面已经在 core 层确认：旧 `SessionCompaction` JSON 缺少 `memory_packet` 时，会默认解析为 `None`。

但真正的风险发生在 session store 读取磁盘状态时。`FileSessionStore::resume(...)` 会从 `compactions/<session-id>/<seq>.json` 找最新 compaction 并反序列化。如果这个路径没有集成测试，core 的默认值可能存在，但磁盘读取路径仍可能在未来重构时被绕开或破坏。

## 本次修改

- 新增 `resume_accepts_legacy_compaction_without_memory_packet`。
- 测试直接写入一个旧格式 compaction JSON 文件，不通过 `write_compaction(...)`。
- 断言 `resume(...)` 能读取该文件，`latest_compaction.memory_packet == None`，并且 resumed context 仍使用 compaction summary。

## 设计原则

协议兼容不能只测类型本身。凡是旧状态文件需要通过正式 store API 读取，都应该至少有一条从磁盘到业务对象的集成覆盖。

这次不改变 session 行为，只把已有兼容语义固定到 `FileSessionStore` 的真实读取路径。

## 验证

```bash
cargo test -p xagents-session resume_accepts_legacy_compaction_without_memory_packet
cargo test -p xagents-session --lib
```
