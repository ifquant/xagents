# 0338 Cover SchemaBundle Top-Level Schema Properties

这次补的是 `protocol` 层一个很近但之前没锁住的契约点：`SchemaBundle` 自己的 schema。

前面我们已经做了两类保护：

- `export_schema_bundle()` 的运行时输出必须带上固定的顶层 key
- 每个导出的子 schema 还要各自暴露关键字段

但这两层之间还有一个空档：`SchemaBundle` 这个结构体本身也派生了 `JsonSchema`，却没有测试去确认它的 schema 仍然把六个导出对象都声明成顶层属性。这样如果以后有人改坏了 `SchemaBundle` 结构定义，单看运行时序列化测试不一定能第一时间发现 schema 契约已经漂了。

这次新增的测试直接对 `schema_for!(SchemaBundle)` 做断言，要求它的顶层 `properties` 里持续包含：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

这样协议层现在就同时锁住了：

1. `SchemaBundle` 的结构定义
2. `export_schema_bundle()` 的序列化输出
3. 各个子 schema 的关键字段

这片仍然只是测试补强，没有改 CLI、runtime、planner 或 session 行为。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```
