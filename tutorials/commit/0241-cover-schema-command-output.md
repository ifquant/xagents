# 0241 覆盖 schema 命令输出

## 背景

前几轮已经把 CLI 的文本行输出基本收敛成可测试 formatter。剩下的 `schema` 命令输出是 pretty JSON，它直接调用 `serde_json::to_string_pretty(...)` 并打印到 stdout。

protocol crate 已经锁住了 schema bundle 的顶层 key，但 CLI 命令本身还没有一个可测试的输出生成点。

## 本次修改

- 新增 `schema_bundle_pretty_json(...)`。
- `schema` 命令改为通过该 helper 生成 pretty JSON 后打印。
- 新增单测确认 CLI schema 输出是 pretty JSON object，并包含四个公开顶层 key：
  - `execution_event`
  - `session_snapshot`
  - `tool_call`
  - `tool_result`

## 取舍

这次不改变 schema bundle 内容，也不改变 protocol crate 的 schema 生成逻辑。测试只覆盖 CLI 输出生成边界，具体 schema 字段仍由 protocol / core 类型决定。

一个小知识点：CLI JSON 输出也可以像普通文本行一样抽出纯函数测试。这样既不需要捕获 stdout，也能确认输出能被 JSON parser 重新读回。

## 验证

```bash
cargo fmt --check
cargo test -p xagents-cli schema_bundle_pretty_json
cargo clippy -p xagents-cli --all-targets --all-features -- -D warnings
git diff --check
```
