# 0206 锁住 schema bundle 顶层 key 集合

## 背景

上一轮测试已经确认 `SchemaBundle` 序列化后包含四个公开 key：

- `execution_event`
- `tool_call`
- `tool_result`
- `session_snapshot`

但测试只检查 `contains_key`，没有检查顶层 key 的数量。这样如果未来有人无意中新增一个顶层字段，README 仍然只写四个 key，而测试不会提示文档和 CLI 输出已经分叉。

## 本次修改

- 在 `schema_bundle_serializes_expected_top_level_keys` 测试中增加 `object.len() == 4`

## 取舍

这次是刻意锁住公开 CLI schema bundle 的顶层集合。以后如果确实要新增 schema 顶层 key，应同步更新：

- protocol 测试
- README schema 说明
- 对应提交教程

## 验证

```bash
cargo fmt --check
cargo test -p xagents-protocol
cargo clippy -p xagents-protocol --all-targets --all-features -- -D warnings
```

