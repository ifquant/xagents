# 0350 Add SchemaBundle Lookup API

这次继续做大粒度对齐，但目标不是再补一批新的 schema 断言，而是把协议层的“顶层契约列表”继续推进成真正可复用的 API。

上一片已经把顶层 key / shape 的重复字面量收成了 `protocol` 常量：

- `SCHEMA_BUNDLE_TOP_LEVEL_KEYS`
- `SCHEMA_BUNDLE_OBJECT_SCHEMA_KEYS`

这已经解决了“多处手写列表慢慢漂开”的问题，但还有一个明显缺口：调用方如果想按 key 访问某个顶层 schema，还是得自己写 `match` 或直接碰 struct 字段。也就是说，协议层虽然定义了契约，却还没有提供一个正式的查询入口。

这次在 `SchemaBundle` 上新增了两个方法：

1. `schema(&self, key: &str) -> Option<&Value>`
   - 统一按顶层 key 访问 bundle 成员

2. `object_schema(&self, key: &str) -> Option<&Value>`
   - 只允许访问当前那五个 object schema
   - 对 `execution_event` 返回 `None`

然后把 protocol 自己的测试也改成优先走这两个入口，而不是继续在测试里手写字段匹配。

同时新增测试 `schema_bundle_lookup_helpers_follow_top_level_contract()`，直接锁住：

- 所有顶层 key 都能被 `schema(...)` 查到
- 五个 object schema 都能被 `object_schema(...)` 查到
- `execution_event` 不会被误当成 object schema
- 未知 key 会返回 `None`

这样这条线就从：

- 常量列表

进一步变成：

- 常量 + 正式访问 API

后面不管是 protocol 自己的测试，还是别的 crate 想做更泛化的 bundle 访问，都不需要再自己维护一套字段映射。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo test
```
