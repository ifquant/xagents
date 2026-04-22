# 0339 Cover SchemaBundle Required Properties

这次继续补 `SchemaBundle` 本身的 schema 契约，但角度比上一片再收紧一步。

上一片已经锁住了 `SchemaBundle` 的顶层 `properties`，确保六个导出 schema 对象都还在：

- `execution_event`
- `planner_context_packet`
- `tool_call`
- `tool_result`
- `session_snapshot`
- `session_compaction`

但仅仅有 `properties` 还不够，因为 schema 也可能把这些字段悄悄改成可选。如果那样发生，生成端和消费端对 “schema bundle 是否总是完整” 的假设就会开始漂移，而之前的测试不一定会报错。

这次新增的测试直接检查 `schema_for!(SchemaBundle)` 的 `required` 数组，要求这六个顶层字段继续全部是必填项。这样 `SchemaBundle` 这一层现在就同时锁住了：

1. 顶层有哪些属性
2. 这些属性是否必须出现
3. 每个子 schema 的关键字段

这一片仍然只加测试，不改 CLI、runtime、planner 或 session 的行为。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```
