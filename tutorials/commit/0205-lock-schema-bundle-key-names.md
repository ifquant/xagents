# 0205 锁住 schema bundle 顶层 key 名

## 背景

上一轮已经让 protocol 测试确认四个 schema export 都是 object：

- `execution_event`
- `tool_call`
- `tool_result`
- `session_snapshot`

但 CLI 的 `schema` 命令输出依赖 `SchemaBundle` 经过 serde 序列化后的字段名。只检查字段值存在还不够；如果未来有人给字段加了 rename，或者调整了结构，CLI 顶层 key 可能改变，而测试不一定能第一时间暴露。

## 本次修改

- 新增 protocol 单测，将 `SchemaBundle` 序列化成 JSON value
- 明确断言顶层 object 包含四个公开 key：
  - `execution_event`
  - `tool_call`
  - `tool_result`
  - `session_snapshot`

## 取舍

这次只补测试，不改变 schema 内容、不改变 CLI 输出，也不新增 schema 类型。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-protocol
cargo clippy -p xagents-protocol --all-targets --all-features -- -D warnings
```

