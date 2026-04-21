# 0296 导出 SessionCompaction Schema

## 背景

`SessionSnapshot` 和 `SessionCompaction` 都是 session state 目录里的持久化结构。前者记录当前状态快照，后者记录事件压缩后的摘要、活跃事件边界和可选 `memory_packet`。

之前 schema bundle 只导出了 `session_snapshot`，没有导出 `session_compaction`。这会让外部工具能校验 snapshot，却不能用同一套协议导出面校验 compaction 文件。随着 `SessionCompaction.memory_packet` 增加 legacy 默认值，compaction schema 也应该成为一等导出对象。

## 本次修改

- 在 `xagents-protocol::SchemaBundle` 中新增 `session_compaction`。
- `export_schema_bundle()` 使用 `schema_for!(SessionCompaction)` 导出 schema。
- 更新 protocol 和 CLI 的稳定键测试，确认 pretty JSON 中包含新顶层键。

## 设计原则

持久化文件只要需要跨版本读取，就应该有稳定、可发现的 schema。`SessionCompaction` 不应该只作为内部 Rust 类型存在，否则外部 replay、校验或迁移工具无法可靠知道它的字段契约。

这次只增加 schema 暴露，不改变 compaction runtime 行为。

## 验证

```bash
cargo test -p xagents-protocol --lib
cargo test -p xagents-cli schema_bundle_pretty_json_output_is_stable_json_object
```
