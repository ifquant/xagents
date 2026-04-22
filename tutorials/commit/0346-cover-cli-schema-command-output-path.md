# 0346 Cover CLI Schema Command Output Path

这次继续做大粒度对齐，但重点不是再补某个 schema 字段，而是把 `schema` 子命令自己的输出路径纳入测试。

之前 CLI 这一线已经有不少测试：

- `schema_bundle_pretty_json(...)` 的顶层 key
- 顶层 schema shape
- 子 schema 字段可见性
- `--help` 里的 schema 命令描述

但真正的命令执行路径还是有一个空档：`Commands::Schema` 分支里直接内联 `export_schema_bundle()` + `schema_bundle_pretty_json(...)` + `println!`。这样虽然 helper 测试很多，但还没有一条测试明确说明：

- `schema` 子命令最终产出的那份字符串
- 仍然满足当前 bundle 顶层契约

这次做了两件事：

1. 抽出 `schema_command_output()`
   - 让 `Commands::Schema` 不再内联拼装输出
   - 让命令路径本身有一个可直接测试的稳定入口

2. 新增测试 `schema_command_output_preserves_schema_bundle_contract()`
   - 直接调用 `schema_command_output()`
   - 解析返回的 JSON
   - 断言顶层 key 仍然是：
     - `execution_event`
     - `planner_context_packet`
     - `session_compaction`
     - `session_snapshot`
     - `tool_call`
     - `tool_result`
   - 再额外确认 `execution_event` 仍然暴露 `oneOf`

这样现在 CLI 这条线就不只是“helper 都对”，而是“schema 子命令最终输出路径也被锁住了”。

这片仍然只改 `crates/cli` 和教程，不碰 protocol、runtime、planner、session 或 README。

验证命令：

```bash
cargo test -p xagents-cli schema_command_output_preserves_schema_bundle_contract
cargo fmt --check
cargo test
```
