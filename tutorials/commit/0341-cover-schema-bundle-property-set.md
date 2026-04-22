# 0341 Cover SchemaBundle Property Set

这次继续补 `SchemaBundle` 自身的 schema 契约，不过重点从“包含哪些字段”推进到“字段集合是否正好吻合”。

前面已经有两层保护：

- `SchemaBundle` 的 schema `properties` 必须包含六个导出对象
- `SchemaBundle` 的 schema `required` 必须把这六个对象都视为必填

但这里仍然留着一个小空档：如果以后有人在 `SchemaBundle` 上多塞了新的顶层字段，而 CLI / protocol 的其它测试还没同步，这类漂移不一定会立刻被挡住。仅仅用 `contains_key(...)` 只能防缺项，防不了“悄悄多出一层顶层契约”。

这次新增的测试直接取 `schema_for!(SchemaBundle)` 的 `properties` 键集合，排序后要求它严格等于：

- `execution_event`
- `planner_context_packet`
- `session_compaction`
- `session_snapshot`
- `tool_call`
- `tool_result`

这样 `SchemaBundle` 这层现在就同时锁住了：

1. 顶层属性存在
2. 顶层属性集合精确匹配
3. 顶层属性仍然全部必填

这一片仍然只是 `protocol` 测试补强，没有改 CLI、runtime、planner、session 或 README。

验证命令：

```bash
cargo test -p xagents-protocol --lib
cargo fmt --check
cargo test
```
