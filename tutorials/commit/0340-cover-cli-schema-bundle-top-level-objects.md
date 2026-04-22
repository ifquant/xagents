# 0340 Cover CLI SchemaBundle Top-Level Objects

这次补的是 `cli` 侧 `schema` pretty-json 输出的顶层对象可见性。

前面 `protocol` 已经把 `SchemaBundle` 自身的 schema 契约补到了两层：

- 顶层 `properties` 必须包含六个导出对象
- 顶层 `required` 必须继续要求这六个对象都存在

但 `cli` 这边还主要是在检查各个子 schema 的内部字段，没有单独锁住 pretty-json 输出本身是否仍然把六个顶层对象都打印出来。这样一来，如果以后 CLI 输出层出了问题，协议层测试可能还是绿的，用户看到的命令输出却已经缺项。

这次新增的测试直接解析 `schema_bundle_pretty_json(...)` 的结果，要求顶层对象里继续存在：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

并且这些值都必须还能被解析成 schema object。

这样现在这条链路会同时覆盖：

1. `SchemaBundle` 的结构定义
2. `export_schema_bundle()` 的运行时序列化输出
3. CLI pretty-json 的顶层对象可见性
4. 各个子 schema 的关键字段可见性

这一片仍然只加测试，不改 runtime、planner、session 或协议结构。

验证命令：

```bash
cargo test -p xagents-cli schema_bundle_pretty_json_exposes_all_top_level_schema_objects
cargo fmt --check
cargo test
```
