# 0203 覆盖 schema bundle 全量导出

## 背景

`xagents-cli schema` 会导出四个顶层 schema：

- `execution_event`
- `tool_call`
- `tool_result`
- `session_snapshot`

上一轮 README 已经把这四个 key 写清楚了，但 `xagents-protocol` 自己的单测只检查了 `execution_event`。如果以后有人改 schema bundle，测试不能及时发现其它三个 key 被漏掉或变成非 object。

## 本次修改

- 将 protocol 单测从只检查 `execution_event` 扩展为检查四个 schema export 都是 object

## 取舍

这次不改 schema 内容，也不新增新的 schema 类型，只补测试覆盖。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-protocol
cargo clippy -p xagents-protocol --all-targets --all-features -- -D warnings
```

